//! # Recurrence set
//!
//! The occurrences a *component* denotes, not the ones a single rule does.
//!
//! RFC 5545 3.8.5 builds the set a `VEVENT` or `VTODO` actually happens on
//! out of five properties, plus the overrides that sit in sibling components.
//!
//! `DTSTART` and every `RRULE` and `RDATE` add instances, every `EXDATE` and
//! `EXRULE` take them away, and a component carrying a `RECURRENCE-ID`
//! replaces one. [`IcalRecurSet`] holds those pieces and
//! [`IcalRecurSetExpand`] walks them.
//!
//! ## Identity, and the order it comes in
//!
//! Every occurrence has two times. Its **identity** is the time the rules
//! place it at, which is what a `RECURRENCE-ID` names and what an `EXDATE`
//! removes. Its **start** is when it actually happens, which is the identity
//! unless an override moved it.
//!
//! Occurrences come out in the chronological order of their *identity*, which
//! is what keeps the walk lazy: nothing is buffered, so an endless rule can
//! be taken from without running it to its end.
//!
//! An override that moves an instance is emitted in the place of the instance
//! it replaces, so its start can fall out of order. A caller that needs
//! starts in order sorts a window of them, which is a decision about a
//! window, not about the walk.
//!
//! ## Civil, on one clock
//!
//! Expansion is civil, as [expansion](crate::recur::expand) is: every time of
//! a set is a civil time on one clock, the one its `DTSTART` is told in
//! ([`IcalRecurSet::zone`]).
//!
//! A time written on another clock is brought onto that one as the set is
//! read, when the zones that define both are given: a UTC `UNTIL`, which RFC
//! 5545 3.3.10 requires beside a zoned `DTSTART`, and an `RDATE`, `EXDATE` or
//! `RECURRENCE-ID` in UTC or under another `TZID` (3.8.5.1, 3.8.4.4), each
//! read as the written `DATE-TIME` it is (3.3.5).
//! [`of_uid`](IcalRecurSet::of_uid) finds the zones among the calendar's own
//! components; [`of_component_in`](IcalRecurSet::of_component_in) and
//! [`with_override_in`](IcalRecurSet::with_override_in) take them. Without
//! them, or on a floating clock, a time is compared as it is written.

use core::cmp::Reverse;

use alloc::{format, string::String, vec, vec::Vec};

use crate::{
    component::{IcalComponent, IcalComponentKind, IcalComponentName},
    param::IcalParam,
    prop::{IcalProp, IcalPropKind, IcalPropName},
    recur::{IcalRecurDateTime, IcalRecurRule, IcalRecurRuleError, expand::IcalRecurExpand, spend},
    tz::{IcalTz, IcalTzTransitions, Zones},
    value::IcalValue,
};

/// The clock a civil date-time is told on (RFC 5545 3.3.4, 3.3.5).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum IcalRecurZone {
    /// A date, or a local time with no zone, read on whichever clock reads it.
    #[default]
    Floating,
    /// A UTC time, written with a trailing `Z`.
    Utc,
    /// A local time in the zone a `TZID` parameter names, verbatim.
    Tz(String),
}

impl IcalRecurZone {
    /// The clock a date property's value is told on: UTC for a value ending in
    /// `Z`, else the zone its `TZID` names, else floating.
    pub(crate) fn of(params: &[IcalParam<'_>], value: &str) -> Self {
        if value.ends_with(['Z', 'z']) {
            return Self::Utc;
        }

        params
            .iter()
            .find_map(|param| match param {
                IcalParam::TzId(tzid) => Some(Self::Tz(String::from(tzid.as_ref()))),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// The same civil time told on another clock, through the zones that
    /// define both, each read as a written `DATE-TIME` (RFC 5545 3.3.5).
    ///
    /// Unchanged when either clock is floating or a zone is not among `zones`:
    /// comparing the times as written is then all there is to do.
    pub(crate) fn tell(
        &self,
        local: IcalRecurDateTime,
        to: &Self,
        zones: &mut Zones<'_>,
        steps: &mut u64,
    ) -> IcalRecurDateTime {
        if !spend(steps, self.size()) {
            return local;
        }

        let instant = match self {
            _ if self == to => return local,
            Self::Floating => return local,
            Self::Utc => local.seconds(),
            Self::Tz(id) => match zones.get(id, steps) {
                Some(zone) => zone.resolve_within(local, steps).literal_instant(local),
                None => return local,
            },
        };

        match to {
            Self::Floating => local,
            Self::Utc => IcalRecurDateTime::from_seconds(instant),
            Self::Tz(id) => match zones.get(id, steps) {
                Some(zone) => zone.local_within(instant, steps),
                None => local,
            },
        }
    }

    /// What copying or comparing it costs, in steps.
    pub(crate) fn size(&self) -> u64 {
        match self {
            Self::Tz(id) => 1 + id.len() as u64 / 64,
            _ => 1,
        }
    }
}

/// One occurrence of a recurrence set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IcalRecurOccurrence {
    /// The instance identity: the time the rules place this occurrence at, and
    /// the value a `RECURRENCE-ID` would carry to name it.
    pub id: IcalRecurDateTime,
    /// When the occurrence actually starts. The same as
    /// [`id`](Self::id) unless an override moved it.
    pub start: IcalRecurDateTime,
    /// The index into [`IcalRecurSet::overrides`] of the override that replaced
    /// this instance, if one did.
    pub over: Option<usize>,
}

/// A component that replaces one instance of a set, keyed by the identity its
/// `RECURRENCE-ID` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IcalRecurOverride {
    /// The identity this override replaces, from its `RECURRENCE-ID`.
    pub id: IcalRecurDateTime,
    /// The overriding start, from the override component's own `DTSTART`.
    pub start: IcalRecurDateTime,
    /// Whether the override carried `RANGE=THISANDFUTURE`, which shifts this
    /// instance and every later one by the same offset.
    pub this_and_future: bool,
}

impl IcalRecurOverride {
    /// Read the override a component carrying a `RECURRENCE-ID` states, its
    /// identity and its start told on the series' clock, `zone`, through the
    /// zones `zones` defines (see the [module](self) header).
    ///
    /// `None` for a component with no `RECURRENCE-ID` or no start to move the
    /// instance to (its `DTSTART`, or a task's `DUE`), which is not an
    /// override.
    pub fn of_component(
        component: &IcalComponent<'_>,
        zone: &IcalRecurZone,
        zones: &[IcalTz],
    ) -> Option<Self> {
        let mut steps = u64::MAX;
        let mut zones = Zones::of(zones, &mut steps);

        Self::read(component, zone, &mut zones, &mut steps)
    }

    /// [`of_component`](Self::of_component), through zones held already.
    fn read(
        component: &IcalComponent<'_>,
        zone: &IcalRecurZone,
        zones: &mut Zones<'_>,
        steps: &mut u64,
    ) -> Option<Self> {
        let recurrence_id = component
            .props
            .iter()
            .find(|prop| matches!(prop.name, IcalPropName::Kind(IcalPropKind::RecurrenceId)))?;

        let id = date_of(recurrence_id, zone, zones, steps);
        let this_and_future = recurrence_id.params.iter().any(|param| {
            matches!(param, IcalParam::Range(range) if range.eq_ignore_ascii_case("THISANDFUTURE"))
        });

        let start = anchor_of(component).and_then(|prop| date_of(prop, zone, zones, steps));

        Some(Self {
            id: id?,
            start: start?,
            this_and_future,
        })
    }
}

/// The recurrence set of one component: what adds, subtracts and overrides.
///
/// Build one from a decoded component with
/// [`of_component`](Self::of_component), or by hand, and walk it with
/// [`expand`](Self::expand).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IcalRecurSet {
    /// The clock every time of the set is told on: its `DTSTART`'s.
    pub zone: IcalRecurZone,
    /// The `DTSTART`, always the first instance of the set (RFC 5545 3.8.2.4),
    /// or a task's `DUE` when it has none (RFC 8984 4.3.3).
    pub start: Option<IcalRecurDateTime>,
    /// Every `RRULE`.
    pub rules: Vec<IcalRecurRule>,
    /// Every date named by an `RDATE`, in order. A period item contributes its
    /// start.
    pub dates: Vec<IcalRecurDateTime>,
    /// Every `EXRULE`, deprecated by RFC 5545 but still on the wire.
    pub exrules: Vec<IcalRecurRule>,
    /// Every date-time named by an `EXDATE`, in order, and every date when the
    /// `DTSTART` is a date too.
    pub exdates: Vec<IcalRecurDateTime>,
    /// Every day an `EXDATE` of value type `DATE` names beside a `DATE-TIME`
    /// `DTSTART`, at midnight, in order: an instance whose identity falls on
    /// one is excluded, the day read on the set's clock.
    ///
    /// RFC 5545 3.8.5.1 wants the two of one type, and producers write the
    /// day they mean anyway. libical, recurring-ical-events and ical.js
    /// all remove that day's instances.
    pub exdays: Vec<IcalRecurDateTime>,
    /// The overrides that replace instances, in order of identity.
    pub overrides: Vec<IcalRecurOverride>,
}

impl IcalRecurSet {
    /// Read the set a decoded component denotes, its overrides aside, every
    /// time compared as it is written.
    ///
    /// A component with no `DTSTART` and no `RDATE` denotes nothing and comes
    /// back empty rather than as an error: this is the liberal side of the
    /// crate. A malformed date or rule is skipped for the same reason.
    pub fn of_component(component: &IcalComponent<'_>) -> Self {
        Self::of_component_in(component, &[])
    }

    /// Read the set a decoded component denotes, its overrides aside, a time
    /// written on another clock than its `DTSTART`'s told on that one through
    /// the zones `zones` defines (see the [module](self) header).
    pub fn of_component_in(component: &IcalComponent<'_>, zones: &[IcalTz]) -> Self {
        let mut steps = u64::MAX;
        let mut zones = Zones::of(zones, &mut steps);

        Self::read(component, &mut zones, &mut steps)
    }

    /// [`of_component_in`](Self::of_component_in), through zones held
    /// already, the set stopping short once no step is left.
    pub(crate) fn read(
        component: &IcalComponent<'_>,
        zones: &mut Zones<'_>,
        steps: &mut u64,
    ) -> Self {
        let mut set = Self::default();
        let mut timed = false;

        if let Some(start) = anchor_of(component)
            && let Some(text) = text_of(&start.value)
        {
            set.zone = IcalRecurZone::of(&start.params, text);
            set.start = IcalRecurDateTime::parse(text).ok();
            timed = !is_date(text);
        }

        for prop in &component.props {
            let IcalPropName::Kind(kind) = prop.name else {
                continue;
            };

            match kind {
                IcalPropKind::RRule => set.rules.extend(rule_of(prop, &set.zone, zones, steps)),
                IcalPropKind::ExRule => {
                    set.exrules.extend(rule_of(prop, &set.zone, zones, steps));
                }
                IcalPropKind::RDate => {
                    for (date, _) in dates_of(prop, &set.zone, zones, steps) {
                        set.dates.push(date);
                    }
                }
                IcalPropKind::ExDate => {
                    for (date, day) in dates_of(prop, &set.zone, zones, steps) {
                        match day && timed {
                            true => set.exdays.push(date),
                            false => set.exdates.push(date),
                        }
                    }
                }
                _ => {}
            }
        }

        set.dates.sort_unstable();
        set.dates.dedup();
        set.exdates.sort_unstable();
        set.exdates.dedup();
        set.exdays.sort_unstable();
        set.exdays.dedup();

        set
    }

    /// Add the override a sibling component carrying a `RECURRENCE-ID` states,
    /// its times compared as they are written.
    ///
    /// A component with no `RECURRENCE-ID`, or with no `DTSTART` to move the
    /// instance to, is not an override and is ignored.
    pub fn with_override(&mut self, component: &IcalComponent<'_>) -> &mut Self {
        self.with_override_in(component, &[])
    }

    /// Add the override a sibling component states, its `RECURRENCE-ID` and
    /// its `DTSTART` told on the set's clock through the zones `zones` defines,
    /// as [`IcalRecurOverride::of_component`] reads them.
    pub fn with_override_in(
        &mut self,
        component: &IcalComponent<'_>,
        zones: &[IcalTz],
    ) -> &mut Self {
        if let Some(over) = IcalRecurOverride::of_component(component, &self.zone, zones) {
            self.overrides.push(over);
            self.overrides.sort_by_key(|over| over.id);
        }

        self
    }

    /// The set a whole calendar denotes for one `UID`: the series component,
    /// plus every sibling that overrides an instance of it, every time told on
    /// the series' clock through the `VTIMEZONE`s among `components`.
    ///
    /// The series is the component carrying that `UID` with no
    /// `RECURRENCE-ID`; every other one carrying it is an override.
    pub fn of_uid(components: &[IcalComponent<'_>], uid: &str) -> Self {
        Self::of_uid_in(components, uid, &IcalTz::of_components(components))
    }

    /// The set a whole calendar denotes for one `UID`, as
    /// [`of_uid`](Self::of_uid) reads it, every time told through `zones`
    /// rather than through the calendar's own `VTIMEZONE`s alone, such as the
    /// list `tzdb::zones` completes from the database.
    pub fn of_uid_in(components: &[IcalComponent<'_>], uid: &str, zones: &[IcalTz]) -> Self {
        let mut steps = u64::MAX;
        let mut zones = Zones::of(zones, &mut steps);
        let (_, mut set, overrides) = read_uid(components, uid, &mut zones, &mut steps);
        set.overrides = overrides.into_iter().map(|(over, _)| over).collect();
        set
    }

    /// Walk the set, lazily, in identity order.
    pub fn expand(&self) -> IcalRecurSetExpand<'_> {
        let mut steps = u64::MAX;
        self.walk(None, &mut steps)
    }

    /// Walk the set against a time zone, dropping the instances its rules
    /// generate at local times the zone jumps over (RFC 5545 3.3.10).
    ///
    /// The filter sits on the rule streams alone. An `RDATE` does not generate
    /// an instance, it names one, so a date written into one is as deliberate
    /// as a lone `DTSTART` and is kept whatever the zone says of it.
    pub fn expand_in_zone(&self, zone: &IcalTz) -> IcalRecurSetExpand<'_> {
        let mut steps = u64::MAX;
        self.walk(Some(&IcalTzTransitions::of_zone(zone.clone())), &mut steps)
    }

    /// Whether every rule of the set ends on a day before its `DTSTART`.
    ///
    /// RFC 5545 3.8.5.3 counts `DTSTART` as the first instance, but such a
    /// series is what a client writes when the first instance and every one
    /// after it are deleted, so its `DTSTART` is no instance either. The day
    /// is what is compared, so an `UNTIL` written as a date beside a
    /// date-time start on the same day cuts nothing.
    fn is_cut_before_start(&self) -> bool {
        let Some(start) = self.start else {
            return false;
        };

        let day = |at: IcalRecurDateTime| (at.year, at.month, at.day);

        !self.rules.is_empty()
            && self
                .rules
                .iter()
                .all(|rule| rule.until.is_some_and(|until| day(until) < day(start)))
    }

    /// The walk both expansions are, with and without a zone to filter by,
    /// each rule holding a copy of it. It walks nowhere when the steps left
    /// do not cover those.
    pub(crate) fn walk(
        &self,
        zone: Option<&IcalTzTransitions>,
        steps: &mut u64,
    ) -> IcalRecurSetExpand<'_> {
        let rules = (self.rules.len() + self.exrules.len()) as u64;
        let zoned = zone.map_or(0, IcalTzTransitions::size);
        let paid = spend(steps, 1 + self.size() + rules.saturating_mul(zoned));

        let start = self.start.filter(|_| paid);

        let stream = |rule: &IcalRecurRule| {
            let expand = IcalRecurExpand::new(rule.clone(), start?);

            Some(match zone {
                Some(zone) => expand.in_transitions(zone.clone()),
                None => expand,
            })
        };

        IcalRecurSetExpand {
            set: self,
            streams: self.rules.iter().filter_map(stream).collect(),
            heads: vec![None; self.rules.len()],
            primed: false,
            // NOTE: The literal sources: DTSTART, the RDATEs, and the identity
            // of every override, which is an instance whether or not a rule
            // generates it.
            literals: {
                let mut literals: Vec<IcalRecurDateTime> = start
                    .filter(|_| !self.is_cut_before_start())
                    .into_iter()
                    .collect();
                if paid {
                    literals.extend(self.dates.iter().copied());
                    literals.extend(self.overrides.iter().map(|over| over.id));
                }
                literals.sort_unstable();
                literals.dedup();
                literals
            },
            literal: 0,
            exrules: self.exrules.iter().filter_map(stream).collect(),
            exheads: vec![None; self.exrules.len()],
            last: None,
            weight: 1 + (rules + self.overrides.len() as u64) / 8,
        }
    }

    /// Whether an `EXDATE` names an identity, or the day it falls on.
    fn lists_excluded(&self, id: IcalRecurDateTime) -> bool {
        let day = IcalRecurDateTime::date(id.year, id.month, id.day);

        self.exdates.binary_search(&id).is_ok() || self.exdays.binary_search(&day).is_ok()
    }

    /// Whether the full walk yields the identity of an override, which it is
    /// unless an `EXDATE` or an `EXRULE` removes it.
    pub(crate) fn keeps(&self, id: IcalRecurDateTime, steps: &mut u64) -> bool {
        if self.lists_excluded(id) {
            return false;
        }

        let Some(start) = self.start else {
            return true;
        };

        self.exrules.iter().all(|rule| {
            if !spend(steps, 1 + rule.size()) {
                return false;
            }

            let mut expand = IcalRecurExpand::new(rule.clone(), start);
            expand.skip_to(id);
            expand.stop_after(id);
            expand.next_within(steps) != Some(id)
        })
    }

    /// What copying it costs, in steps.
    pub(crate) fn size(&self) -> u64 {
        let dates = self.dates.len() + self.exdates.len() + self.exdays.len();
        let rules = self.rules.iter().chain(&self.exrules);

        (dates + self.overrides.len()) as u64 + rules.map(|rule| 1 + rule.size()).sum::<u64>()
    }
}

/// The lazy walk of an [`IcalRecurSet`], in identity order.
///
/// A k-way merge over the rule expansions and the literal dates, exclusions
/// applied as it goes: an `EXDATE` is a membership test, an `EXRULE` another
/// lazy stream in step. Only the wire-literal lists are ever materialised.
pub struct IcalRecurSetExpand<'a> {
    set: &'a IcalRecurSet,
    streams: Vec<IcalRecurExpand>,
    heads: Vec<Option<IcalRecurDateTime>>,
    primed: bool,
    literals: Vec<IcalRecurDateTime>,
    literal: usize,
    exrules: Vec<IcalRecurExpand>,
    exheads: Vec<Option<IcalRecurDateTime>>,
    last: Option<IcalRecurDateTime>,
    /// What placing one identity costs, in steps: every rule is asked for its
    /// next, every override for its own.
    weight: u64,
}

impl Iterator for IcalRecurSetExpand<'_> {
    type Item = IcalRecurOccurrence;

    fn next(&mut self) -> Option<Self::Item> {
        let mut steps = u64::MAX;
        self.next_within(&mut steps)
    }
}

impl IcalRecurSetExpand<'_> {
    /// The next occurrence within `steps`, lowered by what finding it takes:
    /// `None` once the walk is over, or once no step is left, which the steps
    /// tell apart (see the [recurrence](crate::recur) header).
    ///
    /// Taking so many occurrences from the walk is no bound where every one is
    /// removed, by an `EXRULE` say: the next is then looked for up to the last
    /// year. A walk out of steps does not resume with more.
    pub fn next_within(&mut self, steps: &mut u64) -> Option<IcalRecurOccurrence> {
        loop {
            let id = self.next_id(steps)?;

            if self.excluded(id, steps) {
                continue;
            }

            if *steps == 0 {
                return None;
            }

            let over = self.set.overrides.iter().position(|over| over.id == id);

            let start = match over {
                Some(index) => self.set.overrides[index].start,
                None => IcalRecurDateTime::from_seconds(id.seconds() + self.shift(id)),
            };

            return Some(IcalRecurOccurrence { id, start, over });
        }
    }

    /// Skips every identity before `from`, so that the next occurrence yielded
    /// is the first whose identity is at or after it.
    ///
    /// Each rule jumps as [`IcalRecurExpand::skip_to`] explains, so bounding
    /// the walk to a window costs the window rather than the whole history
    /// since `DTSTART`. An override whose identity falls before `from` is
    /// skipped with the rest even when its own start lands later: a caller
    /// placing moved instances looks through
    /// [`overrides`](IcalRecurSet::overrides) for those.
    pub fn skip_to(&mut self, from: IcalRecurDateTime) -> &mut Self {
        for stream in self.streams.iter_mut().chain(&mut self.exrules) {
            stream.skip_to(from);
        }

        if self.primed {
            for (index, head) in self.heads.iter_mut().enumerate() {
                if head.is_some_and(|held| held < from) {
                    *head = self.streams[index].next();
                }
            }
        }

        let literal = self.literals.partition_point(|held| *held < from);
        self.literal = self.literal.max(literal);

        self
    }

    /// Ends every rule after `until` at the latest, to be called before any
    /// occurrence is asked for.
    ///
    /// Beside [`skip_to`](Self::skip_to) it bounds the walk to a window, so
    /// that a series whose every occurrence is removed is not followed past
    /// it. A date or an override past `until` is still yielded, none of them
    /// being generated by a rule.
    pub fn stop_after(&mut self, until: IcalRecurDateTime) -> &mut Self {
        for stream in self.streams.iter_mut().chain(&mut self.exrules) {
            stream.stop_after(until);
        }

        self
    }

    /// The next identity in chronological order, deduplicated across sources,
    /// `None` once no step is left too, a rule out of steps reading as one
    /// that is over.
    fn next_id(&mut self, steps: &mut u64) -> Option<IcalRecurDateTime> {
        loop {
            if !self.primed {
                for (index, stream) in self.streams.iter_mut().enumerate() {
                    self.heads[index] = stream.next_within(steps);
                }
                self.primed = true;
            }

            if !spend(steps, self.weight) {
                return None;
            }

            let from_rules = self.heads.iter().flatten().min().copied();
            let from_literals = self.literals.get(self.literal).copied();

            let next = match (from_rules, from_literals) {
                (Some(rule), Some(literal)) => rule.min(literal),
                (Some(rule), None) => rule,
                (None, Some(literal)) => literal,
                (None, None) => return None,
            };

            // NOTE: Consume every source sitting on it, so an instance a rule
            // and an RDATE both name is yielded once.
            for (index, head) in self.heads.iter_mut().enumerate() {
                if *head == Some(next) {
                    *head = self.streams[index].next_within(steps);
                }
            }
            if from_literals == Some(next) {
                self.literal += 1;
            }

            // NOTE: A rule and a literal can still collide across iterations
            // when a stream repeats a value; the last-yielded guard makes the
            // walk strictly increasing whatever the sources do.
            if self.last == Some(next) {
                continue;
            }

            self.last = Some(next);
            return Some(next);
        }
    }

    /// Whether an identity is excluded, by an `EXDATE` or an `EXRULE`.
    fn excluded(&mut self, id: IcalRecurDateTime, steps: &mut u64) -> bool {
        if self.set.lists_excluded(id) {
            return true;
        }

        for (index, stream) in self.exrules.iter_mut().enumerate() {
            // NOTE: Advance this exception stream up to the candidate: it is
            // sorted, so anything it has already passed can never match again.
            while self.exheads[index].is_none_or(|head| head < id) {
                match stream.next_within(steps) {
                    Some(next) => self.exheads[index] = Some(next),
                    None => break,
                }
            }

            if self.exheads[index] == Some(id) {
                return true;
            }
        }

        false
    }

    /// The offset every `RANGE=THISANDFUTURE` override in force at `id`
    /// applies, in seconds. The latest one wins, as a later override restates
    /// the shift rather than compounding it.
    fn shift(&self, id: IcalRecurDateTime) -> i64 {
        self.set
            .overrides
            .iter()
            .rfind(|over| over.this_and_future && over.id <= id)
            .map(|over| over.start.seconds() - over.id.seconds())
            .unwrap_or(0)
    }
}

/// The text of a date-ish value: a date, a date-time, or a list's first item.
pub(crate) fn text_of<'v>(value: &'v IcalValue<'_>) -> Option<&'v str> {
    match value {
        IcalValue::Date(date) => Some(&date.0),
        IcalValue::DateTime(date) => Some(&date.0),
        IcalValue::DateTimeList(dates) => dates.0.first().map(|date| date.as_ref()),
        _ => None,
    }
}

/// The civil date a date-ish property names, told on `zone`'s clock.
fn date_of(
    prop: &IcalProp<'_>,
    zone: &IcalRecurZone,
    zones: &mut Zones<'_>,
    steps: &mut u64,
) -> Option<IcalRecurDateTime> {
    let text = text_of(&prop.value)?;
    let local = IcalRecurDateTime::parse(text).ok()?;

    Some(IcalRecurZone::of(&prop.params, text).tell(local, zone, zones, steps))
}

/// Every civil date a list property names, told on `zone`'s clock, and
/// whether it is written as a date. A period item (`start/end` or
/// `start/duration`, which `RDATE` admits) contributes its start. An item is
/// in UTC or on the property's own clock, which is read once for all.
fn dates_of(
    prop: &IcalProp<'_>,
    zone: &IcalRecurZone,
    zones: &mut Zones<'_>,
    steps: &mut u64,
) -> Vec<(IcalRecurDateTime, bool)> {
    // NOTE: A single-valued RDATE or EXDATE, however it was built, reads as a
    // list of one.
    let items: Vec<&str> = match &prop.value {
        IcalValue::DateTimeList(dates) => dates.0.iter().map(|item| item.as_ref()).collect(),
        value => text_of(value).into_iter().collect(),
    };

    let named = IcalRecurZone::of(&prop.params, "");
    let mut dates = Vec::new();

    for item in items {
        if !spend(steps, 1) {
            break;
        }

        let start = item.split('/').next().unwrap_or(item);

        let Ok(local) = IcalRecurDateTime::parse(start) else {
            continue;
        };

        let clock = match start.ends_with(['Z', 'z']) {
            true => &IcalRecurZone::Utc,
            false => &named,
        };

        dates.push((clock.tell(local, zone, zones, steps), is_date(start)));
    }

    dates
}

/// Whether a date-ish text is a `DATE` rather than a `DATE-TIME`.
fn is_date(text: &str) -> bool {
    !text.contains(['T', 't'])
}

/// The rule a recurrence property states, when it states a readable one, its
/// `UNTIL` told on `zone`'s clock when it is written in UTC.
fn rule_of(
    prop: &IcalProp<'_>,
    zone: &IcalRecurZone,
    zones: &mut Zones<'_>,
    steps: &mut u64,
) -> Option<IcalRecurRule> {
    let IcalValue::Recur(recur) = &prop.value else {
        return None;
    };

    let mut rule = IcalRecurRule::parse(&recur.0)
        .or_else(|_| parse_liberally(&recur.0))
        .ok()?;

    // NOTE: The parsed bound has dropped the `Z`, so the raw part says which
    // clock it was on: UTC, or the start's own (RFC 5545 3.3.10).
    let utc = recur.0.split(';').any(|part| {
        part.split_once('=').is_some_and(|(name, value)| {
            name.trim().eq_ignore_ascii_case("UNTIL") && value.trim().ends_with(['Z', 'z'])
        })
    });

    if utc && let Some(until) = rule.until {
        rule.until = Some(IcalRecurZone::Utc.tell(until, zone, zones, steps));
    }

    Some(rule)
}

/// A rule read part by part, a part whose value is malformed dropped rather
/// than the whole rule, so `COUNT=-1` beside a sound `UNTIL` still bounds by
/// the `UNTIL`. What one part reads as depends on no other but `FREQ`, so
/// each is tried beside that one alone. The strict reading stays
/// [`IcalRecurRule::parse`]'s, and validation reports the part.
fn parse_liberally(text: &str) -> Result<IcalRecurRule, IcalRecurRuleError> {
    let parts: Vec<&str> = text
        .split(';')
        .filter(|part| !part.trim().is_empty())
        .collect();

    let is_freq = |part: &&str| {
        part.split_once('=')
            .is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case("FREQ"))
    };

    // NOTE: FREQ first, so every other part is tried against a rule that
    // has one.
    let mut kept: Vec<&str> = parts.iter().copied().filter(is_freq).take(1).collect();
    let freq = kept.first().copied().unwrap_or_default();

    for part in parts.iter().filter(|part| !is_freq(part)) {
        if IcalRecurRule::parse(&format!("{freq};{part}")).is_ok() {
            kept.push(part);
        }
    }

    IcalRecurRule::parse(&kept.join(";"))
}

/// The series one `UID` of a calendar reads as, its set with no override yet,
/// and the overrides that stand against it, in identity order, each component
/// told by its place in `components`. What is read stops short once no step
/// is left.
///
/// The series is the component with no `RECURRENCE-ID` and the highest
/// `SEQUENCE` (RFC 5545 3.8.7.4), the last listed of equals. Of the overrides
/// naming one instance the highest `SEQUENCE` wins, the first listed of
/// equals. An override carrying a rule of its own, with a lower `SEQUENCE`
/// than the series, and naming an instance the series does not generate, is
/// a former series a reschedule left behind, and is dropped.
pub(crate) fn read_uid(
    components: &[IcalComponent<'_>],
    uid: &str,
    zones: &mut Zones<'_>,
    steps: &mut u64,
) -> (Option<usize>, IcalRecurSet, Vec<(IcalRecurOverride, usize)>) {
    let affordable = spend(steps, 4 * search(components, uid));

    let ours = || {
        components
            .iter()
            .enumerate()
            .filter(move |(_, component)| affordable && uid_of(component) == Some(uid))
    };

    // NOTE: The series first, whatever order the calendar lists them in,
    // since an override is told on the series' clock.
    let series = ours()
        .filter(|(_, component)| !has(component, IcalPropKind::RecurrenceId))
        .max_by_key(|(_, component)| sequence_of(component));

    let set = series
        .map(|(_, series)| IcalRecurSet::read(series, zones, steps))
        .unwrap_or_default();

    let floor = series.map_or(0, |(_, series)| sequence_of(series));
    let mut overrides: Vec<(IcalRecurOverride, usize)> = Vec::new();

    for (place, component) in ours().filter(|(_, c)| has(c, IcalPropKind::RecurrenceId)) {
        let Some(over) = IcalRecurOverride::read(component, &set.zone, zones, steps) else {
            continue;
        };

        let stale = has(component, IcalPropKind::RRule)
            && sequence_of(component) < floor
            && !generates(&set, over.id, steps);

        if *steps == 0 {
            break;
        }

        if !stale {
            overrides.push((over, place));
        }
    }

    overrides
        .sort_by_cached_key(|(over, place)| (over.id, Reverse(sequence_of(&components[*place]))));
    overrides.dedup_by_key(|(over, _)| over.id);

    (series.map(|(place, _)| place), set, overrides)
}

/// What looking through components for those of a `UID` costs, in steps.
fn search(components: &[IcalComponent<'_>], uid: &str) -> u64 {
    let looked: u64 = components
        .iter()
        .map(|component| 1 + component.props.len() as u64 / 8)
        .sum();

    looked.saturating_mul(1 + uid.len() as u64 / 64)
}

/// Whether a set with no override generates an identity.
fn generates(set: &IcalRecurSet, id: IcalRecurDateTime, steps: &mut u64) -> bool {
    let mut walk = set.walk(None, steps);
    walk.skip_to(id);
    walk.next_within(steps)
        .is_some_and(|occurrence| occurrence.id == id)
}

/// The `SEQUENCE` of a component, 0 when it carries none.
fn sequence_of(component: &IcalComponent<'_>) -> i64 {
    component
        .props
        .iter()
        .find_map(|prop| match (&prop.name, &prop.value) {
            (IcalPropName::Kind(IcalPropKind::Sequence), IcalValue::Integer(integer)) => {
                integer.get()
            }
            _ => None,
        })
        .unwrap_or(0)
}

/// The property a component's occurrences start from: its `DTSTART`, else for
/// a task its `DUE`, by which RFC 8984 4.3.3 recurs a task with no start.
pub(crate) fn anchor_of<'a, 'v>(component: &'a IcalComponent<'v>) -> Option<&'a IcalProp<'v>> {
    let find = |kind| {
        component
            .props
            .iter()
            .find(move |prop| matches!(prop.name, IcalPropName::Kind(found) if found == kind))
    };

    find(IcalPropKind::DtStart).or_else(|| match component.name {
        IcalComponentName::Kind(IcalComponentKind::VTodo) => find(IcalPropKind::Due),
        _ => None,
    })
}

/// The `UID` of a component, if it carries one.
fn uid_of<'a>(component: &'a IcalComponent<'_>) -> Option<&'a str> {
    component.props.iter().find_map(|prop| {
        if !matches!(prop.name, IcalPropName::Kind(IcalPropKind::Uid)) {
            return None;
        }

        match &prop.value {
            IcalValue::Text(text) => Some(&*text.0),
            _ => None,
        }
    })
}

/// Whether a component carries a property of the given kind.
pub(crate) fn has(component: &IcalComponent<'_>, kind: IcalPropKind) -> bool {
    component
        .props
        .iter()
        .any(|prop| matches!(prop.name, IcalPropName::Kind(k) if k == kind))
}
