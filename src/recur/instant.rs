//! # Occurrences as instants
//!
//! The occurrences of a series over a window of instants, each with a start
//! and an end on the timeline rather than on a wall clock.
//!
//! The [set](crate::recur::set) walk stays civil and yields identities and
//! starts told on the series' clock. This is the step after it, in the order
//! an occurrence is built: the set places it, overrides and exclusions
//! applied on one clock; only then is its start resolved through the zone its
//! clock names ([`tz`](crate::tz)), and its end placed from its own
//! component.
//!
//! [`IcalRecurTimeline`] reads one `UID` of a calendar, its series and every
//! override, through the zones it is given:
//! [`IcalTz::of_components`] for the calendar's own `VTIMEZONE`s, or, behind
//! the `tzdb` feature, `tzdb::zones` for those completed by the database.
//! [`expand`](IcalRecurTimeline::expand) walks it over a window.
//!
//! ## The end
//!
//! An occurrence ends at its component's `DTEND` (a `VTODO`'s `DUE`), read on
//! its own clock, else its start plus its `DURATION`, else at RFC 5545
//! 3.6.1's default: a day later for a `VEVENT` on a date, at its start
//! otherwise. A `DTEND` span applies to every other instance as the exact
//! number of seconds it measures (RFC 5545 3.8.5.3), an `RDATE` period's own
//! span to its instance, and an instance a `RANGE=THISANDFUTURE` override
//! shifts ends as that override's own component does, the latest one in
//! force winning.
//!
//! An end before its start is swapped with it: the occurrence runs from the
//! earlier of the two to the later, its identity staying on its `DTSTART`,
//! so a `RECURRENCE-ID` or an `EXDATE` still names it.
//!
//! A `DURATION` is added as RFC 5545 3.3.6 adds it: its days and weeks on the
//! start's wall clock before resolving, its hours, minutes and seconds after,
//! so `P1D` across a transition lasts 23 or 25 hours and `PT24H` lasts 24.
//!
//! ## Floating times
//!
//! A floating or date time, or one under a `TZID` none of the zones defines,
//! is read as if on UTC, so its instant is its civil second count, and the
//! occurrence says so ([`IcalRecurInstant::floating`]): a consumer showing it
//! on a viewer's clock reads the civil time back with
//! [`IcalRecurDateTime::from_seconds`] and resolves it there.

use core::{iter, slice};

use alloc::{collections::VecDeque, vec, vec::Vec};

use crate::{
    component::{IcalComponent, IcalComponentKind, IcalComponentName},
    prop::{IcalProp, IcalPropKind, IcalPropName},
    recur::{
        IcalRecurDateTime,
        set::{
            IcalRecurOverride, IcalRecurSet, IcalRecurSetExpand, IcalRecurZone, anchor_of,
            read_uid, text_of,
        },
        spend,
    },
    tz::{IcalTz, IcalTzTransitions, Zones},
    value::{IcalValue, duration::IcalDuration},
};

/// A day, in seconds.
const DAY: i64 = 86_400;

/// How far a local clock may read from UTC, and then some: the civil bounds of
/// a walk are widened by it on both sides, before the exact filter on
/// instants.
const SLACK: i64 = 2 * DAY;

/// The first and last civil seconds a walk is bounded to, the years the rule
/// expander itself is capped at.
const EARLIEST: i64 = IcalRecurDateTime::date(0, 1, 1).seconds();
const LATEST: i64 = IcalRecurDateTime::date(10_000, 1, 1).seconds();

/// One occurrence of a series, placed on the timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IcalRecurInstant {
    /// The instance identity, civil on the series' clock: the time the rules
    /// place it at, and the value a `RECURRENCE-ID` carries to name it.
    pub id: IcalRecurDateTime,
    /// The instant the identity names, in seconds since the Unix epoch.
    pub id_instant: i64,
    /// When the occurrence starts, in seconds since the Unix epoch.
    pub start: i64,
    /// When it ends, in seconds since the Unix epoch, never before
    /// [`start`](Self::start).
    pub end: i64,
    /// Whether an override (a component carrying a `RECURRENCE-ID` naming
    /// this instance) placed it. An instance shifted by another one's
    /// `RANGE=THISANDFUTURE` is not placed by an override of its own.
    pub over: bool,
    /// Whether the start was read on no zone, as if on UTC (see the
    /// [module](self) header).
    pub floating: bool,
    /// Whether the start is a date rather than a date-time: an all-day
    /// occurrence, from midnight to midnight on the floating clock.
    pub date: bool,
}

/// The series of one `UID` of a calendar, its overrides included, ready to be
/// walked over windows of instants.
///
/// Holds what one series needs and nothing borrowed, so it outlives the
/// calendar it was read from.
#[derive(Clone, Debug)]
pub struct IcalRecurTimeline {
    set: IcalRecurSet,
    zone: Option<IcalTzTransitions>,
    floating: bool,
    date: bool,
    span: Span,
    /// The identity of every `RANGE=THISANDFUTURE` override, on the series'
    /// clock, and how its own component ends an occurrence, in identity
    /// order: every later instance ends as the latest of them says.
    futures: Vec<(IcalRecurDateTime, Span)>,
    /// The identity of every `RDATE` period, on the series' clock, and the
    /// seconds it lasts.
    periods: Vec<(IcalRecurDateTime, i64)>,
    /// Each override placed, at the index of the set's own.
    overrides: Vec<Placed>,
}

impl IcalRecurTimeline {
    /// Read the series of one `UID` among a calendar's components, every
    /// time resolved through `zones`, the first zone of a name winning.
    ///
    /// The series is the component carrying that `UID` with no
    /// `RECURRENCE-ID` and the highest `SEQUENCE`, and every other one
    /// carrying it overrides an instance, as
    /// [`IcalRecurSet::of_uid_in`] reads them. One with no start (a
    /// `DTSTART`, or a task's `DUE`) denotes nothing, its `RRULE` included,
    /// and walks empty rather than failing; an override with no series is
    /// still the instance it names.
    pub fn of_uid(components: &[IcalComponent<'_>], uid: &str, zones: &[IcalTz]) -> Self {
        let mut steps = u64::MAX;
        let mut zones = Zones::of(zones, &mut steps);

        Self::read(components, uid, &mut zones, &mut steps)
    }

    /// [`of_uid`](Self::of_uid) within `steps`, lowered by what the reading
    /// takes, `None` once none is left (see the
    /// [recurrence](crate::recur) header).
    pub fn of_uid_within(
        components: &[IcalComponent<'_>],
        uid: &str,
        zones: &[IcalTz],
        steps: &mut u64,
    ) -> Option<Self> {
        let mut zones = Zones::of(zones, steps);
        let timeline = Self::read(components, uid, &mut zones, steps);

        (*steps > 0).then_some(timeline)
    }

    /// [`of_uid`](Self::of_uid), through zones held already, what is read
    /// stopping short once no step is left.
    pub(crate) fn read(
        components: &[IcalComponent<'_>],
        uid: &str,
        zones: &mut Zones<'_>,
        steps: &mut u64,
    ) -> Self {
        let (series, set, overrides) = read_uid(components, uid, zones, steps);
        Self::of_series(components, series, set, overrides, zones, steps)
    }

    /// Read one component as a series of its own, with no override, every
    /// time resolved through `zones`.
    ///
    /// The way to a component carrying no `UID`, which no override can name:
    /// RFC 5545 requires one, but a calendar in the wild may lack it.
    pub fn of_component(component: &IcalComponent<'_>, zones: &[IcalTz]) -> Self {
        let mut steps = u64::MAX;
        let mut zones = Zones::of(zones, &mut steps);
        let set = IcalRecurSet::read(component, &mut zones, &mut steps);

        let components = slice::from_ref(component);
        Self::of_series(components, Some(0), set, vec![], &mut zones, &mut steps)
    }

    /// The timeline of what [`read_uid`] chose among `components`.
    pub(crate) fn of_series(
        components: &[IcalComponent<'_>],
        series: Option<usize>,
        mut set: IcalRecurSet,
        overrides: Vec<(IcalRecurOverride, usize)>,
        zones: &mut Zones<'_>,
        steps: &mut u64,
    ) -> Self {
        let series = series.map(|place| &components[place]);

        let futures = overrides
            .iter()
            .filter(|(over, _)| over.this_and_future)
            .map(|(over, place)| {
                let span = Span::of_component(&components[*place], zones, steps);
                (over.id, span)
            })
            .collect();

        let (overs, overrides) = overrides
            .into_iter()
            .filter_map(|(over, place)| {
                let placed = Placed::of_component(&components[place], over.id, zones, steps)?;
                Some((over, placed))
            })
            .unzip();
        set.overrides = overs;

        let zone = match &set.zone {
            IcalRecurZone::Tz(id) => zones.get(id, steps).cloned(),
            _ => None,
        };

        let floating = match &set.zone {
            IcalRecurZone::Utc => false,
            IcalRecurZone::Floating => true,
            IcalRecurZone::Tz(_) => zone.is_none(),
        };

        let date = series.and_then(anchor_of).is_some_and(is_date);

        let span = series.map_or(Span::Exact(0), |series| {
            Span::of_component(series, zones, steps)
        });

        let periods = series.map_or_else(Vec::new, |series| {
            periods_of(series, &set.zone, zones, steps)
        });

        Self {
            set,
            zone,
            floating,
            date,
            span,
            futures,
            periods,
            overrides,
        }
    }

    /// The recurrence set the timeline walks, on the series' clock.
    pub fn set(&self) -> &IcalRecurSet {
        &self.set
    }

    /// Walk the occurrences overlapping the window `[from, until)`, in seconds
    /// since the Unix epoch, lazily and in identity order.
    ///
    /// An occurrence overlaps when it starts before `until` and ends after
    /// `from`, or, lasting no time, starts within the window. The walk skips
    /// ahead to the window rather than stepping from `DTSTART`, and an
    /// override moving an instance into the window from outside it is
    /// yielded too. A consumer bounding what one series yields takes from it.
    pub fn expand(&self, from: i64, until: i64) -> IcalRecurTimelineExpand<'_> {
        let mut steps = u64::MAX;
        self.walk(from, until, &mut steps)
    }

    /// Every occurrence [`expand`](Self::expand) yields over the window, in
    /// identity order, within `steps`, lowered by what the walk takes, `None`
    /// once none is left (see the [recurrence](crate::recur) header).
    pub fn expand_within(
        &self,
        from: i64,
        until: i64,
        steps: &mut u64,
    ) -> Option<Vec<IcalRecurInstant>> {
        let mut walk = self.walk(from, until, steps);
        let mut instants = Vec::new();

        while let Some(instant) = walk.next_within(steps) {
            instants.push(instant);
        }

        (*steps > 0).then_some(instants)
    }

    /// The first occurrence [`expand`](Self::expand) yields over the window,
    /// if it yields any, within `steps`, lowered by what the walk takes,
    /// `None` once none is left (see the [recurrence](crate::recur) header).
    pub fn first_within(
        &self,
        from: i64,
        until: i64,
        steps: &mut u64,
    ) -> Option<Option<IcalRecurInstant>> {
        let first = self.walk(from, until, steps).next_within(steps);
        (*steps > 0).then_some(first)
    }

    /// The walk [`expand`](Self::expand) is, what opening it takes paid for.
    pub(crate) fn walk(
        &self,
        from: i64,
        until: i64,
        steps: &mut u64,
    ) -> IcalRecurTimelineExpand<'_> {
        let listed = self.periods.len() + self.futures.len() + 2 * self.overrides.len();
        let zoned = self.zone.as_ref().map_or(0, IcalTzTransitions::size);
        spend(steps, listed as u64 + zoned);

        let reach = self
            .periods
            .iter()
            .map(|(_, span)| *span)
            .chain(self.spans().map(|span| span.reach()))
            .fold(0, i64::max);

        let back = self.spans().map(|span| span.back()).fold(0, i64::max);

        let shifts = self
            .set
            .overrides
            .iter()
            .filter(|over| over.this_and_future)
            .map(|over| over.start.seconds() - over.id.seconds());

        let (ahead, behind) = shifts.fold((0, 0), |(ahead, behind), shift| {
            (shift.max(ahead), shift.min(behind))
        });

        let bound = |seconds: i64| IcalRecurDateTime::from_seconds(seconds.clamp(EARLIEST, LATEST));

        let lo = bound(
            from.saturating_sub(SLACK)
                .saturating_sub(reach)
                .saturating_sub(ahead),
        );
        let hi = bound(
            until
                .saturating_add(SLACK)
                .saturating_add(back)
                .saturating_sub(behind),
        );

        let mut walk = self.set.walk(self.zone.as_ref(), steps);
        walk.skip_to(lo);
        walk.stop_after(hi);

        // NOTE: An override whose identity the bounded walk never reaches may
        // still move its instance into the window, so those are placed apart,
        // before the walk and after it, keeping identity order.
        let mut before = VecDeque::new();
        let mut after = VecDeque::new();

        for (index, placed) in self.overrides.iter().enumerate() {
            let outside = match placed.id {
                id if id < lo => &mut before,
                id if id >= hi => &mut after,
                _ => continue,
            };

            if *steps == 0 {
                break;
            }

            if self.set.keeps(placed.id, steps) {
                outside.push_back(index);
            }
        }

        IcalRecurTimelineExpand {
            timeline: self,
            zone: self.zone.clone(),
            walk,
            from,
            until,
            hi,
            before,
            after,
            walking: true,
        }
    }

    /// Every way an occurrence of the series can end: the series' own, and
    /// each `RANGE=THISANDFUTURE` override's.
    fn spans(&self) -> impl Iterator<Item = Span> + '_ {
        iter::once(self.span).chain(self.futures.iter().map(|(_, span)| *span))
    }

    /// How an instance the rules place at an identity ends: as the latest
    /// `RANGE=THISANDFUTURE` override at or before it says, else as the
    /// series does.
    fn span_at(&self, id: IcalRecurDateTime) -> Span {
        let after = self.futures.partition_point(|(from, _)| *from <= id);

        after
            .checked_sub(1)
            .map_or(self.span, |index| self.futures[index].1)
    }
}

/// The lazy walk of an [`IcalRecurTimeline`] over a window, in identity order.
pub struct IcalRecurTimelineExpand<'a> {
    timeline: &'a IcalRecurTimeline,
    /// The zone of the series' clock, the timeline's own.
    zone: Option<IcalTzTransitions>,
    walk: IcalRecurSetExpand<'a>,
    from: i64,
    until: i64,
    hi: IcalRecurDateTime,
    /// The overrides placed before the walk and after it, as indices into
    /// the timeline's, in identity order.
    before: VecDeque<usize>,
    after: VecDeque<usize>,
    walking: bool,
}

impl Iterator for IcalRecurTimelineExpand<'_> {
    type Item = IcalRecurInstant;

    fn next(&mut self) -> Option<Self::Item> {
        let mut steps = u64::MAX;
        self.next_within(&mut steps)
    }
}

impl IcalRecurTimelineExpand<'_> {
    /// The next occurrence in the window within `steps`, lowered by what
    /// finding it takes: `None` once the walk is over, or once no step is
    /// left, which the steps tell apart (see the [recurrence](crate::recur)
    /// header).
    ///
    /// Beside [`expand_within`](IcalRecurTimeline::expand_within) it holds one
    /// occurrence at a time, for a consumer keeping the first ones alone. A
    /// walk out of steps does not resume with more.
    pub fn next_within(&mut self, steps: &mut u64) -> Option<IcalRecurInstant> {
        loop {
            let instant = self.next_placed(steps)?;

            if *steps == 0 {
                return None;
            }

            let overlaps = instant.start < self.until
                && (instant.end > self.from
                    || (instant.end == instant.start && instant.start >= self.from));

            if overlaps {
                return Some(instant);
            }
        }
    }

    /// The next occurrence placed, in the window or not.
    fn next_placed(&mut self, steps: &mut u64) -> Option<IcalRecurInstant> {
        let timeline = self.timeline;

        if let Some(index) = self.before.pop_front() {
            return Some(self.of_override(index, steps));
        }

        if self.walking {
            match self.walk.next_within(steps) {
                Some(occurrence) if occurrence.id < self.hi => {
                    if let Some(index) = occurrence.over {
                        return Some(self.of_override(index, steps));
                    }

                    let mut clock = Clock {
                        zone: self.zone.as_mut(),
                        floating: timeline.floating,
                    };
                    let start = clock.instant(occurrence.start, steps);
                    let id_instant = clock.instant(occurrence.id, steps);

                    let end = match timeline
                        .periods
                        .binary_search_by_key(&occurrence.id, |(id, _)| *id)
                    {
                        Ok(index) => start + timeline.periods[index].1,
                        Err(_) => timeline.span_at(occurrence.id).end(
                            occurrence.start,
                            start,
                            &mut clock,
                            steps,
                        ),
                    };

                    return Some(IcalRecurInstant {
                        id: occurrence.id,
                        id_instant,
                        start: start.min(end),
                        end: end.max(start),
                        over: false,
                        floating: timeline.floating,
                        date: timeline.date,
                    });
                }
                _ => self.walking = false,
            }
        }

        if let Some(index) = self.after.pop_front() {
            return Some(self.of_override(index, steps));
        }

        None
    }

    /// The occurrence an override places, its identity resolved on the series'
    /// clock.
    fn of_override(&mut self, index: usize, steps: &mut u64) -> IcalRecurInstant {
        let placed = &self.timeline.overrides[index];

        let mut clock = Clock {
            zone: self.zone.as_mut(),
            floating: self.timeline.floating,
        };

        placed.instant(clock.instant(placed.id, steps), true)
    }
}

/// An occurrence placed by an override component of its own, whose times do
/// not depend on the window.
#[derive(Clone, Copy, Debug)]
struct Placed {
    id: IcalRecurDateTime,
    start: i64,
    end: i64,
    floating: bool,
    date: bool,
}

impl Placed {
    /// The occurrence an override component places, at its own start (its
    /// `DTSTART`, or a task's `DUE`) read on its own clock and ending as its
    /// own component says.
    fn of_component(
        component: &IcalComponent<'_>,
        id: IcalRecurDateTime,
        zones: &mut Zones<'_>,
        steps: &mut u64,
    ) -> Option<Self> {
        let anchor = anchor_of(component)?;
        let span = Span::of_component(component, zones, steps);
        let (local, mut clock) = written(anchor, zones, steps)?;
        let start = clock.instant(local, steps);
        let end = span.end(local, start, &mut clock, steps);

        Some(Self {
            id,
            start: start.min(end),
            end: end.max(start),
            floating: clock.floating,
            date: is_date(anchor),
        })
    }

    fn instant(&self, id_instant: i64, over: bool) -> IcalRecurInstant {
        IcalRecurInstant {
            id: self.id,
            id_instant,
            start: self.start,
            end: self.end,
            over,
            floating: self.floating,
            date: self.date,
        }
    }
}

/// How an end is placed from its start.
#[derive(Clone, Copy, Debug)]
enum Span {
    /// A number of seconds on the timeline: a `DTEND` span, or a `DURATION`
    /// with no day in it.
    Exact(i64),
    /// Days on the start's wall clock, then seconds on the timeline
    /// (RFC 5545 3.3.6).
    Nominal { days: i64, seconds: i64 },
}

impl Span {
    /// How a component's occurrences end: its `DTEND` (a `VTODO`'s `DUE`)
    /// against its `DTSTART`, each on its own clock, else its `DURATION`, else
    /// RFC 5545 3.6.1's default.
    fn of_component(component: &IcalComponent<'_>, zones: &mut Zones<'_>, steps: &mut u64) -> Self {
        let start = prop_of(component, IcalPropKind::DtStart);

        let end = match is_kind(component, IcalComponentKind::VTodo) {
            true => IcalPropKind::Due,
            false => IcalPropKind::DtEnd,
        };

        let mut instant = |prop: &IcalProp<'_>| {
            let (local, mut clock) = written(prop, zones, steps)?;
            Some(clock.instant(local, steps))
        };

        if let Some(start) = start.and_then(&mut instant)
            && let Some(end) = prop_of(component, end).and_then(&mut instant)
        {
            return Self::Exact(end - start);
        }

        let duration =
            prop_of(component, IcalPropKind::Duration).and_then(|prop| match &prop.value {
                IcalValue::Duration(duration) => duration.nominal(),
                _ => None,
            });

        match duration {
            Some((0, seconds)) => Self::Exact(seconds),
            Some((days, seconds)) => Self::Nominal { days, seconds },
            None if start.is_some_and(is_date) && is_kind(component, IcalComponentKind::VEvent) => {
                Self::Nominal {
                    days: 1,
                    seconds: 0,
                }
            }
            None => Self::Exact(0),
        }
    }

    /// The end of an occurrence starting at a civil time on `clock`, which is
    /// the instant `start`.
    fn end(
        &self,
        local: IcalRecurDateTime,
        start: i64,
        clock: &mut Clock<'_>,
        steps: &mut u64,
    ) -> i64 {
        match *self {
            Self::Exact(seconds) => start.saturating_add(seconds),
            Self::Nominal { days, seconds } => {
                let local = local
                    .seconds()
                    .saturating_add(days.saturating_mul(DAY))
                    .clamp(EARLIEST, LATEST);

                clock
                    .instant(IcalRecurDateTime::from_seconds(local), steps)
                    .saturating_add(seconds)
            }
        }
    }

    /// The most an occurrence can last, in seconds, a day of slack covering
    /// what a transition adds to a nominal one.
    fn reach(&self) -> i64 {
        match *self {
            Self::Exact(seconds) => seconds.max(0),
            Self::Nominal { days, seconds } => days
                .saturating_add(1)
                .saturating_mul(DAY)
                .saturating_add(seconds)
                .max(0),
        }
    }

    /// How far before its start an occurrence ending before it can begin,
    /// once the two are swapped, in seconds, with the same day of slack.
    fn back(&self) -> i64 {
        match *self {
            Self::Exact(seconds) => seconds.saturating_neg().max(0),
            Self::Nominal { days, seconds } => days
                .saturating_sub(1)
                .saturating_mul(DAY)
                .saturating_add(seconds)
                .saturating_neg()
                .max(0),
        }
    }
}

/// The clock a civil time is resolved on: a zone's, UTC, or none.
struct Clock<'z> {
    /// `None` for UTC and for a floating clock, read as UTC.
    zone: Option<&'z mut IcalTzTransitions>,
    floating: bool,
}

impl<'z> Clock<'z> {
    /// The clock a written time is told on, a `TZID` no zone defines reading
    /// floating.
    fn of(zone: &IcalRecurZone, zones: &'z mut Zones<'_>, steps: &mut u64) -> Self {
        let held = match zone {
            IcalRecurZone::Tz(id) => zones.get(id, steps),
            _ => None,
        };

        Self {
            floating: held.is_none() && *zone != IcalRecurZone::Utc,
            zone: held,
        }
    }

    /// The instant a civil time names on this clock, read as a written
    /// `DATE-TIME` (RFC 5545 3.3.5): a gap takes the offset before it, a fold
    /// the earlier one, and no zone reads as UTC.
    fn instant(&mut self, local: IcalRecurDateTime, steps: &mut u64) -> i64 {
        match &mut self.zone {
            Some(zone) => zone.resolve_within(local, steps).literal_instant(local),
            None => local.seconds(),
        }
    }
}

/// The civil time a date property states, and the clock it is told on.
fn written<'z>(
    prop: &IcalProp<'_>,
    zones: &'z mut Zones<'_>,
    steps: &mut u64,
) -> Option<(IcalRecurDateTime, Clock<'z>)> {
    let text = text_of(&prop.value)?;
    let local = IcalRecurDateTime::parse(text).ok()?;
    let zone = IcalRecurZone::of(&prop.params, text);

    Some((local, Clock::of(&zone, zones, steps)))
}

/// The identity of every `RDATE` period of a component, told on the series'
/// clock, and the seconds it lasts: to its end on its own clock, or for its
/// duration from its start. A bound is in UTC or on the property's own clock,
/// which is read once for all.
fn periods_of(
    component: &IcalComponent<'_>,
    series: &IcalRecurZone,
    zones: &mut Zones<'_>,
    steps: &mut u64,
) -> Vec<(IcalRecurDateTime, i64)> {
    let mut periods = Vec::new();

    for prop in &component.props {
        if !matches!(prop.name, IcalPropName::Kind(IcalPropKind::RDate)) {
            continue;
        }

        let items = match &prop.value {
            IcalValue::DateTimeList(dates) => dates.0.iter().map(|item| item.as_ref()).collect(),
            IcalValue::Period(period) => vec![period.0.as_ref()],
            _ => Vec::new(),
        };

        let named = IcalRecurZone::of(&prop.params, "");
        let zone_of = |bound: &str| match bound.ends_with(['Z', 'z']) {
            true => &IcalRecurZone::Utc,
            false => &named,
        };

        for item in items {
            if !spend(steps, 1) {
                break;
            }

            let Some((start, end)) = item.split_once('/') else {
                continue;
            };

            let Ok(local) = IcalRecurDateTime::parse(start) else {
                continue;
            };

            let zone = zone_of(start);
            let at = Clock::of(zone, zones, steps).instant(local, steps);

            let until = match IcalRecurDateTime::parse(end) {
                Ok(local) => Clock::of(zone_of(end), zones, steps).instant(local, steps),
                Err(_) => {
                    let duration = IcalDuration::from(end);

                    let Some((days, seconds)) = duration.nominal() else {
                        continue;
                    };

                    let mut clock = Clock::of(zone, zones, steps);
                    Span::Nominal { days, seconds }.end(local, at, &mut clock, steps)
                }
            };

            let id = zone.tell(local, series, zones, steps);
            periods.push((id, (until - at).max(0)));
        }
    }

    periods.sort_by_key(|(id, _)| *id);
    periods.dedup_by_key(|(id, _)| *id);
    periods
}

/// The first property of a kind a component carries.
fn prop_of<'a, 'v>(
    component: &'a IcalComponent<'v>,
    kind: IcalPropKind,
) -> Option<&'a IcalProp<'v>> {
    component
        .props
        .iter()
        .find(|prop| matches!(prop.name, IcalPropName::Kind(found) if found == kind))
}

/// Whether a date property states a date rather than a date-time.
fn is_date(prop: &IcalProp<'_>) -> bool {
    match &prop.value {
        IcalValue::Date(_) => true,
        value => text_of(value).is_some_and(|text| text.len() == 8),
    }
}

/// Whether a component is of a kind.
fn is_kind(component: &IcalComponent<'_>, kind: IcalComponentKind) -> bool {
    matches!(component.name, IcalComponentName::Kind(found) if found == kind)
}
