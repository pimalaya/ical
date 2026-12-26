//! # Local date-times
//!
//! The LocalDateTime of RFC 8984 1.4.5: read, written, and told on the clock
//! of another zone.
//!
//! JSCalendar states every time of an object on one clock, its `timeZone`,
//! where iCalendar states each on its own: a `UNTIL` in UTC beside a zoned
//! start, an `EXDATE` in UTC on a zoned series.

use alloc::{
    borrow::{Cow, ToOwned},
    format,
    string::String,
};

use crate::{recur::IcalRecurDateTime, tz::IcalTz};

/// A LocalDateTime as civil parts, if it is one.
pub(crate) fn parse(text: &str) -> Option<IcalRecurDateTime> {
    IcalRecurDateTime::parse(&text.replace(['-', ':'], "")).ok()
}

/// Civil parts as a LocalDateTime.
pub(crate) fn text(at: IcalRecurDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        at.year, at.month, at.day, at.hour, at.minute, at.second
    )
}

/// A LocalDateTime of the zone `from` told on the clock of the zone `to`.
///
/// Its digits stay when either is floating, or is defined by neither `zones`
/// nor the database.
pub(crate) fn told(local: &str, from: Option<&str>, to: Option<&str>, zones: &[IcalTz]) -> String {
    let told = || {
        let (from, to, at) = (from?, to?, parse(local)?);

        let instant = match from {
            "Etc/UTC" => at.seconds(),
            from => zone(zones, from, at.year)?.resolve(at).literal_instant(at),
        };

        let at = match to {
            "Etc/UTC" => IcalRecurDateTime::from_seconds(instant),
            to => zone(zones, to, at.year)?.local(instant),
        };

        Some(text(at))
    };

    match from == to {
        true => local.to_owned(),
        false => told().unwrap_or_else(|| local.to_owned()),
    }
}

/// The zone a time in `year` is told on: the one `zones` defines under
/// `tzid`, completed from the database, else the database's.
#[cfg(feature = "tzdb")]
pub(crate) fn zone<'z>(zones: &'z [IcalTz], tzid: &str, year: i32) -> Option<Cow<'z, IcalTz>> {
    crate::tzdb::zone_in(zones, tzid, year).map(Cow::Owned)
}

/// The zone a time in `year` is told on: the one `zones` defines under
/// `tzid`, there being no database to ask.
#[cfg(not(feature = "tzdb"))]
pub(crate) fn zone<'z>(zones: &'z [IcalTz], tzid: &str, _year: i32) -> Option<Cow<'z, IcalTz>> {
    zones.iter().find(|zone| zone.id == tzid).map(Cow::Borrowed)
}
