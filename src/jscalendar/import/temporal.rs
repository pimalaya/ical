//! # Temporal members
//!
//! A JSCalendar start, duration and recurrence read back as `DTSTART`,
//! `DTEND` or `DUE`, `RRULE`, `RDATE` and `EXDATE`.
//!
//! RFC 8984 states a start as a local date-time plus a `timeZone` member, so
//! the zone comes back as a `TZID` parameter and the digits as the value. A
//! `duration` becomes the end the component version of the model wants.

use alloc::{
    borrow::{Cow, ToOwned},
    format,
    string::String,
    vec::Vec,
};

use serde_json::Value;

use crate::{
    jcal::datetime::datetime_from_json,
    jscalendar::{
        clock::{self, IcalClocks, crosses},
        hatch::IcalConverted,
        import::{RULE_ORDER, scalar, text_prop},
    },
    param::{IcalParam, IcalParamKind},
    prop::{IcalProp, IcalPropKind},
    recur::IcalRecurDateTime,
    value::{
        IcalValue,
        datetime::{IcalDate, IcalDateTime},
        duration::IcalDuration,
    },
};

/// A temporal property, as a `DATE` when the object is shown without a time
/// and a `DATE-TIME` otherwise.
pub(super) fn temporal(
    record: IcalConverted<'_>,
    text: &str,
    zone: Option<&str>,
    date_only: bool,
) -> IcalProp<'static> {
    let mut prop = text_prop(record, basic(text));
    let basic = match &prop.value {
        IcalValue::Text(text) => text.0.clone(),
        _ => Cow::Borrowed(""),
    };

    let declared = prop
        .params
        .iter()
        .any(|param| matches!(param, IcalParam::Value(_)));

    let date = date_only
        || (declared
            && prop.params.iter().any(|param| {
                matches!(param, IcalParam::Value(slot) if slot.eq_ignore_ascii_case("DATE"))
            }));

    match date {
        true => {
            let day = basic.split('T').next().unwrap_or_default().to_owned();
            prop.value = IcalValue::Date(IcalDate(Cow::Owned(day)));

            if !declared {
                prop.params.push(IcalParam::Value(Cow::Borrowed("DATE")));
            }
        }
        // NOTE: A UTC date-time says its zone in its own Z; no zone at all is
        // floating time (RFC 8984 4.7.1), a value with neither a Z nor a TZID.
        false if zone == Some("Etc/UTC") => {
            prop.value = IcalValue::DateTime(IcalDateTime(Cow::Owned(format!("{basic}Z"))))
        }
        false => prop.value = IcalValue::DateTime(IcalDateTime(basic)),
    }

    // NOTE: RFC 5545 gives a DATE no time zone to be in, but a calendar that
    // wrote one on a date is where the object's own zone came from, so it goes
    // back where it was found.
    if let Some(zone) = zone.filter(|zone| *zone != "Etc/UTC") {
        prop.params
            .push(IcalParam::TzId(Cow::Owned(zone.to_owned())));
    }

    prop
}

/// A `RDATE`, `EXDATE` or `RECURRENCE-ID` naming one occurrence, in the time
/// zone of the series it belongs to.
pub(super) fn occurrence(
    kind: IcalPropKind,
    id: &str,
    zone: Option<&str>,
    date_only: bool,
) -> IcalProp<'static> {
    let record = IcalConverted {
        name: Cow::Owned((*kind).to_owned()),
        value_type: None,
        params: Vec::new(),
    };

    temporal(record, id, zone, date_only)
}

/// A task's `DUE`, told back on the clock its record names when that is not
/// the object's.
pub(super) fn due(
    mut record: IcalConverted<'_>,
    text: &str,
    zone: Option<&str>,
    date_only: bool,
    clocks: &IcalClocks<'_>,
) -> IcalProp<'static> {
    let due_zone = recorded_zone(&mut record);
    let due_zone = due_zone
        .as_deref()
        .filter(|_| !date_only && crosses(zone, due_zone.as_deref()));

    let told = due_zone.and_then(|_| {
        let due = IcalRecurDateTime::parse(&basic(text)).ok()?;
        clocks.local(due_zone, clocks.instant(zone, due)?)
    });

    match told {
        Some(told) => temporal(record, &clock::text(told), due_zone, false),
        None => temporal(record, text, zone, date_only),
    }
}

/// How an object ends: at a `DTEND` when its duration was one or its end is
/// told on a clock of its own, else for its `DURATION`. Also whether its
/// `endTimeZone`, the second of `zones` beside its `timeZone`, was told.
///
/// The clock of an end is that member or the one the record names. An end no
/// calendar reaches stays a `DURATION`.
pub(super) fn end(
    mut record: IcalConverted<'_>,
    start: Option<&str>,
    span: &str,
    zones: (Option<&str>, Option<&str>),
    date_only: bool,
    clocks: &IcalClocks<'_>,
) -> (IcalProp<'static>, bool) {
    let recorded = recorded_zone(&mut record);
    let (zone, named) = zones;
    let named = named.filter(|_| !date_only && crosses(zone, named));
    let recorded = recorded
        .as_deref()
        .filter(|_| !date_only && crosses(zone, recorded.as_deref()));

    let was_end = record.name.eq_ignore_ascii_case("DTEND");
    let start = start.and_then(|start| IcalRecurDateTime::parse(&basic(start)).ok());

    let ends = |end_zone: Option<&str>| {
        let zone = zone.filter(|_| !date_only);
        let end = clocks.end(start?, zone, &IcalDuration::from(span), end_zone)?;
        Some(clock::text(end))
    };

    if let Some(end_zone) = named.or(recorded.filter(|_| was_end))
        && let Some(end) = ends(Some(end_zone))
    {
        record.name = Cow::Borrowed("DTEND");
        return (
            temporal(record, &end, Some(end_zone), false),
            named.is_some(),
        );
    }

    if was_end && let Some(end) = ends(zone.filter(|_| !date_only)) {
        return (temporal(record, &end, zone, date_only), false);
    }

    if was_end {
        record.name = Cow::Borrowed("DURATION");
        record.value_type = None;
    }

    (text_prop(record, span.to_owned()), false)
}

/// The zone a record names, taken off it: the property is written with the
/// zone it ends up told on.
fn recorded_zone(record: &mut IcalConverted<'_>) -> Option<String> {
    let index = record
        .params
        .iter()
        .position(|param| param.kind() == Some(IcalParamKind::TzId))?;

    Some(record.params.remove(index).scalar().into_owned())
}

/// A JSCalendar date-time back in the iCalendar basic spelling.
pub(super) fn basic(text: &str) -> String {
    datetime_from_json(text).unwrap_or_else(|| text.to_owned())
}

/// A RecurrenceRule object back in the `RECUR` spelling.
///
/// Its `UNTIL` takes the value type of the start (RFC 5545 3.3.10): a date
/// for an object shown without a time, else a date-time, in UTC when the
/// object is zoned and something defines the zone, else on
/// the object's own clock.
pub(super) fn rule_from_json(
    rule: &Value,
    zone: Option<&str>,
    date_only: bool,
    clocks: &IcalClocks<'_>,
) -> String {
    let Some(object) = rule.as_object() else {
        return rule.as_str().unwrap_or_default().to_owned();
    };

    let mut parts: Vec<String> = Vec::new();

    for name in RULE_ORDER {
        let Some(value) = object.get(rule_member(name).unwrap_or(name)) else {
            continue;
        };

        let text = match (name, value) {
            ("UNTIL", Value::String(until)) => {
                let basic = basic(until);

                match zone {
                    _ if date_only => basic
                        .split(['T', 't'])
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                    None => basic,
                    Some("Etc/UTC") => format!("{basic}Z"),
                    zone => utc_text(clocks, zone, &basic).unwrap_or(basic),
                }
            }
            ("BYDAY", Value::Array(days)) => days.iter().map(weekday).collect::<Vec<_>>().join(","),
            (_, Value::Array(items)) => items.iter().map(scalar).collect::<Vec<_>>().join(","),
            ("FREQ" | "WKST" | "RSCALE" | "SKIP", Value::String(text)) => text.to_ascii_uppercase(),
            (_, value) => scalar(value),
        };

        parts.push(format!("{name}={text}"));
    }

    parts.join(";")
}

/// The RecurrenceRule member a `RECUR` part is held in.
pub(super) fn rule_member(part: &str) -> Option<&'static str> {
    let member = match part {
        "FREQ" => "frequency",
        "UNTIL" => "until",
        "COUNT" => "count",
        "INTERVAL" => "interval",
        "BYSECOND" => "bySecond",
        "BYMINUTE" => "byMinute",
        "BYHOUR" => "byHour",
        "BYDAY" => "byDay",
        "BYMONTHDAY" => "byMonthDay",
        "BYYEARDAY" => "byYearDay",
        "BYWEEKNO" => "byWeekNo",
        "BYMONTH" => "byMonth",
        "BYSETPOS" => "bySetPosition",
        "WKST" => "firstDayOfWeek",
        "RSCALE" => "rscale",
        "SKIP" => "skip",
        _ => return None,
    };

    Some(member)
}

/// One NDay object back in the `BYDAY` spelling.
pub(super) fn weekday(day: &Value) -> String {
    let name = day
        .get("day")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_uppercase();

    match day.get("nthOfPeriod").and_then(Value::as_i64) {
        Some(nth) => format!("{nth}{name}"),
        None => name,
    }
}

/// A local date-time on the clock `zone` names as the UTC date-time at the
/// same instant, read as RFC 5545 3.3.5 reads a written one; `None` for a
/// date or a clock nothing defines.
fn utc_text(clocks: &IcalClocks<'_>, zone: Option<&str>, local: &str) -> Option<String> {
    if !local.contains(['T', 't']) {
        return None;
    }

    let instant = clocks.instant(zone, IcalRecurDateTime::parse(local).ok()?)?;
    let utc = clocks.local(None, instant)?;

    Some(basic(&format!("{}Z", clock::text(utc))))
}
