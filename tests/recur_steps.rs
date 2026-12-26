//! Series and alarms read and walked within a number of steps.
//!
//! Each case is a calendar, parsed and decoded the way a client would. A
//! hostile one asks for more work than anybody waits for, so it is checked
//! against the steps running out, never against the answer.

#![cfg(feature = "parser")]

use std::iter;

use ical::{
    alarm::IcalAlarms,
    recur::{
        IcalRecurDateTime, IcalRecurRule, expand::IcalRecurExpand, instant::IcalRecurTimeline,
        set::IcalRecurSet,
    },
    tree::cst::IcalCst,
    tz::IcalTz,
};

/// What a client gives one item: every ordinary one below takes a tenth of it
/// at most.
const STEPS: u64 = 200_000;

const DAY: i64 = 86_400;

/// Europe/Paris as a calendar carries it.
const PARIS: &str = concat!(
    "BEGIN:VTIMEZONE\r\nTZID:Europe/Paris\r\n",
    "BEGIN:DAYLIGHT\r\nDTSTART:19810329T020000\r\n",
    "RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\r\n",
    "TZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nEND:DAYLIGHT\r\n",
    "BEGIN:STANDARD\r\nDTSTART:19961027T030000\r\n",
    "RRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\r\n",
    "TZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\n",
    "END:VTIMEZONE\r\n",
);

/// The alarm of an ordinary event.
const ALARM: &str = "BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n";

/// A calendar of one `VEVENT` of `UID:1`, the lines of its overrides after
/// its own.
fn calendar(events: &[String]) -> String {
    let events: Vec<String> = events
        .iter()
        .map(|lines| format!("BEGIN:VEVENT\r\nUID:1\r\n{lines}END:VEVENT\r\n"))
        .collect();

    let events = events.concat();
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{PARIS}{events}END:VCALENDAR\r\n")
}

/// Midnight UTC on a day of 2026.
fn day(month: u8, day: u8) -> i64 {
    IcalRecurDateTime::date(2026, month, day).seconds()
}

/// The steps left of `steps` once the occurrences and the firings of `UID:1`
/// are listed over `[from, until)`, `None` when they ran out, having checked
/// both against what the plain functions list.
fn left(raw: &str, from: i64, until: i64, mut steps: u64) -> Option<u64> {
    let cst = IcalCst::parse(raw).expect("parse");
    let ical = cst.decode();
    let components = &ical.components;
    let zones = IcalTz::of_components(components);

    let timeline = IcalRecurTimeline::of_uid_within(components, "1", &zones, &mut steps)?;
    let alarms = IcalAlarms::of_uid_within(components, "1", &zones, &mut steps)?;
    let first = timeline.first_within(from, until, &mut steps)?;
    let instants = timeline.expand_within(from, until, &mut steps)?;
    assert_eq!(first.as_ref(), instants.first());
    let firings = alarms.firings_within(from, until, None, &mut steps)?;
    let firings: Vec<_> = firings.into_iter().map(|(firing, _)| firing).collect();

    let timeline = IcalRecurTimeline::of_uid(components, "1", &zones);
    let alarms = IcalAlarms::of_uid(components, "1", &zones);
    assert_eq!(instants, timeline.expand(from, until).collect::<Vec<_>>());
    assert_eq!(firings, alarms.firings(from, until, None));

    Some(steps)
}

/// Whether the steps run out on one `VEVENT` over a week of July.
fn runs_out(lines: &str) -> bool {
    let raw = calendar(&[String::from(lines)]);
    left(&raw, day(7, 6), day(7, 13), STEPS).is_none()
}

/// Every minute of the first `count` minutes of 2026, as a list of dates.
fn minutes(count: i64) -> String {
    let dates: Vec<String> = (0..count)
        .map(|minute| {
            let date = IcalRecurDateTime::from_seconds(day(1, 1) + minute * 60);
            format!(
                "{:04}{:02}{:02}T{:02}{:02}00Z",
                date.year, date.month, date.day, date.hour, date.minute,
            )
        })
        .collect();

    dates.join(",")
}

#[test]
fn an_ordinary_series_takes_few_steps() {
    let weekly = format!(
        concat!(
            "DTSTART;TZID=Europe/Paris:20050103T100000\r\n",
            "DTEND;TZID=Europe/Paris:20050103T110000\r\n",
            "RRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR\r\n",
            "EXDATE;TZID=Europe/Paris:20260708T100000\r\n{alarm}{alarm}",
        ),
        alarm = ALARM,
    );
    let moved = format!(
        concat!(
            "RECURRENCE-ID;TZID=Europe/Paris:20260710T100000\r\n",
            "DTSTART;TZID=Europe/Paris:20260711T140000\r\n{alarm}",
        ),
        alarm = ALARM,
    );

    let raw = calendar(&[weekly, moved]);
    let left = left(&raw, day(7, 6), day(7, 13), STEPS).expect("steps left");
    assert!(STEPS - left < STEPS / 10, "{} steps taken", STEPS - left);
}

#[test]
fn a_rule_matching_nothing_stops_with_the_window() {
    let rules = [
        "FREQ=DAILY;BYMONTH=2;BYMONTHDAY=30",
        "FREQ=WEEKLY;BYSETPOS=3",
        "FREQ=MINUTELY;BYMONTH=2;BYMONTHDAY=30",
        "FREQ=SECONDLY;BYSETPOS=2;BYMONTH=1",
    ];

    for rule in rules {
        let raw = calendar(&[format!(
            "DTSTART:20260101T100000Z\r\nRRULE:{rule}\r\n{ALARM}"
        )]);
        let left = left(&raw, day(7, 6), day(7, 13), STEPS).expect(rule);
        assert!(STEPS - left < STEPS / 10, "{rule}: {}", STEPS - left);
    }
}

#[test]
fn a_rule_recurring_every_second_runs_out() {
    let start = "DTSTART:20260101T100000Z\r\n";
    assert!(runs_out(&format!("{start}RRULE:FREQ=SECONDLY\r\n")));
    assert!(runs_out(&format!(
        "{start}RRULE:FREQ=SECONDLY\r\nEXRULE:FREQ=SECONDLY\r\n"
    )));
    assert!(runs_out(&format!(
        "{start}RRULE:FREQ=SECONDLY;COUNT=4000000000\r\n"
    )));
}

#[test]
fn the_first_occurrence_of_an_endless_rule_takes_few_steps() {
    let endless = "DTSTART:20260101T100000Z\r\nRRULE:FREQ=MINUTELY\r\n";
    let removed = format!("{endless}EXRULE:FREQ=MINUTELY\r\n");
    let first = |lines: &str| {
        let raw = calendar(&[String::from(lines)]);
        let cst = IcalCst::parse(&raw).expect("parse");
        let timeline = IcalRecurTimeline::of_uid(&cst.decode().components, "1", &[]);
        timeline.first_within(day(7, 6), day(7, 13), &mut (STEPS / 10))
    };

    let found = first(endless).expect("steps left").expect("an occurrence");
    assert_eq!(found.start, day(7, 6));
    assert_eq!(first(&removed), None);
}

#[test]
fn a_lazy_walk_ends_with_its_steps() {
    let set = |lines: &str| {
        let raw = calendar(&[String::from(lines)]);
        let cst = IcalCst::parse(&raw).expect("parse");
        IcalRecurSet::of_uid(&cst.decode().components, "1")
    };

    let removed =
        set("DTSTART:20260101T100000Z\r\nRRULE:FREQ=MINUTELY\r\nEXRULE:FREQ=MINUTELY\r\n");
    let mut steps = STEPS;
    assert_eq!(removed.expand().next_within(&mut steps), None);
    assert_eq!(steps, 0);

    let mut walk = removed.expand();
    walk.skip_to(IcalRecurDateTime::date(2026, 7, 6));
    walk.stop_after(IcalRecurDateTime::date(2026, 7, 7));
    let mut steps = STEPS / 10;
    assert_eq!(walk.next_within(&mut steps), None);
    assert!(steps > 0);

    let daily = set("DTSTART:20260101T100000Z\r\nRRULE:FREQ=DAILY;COUNT=30\r\n\
         EXDATE:20260105T100000Z\r\n");
    let mut walk = daily.expand();
    let mut steps = STEPS;
    let mut found = Vec::new();
    while let Some(occurrence) = walk.next_within(&mut steps) {
        found.push(occurrence);
    }
    assert_eq!(found, daily.expand().collect::<Vec<_>>());
    assert_eq!(found.len(), 29);
    assert!(steps > STEPS / 2);

    let raw = calendar(&[String::from(
        "DTSTART:20260101T100000Z\r\nRRULE:FREQ=MINUTELY\r\n",
    )]);
    let cst = IcalCst::parse(&raw).expect("parse");
    let timeline = IcalRecurTimeline::of_uid(&cst.decode().components, "1", &[]);
    let mut walk = timeline.expand(day(7, 6), day(7, 13));
    let mut steps = STEPS / 10;
    let found = iter::from_fn(|| walk.next_within(&mut steps)).count();
    let whole = timeline.expand(day(7, 6), day(7, 13)).count();
    assert!((1..whole).contains(&found), "{found} of {whole}");
    assert_eq!(steps, 0);

    let rule = IcalRecurRule::parse("FREQ=SECONDLY").expect("rule");
    let mut walk = IcalRecurExpand::new(rule, IcalRecurDateTime::date(2026, 1, 1));
    let mut steps = STEPS;
    while walk.next_within(&mut steps).is_some() {}
    assert_eq!(steps, 0);
}

#[test]
fn an_event_lasting_forever_runs_out() {
    let lines = "DTSTART:00010101T000000Z\r\nDURATION:P3650000D\r\nRRULE:FREQ=MINUTELY\r\n";
    assert!(runs_out(lines));
}

#[test]
fn every_date_listed_is_paid_for() {
    let start = "DTSTART:20260101T000000Z\r\n";
    let dates = minutes(100_000);
    assert!(runs_out(&format!("{start}RDATE:{dates}\r\n")));
    assert!(runs_out(&format!("{start}EXDATE:{dates}\r\n")));

    let periods = dates.replace(',', "/PT1H,");
    assert!(runs_out(&format!(
        "{start}RDATE;VALUE=PERIOD:{periods}/PT1H\r\n"
    )));
}

#[test]
fn every_override_is_paid_for() {
    let mut events = vec![String::from(
        "DTSTART:20260101T000000Z\r\nRRULE:FREQ=MINUTELY\r\n",
    )];
    let dates = minutes(30_000);
    let overs = dates.split(',');
    events.extend(overs.map(|id| format!("RECURRENCE-ID:{id}\r\nDTSTART:{id}\r\n")));

    let raw = calendar(&events);
    assert_eq!(left(&raw, day(7, 6), day(7, 7), STEPS), None);
}

#[test]
fn every_repetition_is_paid_for() {
    let start = "DTSTART:20260706T100000Z\r\n";
    let repeats = |alarm: &str| {
        runs_out(&format!(
            "{start}BEGIN:VALARM\r\n{alarm}REPEAT:4294967295\r\nEND:VALARM\r\n"
        ))
    };

    assert!(repeats("TRIGGER:-PT15M\r\nDURATION:PT0S\r\n"));
    assert!(repeats("TRIGGER:-PT15M\r\nDURATION:PT1S\r\n"));
    assert!(repeats("TRIGGER:-PT15M\r\nDURATION:-PT1H\r\n"));
    assert!(repeats(
        "TRIGGER;VALUE=DATE-TIME:20250101T000000Z\r\nDURATION:PT1S\r\n"
    ));
}

#[test]
fn a_repetition_ends_with_the_window() {
    let raw = calendar(&[String::from(concat!(
        "DTSTART:20260706T100000Z\r\nBEGIN:VALARM\r\nTRIGGER:-PT15M\r\n",
        "REPEAT:4294967295\r\nDURATION:P1D\r\nEND:VALARM\r\n",
    ))]);

    assert!(left(&raw, day(7, 6), day(7, 13), STEPS).is_some());
}

#[test]
fn a_zone_changing_every_second_runs_out() {
    let hourly = String::from("DTSTART;TZID=Fast:20260706T100000\r\nRRULE:FREQ=HOURLY\r\n");
    let raw = calendar(&[hourly])
        .replace("TZID:Europe/Paris", "TZID:Fast")
        .replace("FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU", "FREQ=SECONDLY");

    assert_eq!(left(&raw, day(7, 6), day(7, 13), 50_000), None);
}

#[test]
fn the_same_steps_bound_several_calls() {
    let raw = calendar(&[format!(
        "DTSTART:20260101T100000Z\r\nRRULE:FREQ=DAILY\r\n{ALARM}"
    )]);
    let taken = STEPS - left(&raw, day(7, 6), day(7, 13), STEPS).expect("steps left");

    assert_eq!(left(&raw, day(7, 6), day(7, 13), taken), None);
    assert_eq!(left(&raw, day(7, 6), day(7, 13), taken + 1), Some(1));
}

#[test]
fn a_firing_comes_with_the_occurrence_it_counts_from() {
    let raw = calendar(&[format!(
        concat!(
            "DTSTART;TZID=Europe/Paris:20260101T100000\r\n",
            "DTEND;TZID=Europe/Paris:20260101T113000\r\nRRULE:FREQ=DAILY\r\n{alarm}",
            "BEGIN:VALARM\r\nTRIGGER;VALUE=DATE-TIME:20260706T120000Z\r\nEND:VALARM\r\n",
        ),
        alarm = ALARM,
    )]);
    let cst = IcalCst::parse(&raw).expect("parse");
    let ical = cst.decode();
    let zones = IcalTz::of_components(&ical.components);
    let alarms = IcalAlarms::of_uid(&ical.components, "1", &zones);

    let mut steps = STEPS;
    let firings = alarms
        .firings_within(day(7, 6), day(7, 6) + DAY, None, &mut steps)
        .expect("steps left");

    let [(relative, Some(occurrence)), (absolute, None)] = firings.as_slice() else {
        panic!("one firing of each expected, got {firings:?}");
    };

    let start = day(7, 6) + 8 * 3600;
    assert_eq!((occurrence.start, occurrence.end), (start, start + 5400));
    assert_eq!(relative.instant, start - 900);
    assert_eq!(relative.occurrence, Some(occurrence.id));
    assert_eq!(absolute.instant, day(7, 6) + 12 * 3600);
}

#[cfg(feature = "tzdb")]
mod database {
    use ical::tzdb;

    use super::*;

    /// The database reads a name in any case, so each spelling is another
    /// zone to a calendar, and the same work again.
    #[test]
    fn every_zone_read_from_the_database_is_paid_for() {
        let names: Vec<String> = (0..512)
            .map(|bits: u32| {
                let letters = "america/new_york".chars().enumerate();
                let name: String = letters
                    .map(|(at, letter)| match at < 9 && bits >> at & 1 == 1 {
                        true => letter.to_ascii_uppercase(),
                        false => letter,
                    })
                    .collect();
                format!("X-A;TZID={name}:1\r\n")
            })
            .collect();

        let raw = calendar(&names);
        let cst = IcalCst::parse(&raw).expect("parse");
        let components = cst.decode().components;

        let mut steps = STEPS;
        assert_eq!(tzdb::zones_within(&components, 2030, &mut steps), None);
        assert_eq!(steps, 0);
    }

    #[test]
    fn the_zones_of_an_ordinary_calendar_take_few_steps() {
        let raw = calendar(&[String::from(concat!(
            "DTSTART;TZID=Europe/Paris:20260706T100000\r\n",
            "DTEND;TZID=Asia/Tokyo:20260706T190000\r\n",
        ))]);
        let cst = IcalCst::parse(&raw).expect("parse");
        let components = cst.decode().components;

        let mut steps = STEPS;
        let zones = tzdb::zones_within(&components, 2030, &mut steps).expect("steps left");
        assert_eq!(zones, tzdb::zones(&components, 2030));
        assert_eq!(zones.len(), 2);
        assert!(STEPS - steps < STEPS / 10, "{} steps taken", STEPS - steps);
    }
}
