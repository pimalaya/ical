//! # Clocks
//!
//! The clocks a conversion reads local times on, and the length between two
//! times told on them.
//!
//! JSCalendar states an object's times on one clock, its `timeZone`, where
//! iCalendar lets each property name its own. Telling one on another goes
//! through the instant it names, on the `VTIMEZONE` the calendar defines and,
//! behind the `tzdb` feature, on the bundled database's.
//!
//! ## A length
//!
//! RFC 8984 1.4.6 adds a duration as RFC 5545 3.3.6 does: its days on the
//! start's clock, its hours, minutes and seconds on the timeline after.
//! [`span`](IcalClocks::span) measures one so and [`end`](IcalClocks::end)
//! adds it back, each the other's inverse.

use core::cell::RefCell;

use alloc::{borrow::ToOwned, format, string::String, vec::Vec};

use crate::{
    recur::IcalRecurDateTime,
    tz::{IcalTz, IcalTzTransitions},
    value::duration::IcalDuration,
};

/// A day, in seconds.
const DAY: i64 = 86_400;

/// The first and last civil seconds RFC 5545 can spell, its years having four
/// digits.
const EARLIEST: i64 = IcalRecurDateTime::date(0, 1, 1).seconds();
const LATEST: i64 = IcalRecurDateTime::date(10_000, 1, 1).seconds() - 1;

/// How many years past the one asked for a zone is read through, so a
/// calendar's events rarely read it twice.
#[cfg(feature = "tzdb")]
const MARGIN: i32 = 10;

/// Whether two times are told on two clocks, both of them named: a time with
/// no zone is read on the other's.
pub(crate) fn crosses(zone: Option<&str>, other: Option<&str>) -> bool {
    zone.is_some() && other.is_some() && zone != other
}

/// A civil date-time in the JSCalendar spelling.
pub(crate) fn text(at: IcalRecurDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        at.year, at.month, at.day, at.hour, at.minute, at.second
    )
}

/// The zones one conversion reads times on, each read once.
///
/// No zone at all is a floating clock, read as if on UTC.
pub(crate) struct IcalClocks<'z> {
    /// The zones the calendar defines.
    zones: &'z [IcalTz],
    held: RefCell<Vec<Held>>,
}

/// A zone read, `None` when nothing defines its name.
struct Held {
    id: String,
    through: i32,
    zone: Option<IcalTzTransitions>,
}

impl<'z> IcalClocks<'z> {
    /// The clocks of a calendar defining these zones, none read yet.
    pub(crate) fn new(zones: &'z [IcalTz]) -> Self {
        Self {
            zones,
            held: RefCell::new(Vec::new()),
        }
    }

    /// The instant a time written on a clock names (RFC 5545 3.3.5), or
    /// nothing when no zone defines that clock.
    pub(crate) fn instant(&self, zone: Option<&str>, local: IcalRecurDateTime) -> Option<i64> {
        match zone.filter(|id| !self.is_utc(id)) {
            Some(id) => self.read(id, local.year, |zone| {
                zone.resolve(local).literal_instant(local)
            }),
            None => Some(local.seconds()),
        }
    }

    /// The time a clock shows at an instant, or nothing when no zone defines
    /// it or RFC 5545 cannot spell its year.
    pub(crate) fn local(&self, zone: Option<&str>, instant: i64) -> Option<IcalRecurDateTime> {
        let utc = civil(instant)?;

        match zone.filter(|id| !self.is_utc(id)) {
            Some(id) => self
                .read(id, utc.year + 1, |zone| zone.local(instant))
                .and_then(|local| civil(local.seconds())),
            None => Some(utc),
        }
    }

    /// The length from a start to an end, each written on its own clock.
    ///
    /// Two times on one clock nothing defines are apart by what that clock
    /// shows; on two clocks, one of them undefined, by nothing knowable.
    ///
    /// A day may land in a gap or on the wrong side of a fold, and so past the
    /// end the clock shows it before: one is then taken back.
    pub(crate) fn span(
        &self,
        start: IcalRecurDateTime,
        zone: Option<&str>,
        end: IcalRecurDateTime,
        end_zone: Option<&str>,
    ) -> Option<IcalDuration<'static>> {
        let (zone, end_zone) = self.pair(start, zone, end_zone);
        let until = self.instant(end_zone, end)?;
        let told = self.local(zone, until)?;

        let mut days = (told.seconds() - start.seconds()) / DAY;
        let mut reached = self.days_after(start, zone, days)?;

        while days != 0 && (until - reached).signum() * days.signum() < 0 {
            days -= days.signum();
            reached = self.days_after(start, zone, days)?;
        }

        Some(IcalDuration::from_nominal(days, until - reached))
    }

    /// The time an end's clock shows a length after a start, the inverse of
    /// [`span`](Self::span).
    pub(crate) fn end(
        &self,
        start: IcalRecurDateTime,
        zone: Option<&str>,
        span: &IcalDuration<'_>,
        end_zone: Option<&str>,
    ) -> Option<IcalRecurDateTime> {
        let (zone, end_zone) = self.pair(start, zone, end_zone);
        let (days, seconds) = span.nominal()?;
        let until = self.days_after(start, zone, days)?.checked_add(seconds)?;

        self.local(end_zone, until)
    }

    /// The clocks a start and its end are read on: their own when they name
    /// two, else the start's for both, floating when nothing defines it.
    fn pair<'a>(
        &self,
        start: IcalRecurDateTime,
        zone: Option<&'a str>,
        end_zone: Option<&'a str>,
    ) -> (Option<&'a str>, Option<&'a str>) {
        if crosses(zone, end_zone) {
            return (zone, end_zone);
        }

        let zone = zone.filter(|_| self.instant(zone, start).is_some());
        (zone, zone)
    }

    /// The instant of the same time of day a number of days later.
    fn days_after(&self, start: IcalRecurDateTime, zone: Option<&str>, days: i64) -> Option<i64> {
        let seconds = start.seconds().checked_add(days.checked_mul(DAY)?)?;
        self.instant(zone, civil(seconds)?)
    }

    /// Whether a name is UTC's own, the calendar defining no zone under it.
    fn is_utc(&self, id: &str) -> bool {
        id == "Etc/UTC" || (id == "UTC" && !self.zones.iter().any(|zone| zone.id == id))
    }

    /// Ask a zone about a time in `year`, nothing coming back for a name
    /// nothing defines.
    fn read<T>(
        &self,
        id: &str,
        year: i32,
        ask: impl FnOnce(&mut IcalTzTransitions) -> T,
    ) -> Option<T> {
        let mut held = self.held.borrow_mut();

        let index = match held.iter().position(|held| held.id == id) {
            Some(index) => index,
            None => {
                held.push(self.hold(id, year));
                held.len() - 1
            }
        };

        if held[index].zone.is_some() && held[index].through < year {
            held[index] = self.hold(id, year);
        }

        held[index].zone.as_mut().map(ask)
    }

    /// Read a zone: the calendar's own completed from the database, else the
    /// database's.
    #[cfg(feature = "tzdb")]
    fn hold(&self, id: &str, year: i32) -> Held {
        let through = year.saturating_add(MARGIN);

        Held {
            id: id.to_owned(),
            through,
            zone: crate::tzdb::zone_in(self.zones, id, through).map(IcalTzTransitions::of_zone),
        }
    }

    /// Read a zone: the calendar's own, there being no database to ask.
    #[cfg(not(feature = "tzdb"))]
    fn hold(&self, id: &str, _year: i32) -> Held {
        let own = self.zones.iter().find(|zone| zone.id == id);

        Held {
            id: id.to_owned(),
            through: i32::MAX,
            zone: own.cloned().map(IcalTzTransitions::of_zone),
        }
    }
}

/// The civil date-time a second count names, if RFC 5545 can spell it.
fn civil(seconds: i64) -> Option<IcalRecurDateTime> {
    (EARLIEST..=LATEST)
        .contains(&seconds)
        .then(|| IcalRecurDateTime::from_seconds(seconds))
}
