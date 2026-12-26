//! # Time zones
//!
//! Turning a civil date-time into a UTC offset, using only the `VTIMEZONE` that
//! travels inside the calendar.
//!
//! Expansion is civil by design ([`recur`](crate::recur)) and that boundary
//! stays: nothing here changes what a rule denotes. What it adds is the step
//! after, the one nobody could take before.
//!
//! A caller holding an occurrence and the calendar it came from can ask what
//! offset was in force, with no time-zone database and no new dependency,
//! because RFC 5545 3.6.5 makes a calendar carry its own rules.
//!
//! A `VTIMEZONE` is a list of observances, each with the offset before it,
//! the offset after it, and a recurrence rule saying when it takes effect.
//! "Observance" is RFC 5545 3.6.5's own word for one such rule, reused by RFC
//! 7808; a datetime library would call the instants it generates transitions,
//! which is what [`IcalTzTransition`] here is.
//!
//! ## The two hard cases are answered, not guessed
//!
//! A local clock is not a bijection. When it springs forward, the times it
//! jumps over never happen; when it falls back, the times it repeats happen
//! twice.
//!
//! [`resolve`](IcalTz::resolve) reports both as what they are, with the
//! offsets either side, rather than picking one and calling it the answer.
//! Choosing belongs to the caller, who knows whether a skipped alarm should
//! fire early, late or not at all. The two places a choice is made follow the
//! two answers RFC 5545 gives: [`instant`](IcalTzOffset::instant) for a time a
//! rule generates, which in a gap names nothing (3.3.10), and
//! [`literal_instant`](IcalTzOffset::literal_instant) for a time a property
//! states, which in a gap takes the offset before it (3.3.5).
//!
//! The gap has one caller that does not choose: a recurrence rule generating
//! an instance in one is generating something that never happens, which RFC
//! 5545 3.3.10 drops from the set outright. That filter reads the zone through
//! [`IcalTzTransitions`], since it asks once per candidate rather than once.
//!
//! ## What is read, and what is not
//!
//! An observance contributes its `DTSTART`, its `RRULE`s and its `RDATE`s
//! through the same [`IcalRecurSet`] every other component uses, so the
//! transitions of a zone are just another recurrence set.
//!
//! `TZNAME`, `TZURL` and `LAST-MODIFIED` are not read: they name a zone, they
//! do not place it.
//!
//! Every `DTSTART` inside an observance is local to the offset *before* the
//! transition (RFC 5545 3.6.5), which is what makes a transition expressible
//! in two local times at once, and what the gap and the fold are made of.

use core::iter;

use alloc::{
    borrow::Cow,
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use crate::{
    component::{IcalComponent, IcalComponentKind, IcalComponentName},
    ical::Ical,
    param::IcalParam,
    prop::{IcalPropKind, IcalPropName},
    recur::{IcalRecurDateTime, set::IcalRecurSet, spend},
    value::IcalValue,
};

/// What offset is in force at one civil local time, or why no single one is.
///
/// The answer to a resolution rather than an offset value: a local clock is
/// not a bijection, so a time may have one offset, none, or two. The wire
/// spelling of an offset is [`IcalUtcOffset`].
///
/// [`IcalUtcOffset`]: crate::value::utc_offset::IcalUtcOffset
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IcalTzOffset {
    /// The local time is unambiguous, and this offset is in force. Seconds east
    /// of UTC, so `-0500` is `-18000`.
    One(i32),
    /// The local time never happens: a transition jumped over it.
    ///
    /// An instance a recurrence rule generates here is dropped from the set
    /// and costs no `COUNT` slot, by RFC 5545 3.3.10 rather than by any choice
    /// of the caller's. See [`recur::expand`](crate::recur::expand).
    Gap {
        /// The offset in force before the transition.
        before: i32,
        /// The offset in force after it.
        after: i32,
    },
    /// The local time happens twice.
    Fold {
        /// The offset of its first occurrence.
        earlier: i32,
        /// The offset of its second.
        later: i32,
    },
}

impl IcalTzOffset {
    /// The offset, when the local time has exactly one. `None` for a gap or a
    /// fold, which is the whole point of distinguishing them.
    pub fn unambiguous(&self) -> Option<i32> {
        match self {
            Self::One(offset) => Some(*offset),
            _ => None,
        }
    }

    /// The instant a local time a recurrence rule generated names, in seconds
    /// since the Unix epoch.
    ///
    /// For a generated instance: `None` for a gap is the specification's own
    /// answer (RFC 5545 3.3.10), an instance at a local time that never
    /// happens being no instance. The earlier of a fold's two is a default the
    /// RFC does not mandate, and a caller wanting the later one reads it off
    /// the variant. A time somebody wrote down is read by
    /// [`literal_instant`](Self::literal_instant) instead.
    pub fn instant(&self, local: IcalRecurDateTime) -> Option<i64> {
        match self {
            Self::Gap { .. } => None,
            _ => Some(self.literal_instant(local)),
        }
    }

    /// The offset a written `DATE-TIME` is read with (RFC 5545 3.3.5): the one
    /// in force, the earlier of a fold's two, and in a gap the offset before
    /// it, so the time still names an instant.
    pub fn literal_offset(&self) -> i32 {
        match self {
            Self::One(offset) => *offset,
            Self::Gap { before, .. } => *before,
            Self::Fold { earlier, .. } => *earlier,
        }
    }

    /// The instant a written `DATE-TIME` names (RFC 5545 3.3.5), in seconds
    /// since the Unix epoch, through [`literal_offset`](Self::literal_offset).
    ///
    /// For a time a property states rather than one a rule generates: a
    /// `DTSTART`, an override's start, an `EXDATE`, a `RECURRENCE-ID`. In a gap
    /// it is the instant the clock reads as one offset past it, which is
    /// RFC 5545's own example of `02:30` read as `03:30` on the day New York
    /// springs forward.
    pub fn literal_instant(&self, local: IcalRecurDateTime) -> i64 {
        local.seconds() - i64::from(self.literal_offset())
    }
}

/// One `STANDARD` or `DAYLIGHT` observance (RFC 5545 3.6.5): when it takes
/// effect, and the offsets either side of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IcalTzObservance {
    /// Whether this is a `DAYLIGHT` observance rather than a `STANDARD` one.
    pub daylight: bool,
    /// The offset in force before this observance takes effect
    /// (`TZOFFSETFROM`), in seconds east of UTC.
    pub from: i32,
    /// The offset in force after it (`TZOFFSETTO`), in seconds east of UTC.
    pub to: i32,
    /// When it takes effect, as a recurrence set. Every date in it is local to
    /// [`from`](Self::from).
    pub onsets: IcalRecurSet,
}

/// A `VTIMEZONE`, read into the observances that place it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IcalTz {
    /// The `TZID` this zone answers to, verbatim.
    pub id: String,
    /// Its observances, in source order.
    pub observances: Vec<IcalTzObservance>,
    /// The instant the definition stops being valid at, exclusive, in seconds
    /// since the Unix epoch: its `TZUNTIL` (RFC 7808 7.1).
    ///
    /// Read and kept, never applied here: past it the observances still answer,
    /// there being nothing else to read. `tzdb::zones`, behind the `tzdb`
    /// feature, reads the database there instead.
    pub until: Option<i64>,
}

/// One transition of a zone: the instant it happens, expressed in the local
/// time before it, and the offsets either side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IcalTzTransition {
    /// The onset in the local time *before* the transition, as an observance's
    /// `DTSTART` spells it (RFC 5545 3.6.5).
    pub local: IcalRecurDateTime,
    /// The offset in force before it, in seconds east of UTC.
    pub from: i32,
    /// The offset in force after it.
    pub to: i32,
}

impl IcalTzTransition {
    /// The same instant in the local time *after* the transition.
    ///
    /// The pair of it and [`local`](Self::local) bounds what a spring-forward
    /// jumps over and what a fall-back repeats.
    pub fn after_local(&self) -> IcalRecurDateTime {
        IcalRecurDateTime::from_seconds(
            self.local.seconds() + i64::from(self.to) - i64::from(self.from),
        )
    }
}

/// A zone's transitions, materialised: resolution by lookup, not by expansion.
///
/// [`IcalTz::resolve`] re-expands every observance on every call, which is the
/// right shape for the one question a caller asks about an occurrence. Asking
/// once per candidate of a recurrence rule is a different shape, and this is
/// it: the transitions are held, and the held span doubles whenever a query
/// runs past it, so walking a rule forward costs one expansion amortised
/// rather than one per date.
#[derive(Clone, Debug)]
pub struct IcalTzTransitions {
    zone: IcalTz,
    transitions: Vec<IcalTzTransition>,
    /// The last year [`transitions`](Self::transitions) covers, before
    /// anything is materialised.
    through: Option<i32>,
    /// How many years past a query the next materialisation reaches.
    span: i32,
}

impl IcalTzTransitions {
    /// The zone held.
    pub fn zone(&self) -> &IcalTz {
        &self.zone
    }

    /// Hold a zone, materialising nothing until something is asked of it.
    pub fn of_zone(zone: IcalTz) -> Self {
        Self {
            zone,
            transitions: Vec::new(),
            through: None,
            span: 1,
        }
    }

    /// The offset in force at a civil local time, or the gap or fold it is in,
    /// exactly as [`IcalTz::resolve`] answers it.
    pub fn resolve(&mut self, local: IcalRecurDateTime) -> IcalTzOffset {
        let mut steps = u64::MAX;
        self.resolve_within(local, &mut steps)
    }

    /// Whether a civil local time is one the zone jumps over.
    pub fn is_gap(&mut self, local: IcalRecurDateTime) -> bool {
        let mut steps = u64::MAX;
        self.is_gap_within(local, &mut steps)
    }

    /// [`resolve`](Self::resolve), an answer worth nothing once no step is
    /// left.
    pub(crate) fn resolve_within(
        &mut self,
        local: IcalRecurDateTime,
        steps: &mut u64,
    ) -> IcalTzOffset {
        self.hold(local.year, steps);
        IcalTz::offset(&self.transitions, local)
    }

    /// [`is_gap`](Self::is_gap), an answer worth nothing once no step is
    /// left.
    pub(crate) fn is_gap_within(&mut self, local: IcalRecurDateTime, steps: &mut u64) -> bool {
        matches!(self.resolve_within(local, steps), IcalTzOffset::Gap { .. })
    }

    /// The local time the zone's clock shows at an instant, exactly as
    /// [`IcalTz::local`] answers it, worth nothing once no step is left.
    pub(crate) fn local_within(&mut self, instant: i64, steps: &mut u64) -> IcalRecurDateTime {
        self.hold(IcalTz::local_year(instant), steps);
        IcalTz::shown(&self.transitions, instant)
    }

    /// Materialises the transitions up to a year, unless they are held.
    fn hold(&mut self, year: i32, steps: &mut u64) {
        if spend(steps, 1) && self.through.is_none_or(|through| year > through) {
            let through = year.saturating_add(self.span);

            self.transitions = self.zone.transitions_within(through, steps);
            self.through = Some(through);
            self.span = self.span.saturating_mul(2);
        }
    }

    /// What copying it costs, in steps.
    pub(crate) fn size(&self) -> u64 {
        self.zone.size() + self.transitions.len() as u64
    }
}

/// The zones one reading resolves through, each held once it is asked for,
/// so a component naming a thousand dates reads its zone once.
pub(crate) struct Zones<'z> {
    zones: &'z [IcalTz],
    /// Where each name is first defined, the first definition winning.
    names: BTreeMap<&'z str, usize>,
    held: BTreeMap<usize, IcalTzTransitions>,
}

impl<'z> Zones<'z> {
    pub(crate) fn of(zones: &'z [IcalTz], steps: &mut u64) -> Self {
        let mut names = BTreeMap::new();

        for (index, zone) in zones.iter().enumerate() {
            names.entry(zone.id.as_str()).or_insert(index);
        }

        spend(steps, zones.len() as u64);

        Self {
            zones,
            names,
            held: BTreeMap::new(),
        }
    }

    /// The zone of a name, `None` when none has it.
    pub(crate) fn get(&mut self, id: &str, steps: &mut u64) -> Option<&mut IcalTzTransitions> {
        let index = *self.names.get(id)?;
        let zones = self.zones;

        spend(steps, 1 + id.len() as u64 / 64);

        Some(self.held.entry(index).or_insert_with(|| {
            spend(steps, zones[index].size());
            IcalTzTransitions::of_zone(zones[index].clone())
        }))
    }
}

impl IcalTz {
    /// The most transitions one reading of a zone walks, all its observances
    /// together, which bounds what a hostile zone costs.
    ///
    /// A zone taking effect twice a year from 1601 to 9999 states 16798.
    pub const TRANSITIONS_MAX: usize = 1 << 16;

    /// Read a `VTIMEZONE` component into its observances.
    ///
    /// `None` when the component is not a `VTIMEZONE` or carries no `TZID`: a
    /// zone nobody can name is a zone nobody can ask about.
    pub fn of_component(component: &IcalComponent<'_>) -> Option<Self> {
        if !matches!(
            component.name,
            IcalComponentName::Kind(IcalComponentKind::VTimezone)
        ) {
            return None;
        }

        let id = component
            .props
            .iter()
            .find_map(|prop| match (&prop.name, &prop.value) {
                (IcalPropName::Kind(IcalPropKind::TzId), IcalValue::Text(text)) => {
                    Some(text.0.to_string())
                }
                _ => None,
            })?;

        let observances = component
            .components
            .iter()
            .filter_map(IcalTzObservance::of_component)
            .collect();

        // NOTE: RFC 7808 7.1 requires the UTC form; a time without its Z is
        // read as UTC all the same, being the only clock it can mean.
        let until = component
            .props
            .iter()
            .find_map(|prop| match (&prop.name, &prop.value) {
                (IcalPropName::Kind(IcalPropKind::TzUntil), IcalValue::DateTime(date)) => {
                    IcalRecurDateTime::parse(&date.0).ok()
                }
                _ => None,
            })
            .map(|until| until.seconds());

        Some(Self {
            id,
            observances,
            until,
        })
    }

    /// Every zone the `VTIMEZONE`s among a calendar's components define, in
    /// source order: the zones a set or a walk of its instants reads through
    /// when no time zone database completes them.
    pub fn of_components(components: &[IcalComponent<'_>]) -> Vec<Self> {
        components.iter().filter_map(Self::of_component).collect()
    }

    /// The zone a calendar names with the `X-WR-TIMEZONE` extension, if it
    /// names one.
    pub fn x_wr_timezone<'a>(ical: &'a Ical<'_>) -> Option<&'a str> {
        ical.props.iter().find_map(|prop| {
            let IcalPropName::Unknown(name) = &prop.name else {
                return None;
            };

            if !name.eq_ignore_ascii_case("X-WR-TIMEZONE") {
                return None;
            }

            let text = match &prop.value {
                IcalValue::Text(text) => text.0.as_ref(),
                IcalValue::Unknown(value) => value.components.first()?.first()?.as_ref(),
                _ => return None,
            };

            Some(text.trim()).filter(|text| !text.is_empty())
        })
    }

    /// Bring a calendar naming its zone with `X-WR-TIMEZONE` into the form RFC
    /// 5545 states it in, as calendar applications read the extension: every
    /// UTC or floating date-time a `VEVENT`'s `DTSTART`, `DTEND`, `RDATE`,
    /// `RECURRENCE-ID` or `EXDATE` states is told on that zone, under a `TZID`
    /// naming it, a UTC one at the same instant and a floating one at the
    /// same wall-clock time.
    ///
    /// A UTC series on the zone's clock is what makes its rule expand on it:
    /// a weekly event written in UTC otherwise drifts an hour across every
    /// transition. Dates and times already under a `TZID` are left alone, and
    /// so is the whole calendar when `zones` does not define the zone it
    /// names. Returns whether anything was told on it.
    pub fn apply_x_wr_timezone(ical: &mut Ical<'_>, zones: &[IcalTz]) -> bool {
        let Some(name) = Self::x_wr_timezone(ical) else {
            return false;
        };

        let Some(zone) = zones.iter().find(|zone| zone.id == name).cloned() else {
            return false;
        };

        let mut told = false;

        for component in &mut ical.components {
            if !matches!(
                component.name,
                IcalComponentName::Kind(IcalComponentKind::VEvent)
            ) {
                continue;
            }

            for prop in &mut component.props {
                let IcalPropName::Kind(
                    IcalPropKind::DtStart
                    | IcalPropKind::DtEnd
                    | IcalPropKind::RDate
                    | IcalPropKind::RecurrenceId
                    | IcalPropKind::ExDate,
                ) = prop.name
                else {
                    continue;
                };

                if prop
                    .params
                    .iter()
                    .any(|param| matches!(param, IcalParam::TzId(_)))
                {
                    continue;
                }

                let items: Vec<&mut Cow<'_, str>> = match &mut prop.value {
                    IcalValue::DateTime(date) => vec![&mut date.0],
                    IcalValue::DateTimeList(dates) => dates.0.iter_mut().collect(),
                    IcalValue::Period(period) => vec![&mut period.0],
                    _ => continue,
                };

                // NOTE: A date names a day on whichever clock reads it, so a
                // list holding one is left as it is.
                if items.iter().any(|item| !item.contains(['T', 't'])) {
                    continue;
                }

                for item in items {
                    let spelled = item
                        .split('/')
                        .map(|part| zone.told(part))
                        .collect::<Vec<_>>()
                        .join("/");
                    *item = Cow::Owned(spelled);
                }

                prop.params
                    .push(IcalParam::TzId(Cow::Owned(zone.id.clone())));
                told = true;
            }
        }

        told
    }

    /// A date-time, or a period bound, told on this zone: a UTC time at the
    /// same instant, a floating one as it is, a duration left alone.
    pub(crate) fn told(&self, text: &str) -> String {
        if !text.ends_with(['Z', 'z']) {
            return text.to_string();
        }

        let Ok(utc) = IcalRecurDateTime::parse(text) else {
            return text.to_string();
        };

        let at = self.local(utc.seconds());

        format!(
            "{:04}{:02}{:02}T{:02}{:02}{:02}",
            at.year, at.month, at.day, at.hour, at.minute, at.second
        )
    }

    /// The zone a calendar defines under `tzid`, if it defines one.
    pub fn of_calendar(ical: &Ical<'_>, tzid: &str) -> Option<Self> {
        ical.components
            .iter()
            .filter_map(Self::of_component)
            .find(|zone| zone.id == tzid)
    }

    /// The offset in force at a civil local time, or the gap or fold it is in.
    ///
    /// A zone with no observance resolves everything to UTC, stating no offset
    /// to apply. A local time before the first transition takes the offset that
    /// transition says came before it, which is what `TZOFFSETFROM` is for.
    ///
    /// One call materialises what it needs and drops it. A caller asking many
    /// times, as a zoned expansion does, holds the transitions instead
    /// ([`IcalTzTransitions`]).
    pub fn resolve(&self, local: IcalRecurDateTime) -> IcalTzOffset {
        Self::offset(&self.transitions(local.year), local)
    }

    /// Whether a civil local time is one this zone jumps over, so that no
    /// instant answers to it (RFC 5545 3.3.10).
    pub fn is_gap(&self, local: IcalRecurDateTime) -> bool {
        matches!(self.resolve(local), IcalTzOffset::Gap { .. })
    }

    /// The local time this zone's clock shows at an instant, in seconds since
    /// the Unix epoch: the inverse of a resolution, and never ambiguous, since
    /// every instant has exactly one offset in force.
    pub fn local(&self, instant: i64) -> IcalRecurDateTime {
        Self::shown(&self.transitions(Self::local_year(instant)), instant)
    }

    /// The year transitions are materialised up to for the local time at an
    /// instant: the next one, a local time being less than a day from its
    /// instant.
    fn local_year(instant: i64) -> i32 {
        IcalRecurDateTime::from_seconds(instant)
            .year
            .saturating_add(1)
    }

    /// The local time a materialised transition list shows at an instant, the
    /// one answer both [`local`](Self::local) and [`IcalTzTransitions`] give.
    fn shown(transitions: &[IcalTzTransition], instant: i64) -> IcalRecurDateTime {
        let index = transitions.partition_point(|transition| {
            transition.local.seconds() - i64::from(transition.from) <= instant
        });

        let offset = match (index.checked_sub(1), transitions.first()) {
            (Some(index), _) => transitions[index].to,
            (None, Some(transition)) => transition.from,
            (None, None) => 0,
        };

        IcalRecurDateTime::from_seconds(instant + i64::from(offset))
    }

    /// Every transition this zone states up to the end of a year, in
    /// chronological order.
    ///
    /// One onset past the bound is taken from each observance, which is what
    /// makes the list answer for the year itself: a fold reaches back from the
    /// transition that closes it, and a zone whose rules all start later still
    /// states the offset that came before them.
    ///
    /// Each observance is read through [`IcalTzObservance::walk`], and the
    /// list holds at most [`TRANSITIONS_MAX`](Self::TRANSITIONS_MAX): an
    /// observance past that budget, its source order deciding, is read as
    /// taking effect no more.
    pub fn transitions(&self, through: i32) -> Vec<IcalTzTransition> {
        let mut steps = u64::MAX;
        self.transitions_within(through, &mut steps)
    }

    /// [`transitions`](Self::transitions), the list stopping short once no
    /// step is left.
    pub(crate) fn transitions_within(
        &self,
        through: i32,
        steps: &mut u64,
    ) -> Vec<IcalTzTransition> {
        let mut transitions = Vec::new();

        for observance in &self.observances {
            let budget = Self::TRANSITIONS_MAX - transitions.len();

            for onset in observance.walk_within(steps).take(budget) {
                let transition = IcalTzTransition {
                    local: onset,
                    from: observance.from,
                    to: observance.to,
                };

                transitions.push(transition);

                // NOTE: Onsets come out in order, so there is no reason to walk
                // an endless rule past the bound the caller asked for.
                if transition.local.year > through {
                    break;
                }
            }
        }

        transitions.sort_unstable_by_key(|transition| transition.local);
        transitions
    }

    /// What copying it costs, in steps.
    pub(crate) fn size(&self) -> u64 {
        let onsets = |observance: &IcalTzObservance| 1 + observance.onsets.size();
        self.observances.iter().map(onsets).sum()
    }

    /// The offset a materialised transition list puts in force at a local
    /// time, the one resolution both [`resolve`](Self::resolve) and
    /// [`IcalTzTransitions`] answer with.
    fn offset(transitions: &[IcalTzTransition], local: IcalRecurDateTime) -> IcalTzOffset {
        let index = transitions.partition_point(|transition| transition.local <= local);
        let previous = index.checked_sub(1).map(|index| transitions[index]);
        let next = transitions.get(index).copied();

        // NOTE: A local time the last transition jumped over never happened.
        if let Some(transition) = previous
            && transition.to > transition.from
            && local < transition.after_local()
        {
            return IcalTzOffset::Gap {
                before: transition.from,
                after: transition.to,
            };
        }

        // NOTE: A local time the next transition is about to repeat happens
        // twice.
        if let Some(transition) = next
            && transition.to < transition.from
            && local >= transition.after_local()
        {
            return IcalTzOffset::Fold {
                earlier: transition.from,
                later: transition.to,
            };
        }

        match (previous, transitions.first()) {
            (Some(transition), _) => IcalTzOffset::One(transition.to),
            (None, Some(transition)) => IcalTzOffset::One(transition.from),
            (None, None) => IcalTzOffset::One(0),
        }
    }
}

impl IcalTzObservance {
    /// The most onsets one observance is read through.
    ///
    /// A real one takes effect a few times a year at most, 8399 times from
    /// 1601 to 9999, where `FREQ=SECONDLY` from 1970 would take billions.
    pub const ONSETS_MAX: usize = 1 << 14;

    /// The onsets it takes effect at, in order, the first
    /// [`ONSETS_MAX`](Self::ONSETS_MAX) of them: past those it is read as
    /// taking effect no more, so a reading costs a bounded walk.
    pub fn walk(&self) -> impl Iterator<Item = IcalRecurDateTime> + '_ {
        self.onsets
            .expand()
            .map(|onset| onset.start)
            .take(Self::ONSETS_MAX)
    }

    /// [`walk`](Self::walk), over once no step is left.
    pub(crate) fn walk_within<'a>(
        &'a self,
        steps: &'a mut u64,
    ) -> impl Iterator<Item = IcalRecurDateTime> + 'a {
        let mut walk = self.onsets.walk(None, steps);

        iter::from_fn(move || walk.next_within(steps))
            .map(|onset| onset.start)
            .take(Self::ONSETS_MAX)
    }

    /// Read a `STANDARD` or `DAYLIGHT` component into an observance. `None` for
    /// anything else, and for one that states no offsets.
    pub fn of_component(component: &IcalComponent<'_>) -> Option<Self> {
        let daylight = match component.name {
            IcalComponentName::Kind(IcalComponentKind::Daylight) => true,
            IcalComponentName::Kind(IcalComponentKind::Standard) => false,
            _ => return None,
        };

        let mut from = None;
        let mut to = None;

        for prop in &component.props {
            let IcalPropName::Kind(kind) = prop.name else {
                continue;
            };

            let IcalValue::UtcOffset(offset) = &prop.value else {
                continue;
            };

            match kind {
                IcalPropKind::TzOffsetFrom => from = offset.seconds(),
                IcalPropKind::TzOffsetTo => to = offset.seconds(),
                _ => {}
            }
        }

        Some(Self {
            daylight,
            from: from?,
            to: to?,
            onsets: IcalRecurSet::of_component(component),
        })
    }
}
