//! The RFC 8984 JSCalendar conversion, both ways.
//!
//! Two questions are asked of every case. Does the conversion say what the RFC
//! says it should, and does a second pass through it change anything? The
//! second is the stronger of the two: a Group converted to a calendar and back
//! must equal the Group it started as, whatever the mapping did in between,
//! because that is what "the escape hatch caught everything" means.

#![cfg(all(feature = "jscalendar", feature = "parser"))]

mod common;

use ical::{ical::Ical, tree::cst::IcalCst};
use serde_json::{Value, json};

/// A calendar's decoded model, from its wire bytes.
fn decode(ics: &str) -> Ical<'static> {
    IcalCst::parse(ics)
        .expect("a readable calendar")
        .decode()
        .into_owned()
}

/// The Group a calendar converts to.
fn group(ics: &str) -> Value {
    decode(ics).to_jscalendar()
}

/// The Group a Group converts to, once round-tripped through iCalendar.
fn again(group: &Value) -> Value {
    Ical::from_jscalendar(group)
        .expect("a readable JSCalendar object")
        .to_jscalendar()
}

/// The member at a top-level entry of a Group.
fn entry(group: &Value, member: &str) -> Value {
    group["entries"][0][member].clone()
}

#[test]
fn converts_the_calendar_envelope_to_a_group() {
    let group = group(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         PRODID:-//Example//EN\r\n\
         UID:41aa02b6\r\n\
         NAME:Team calendar\r\n\
         END:VCALENDAR\r\n",
    );

    assert_eq!(group["@type"], json!("Group"));
    assert_eq!(group["uid"], json!("41aa02b6"));
    assert_eq!(group["prodId"], json!("-//Example//EN"));
    assert_eq!(group["title"], json!("Team calendar"));
}

#[test]
fn converts_an_event_to_an_event_object() {
    let group = group(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         BEGIN:VEVENT\r\n\
         UID:DE935D01\r\n\
         DTSTART;TZID=Europe/Berlin:20240101T140000\r\n\
         DTEND;TZID=Europe/Berlin:20240101T153000\r\n\
         SUMMARY:Sprint review\r\n\
         DESCRIPTION:Bring the demo\r\n\
         SEQUENCE:3\r\n\
         PRIORITY:5\r\n\
         CLASS:CONFIDENTIAL\r\n\
         STATUS:CONFIRMED\r\n\
         TRANSP:TRANSPARENT\r\n\
         END:VEVENT\r\n\
         END:VCALENDAR\r\n",
    );

    assert_eq!(entry(&group, "@type"), json!("Event"));
    assert_eq!(entry(&group, "uid"), json!("DE935D01"));
    assert_eq!(entry(&group, "start"), json!("2024-01-01T14:00:00"));
    assert_eq!(entry(&group, "timeZone"), json!("Europe/Berlin"));
    assert_eq!(entry(&group, "duration"), json!("PT1H30M"));
    assert_eq!(entry(&group, "title"), json!("Sprint review"));
    assert_eq!(entry(&group, "description"), json!("Bring the demo"));
    assert_eq!(entry(&group, "sequence"), json!(3));
    assert_eq!(entry(&group, "priority"), json!(5));
    // NOTE: The one privacy word JSCalendar does not share with iCalendar.
    assert_eq!(entry(&group, "privacy"), json!("secret"));
    assert_eq!(entry(&group, "status"), json!("confirmed"));
    assert_eq!(entry(&group, "freeBusyStatus"), json!("free"));
}

#[test]
fn shows_a_date_only_event_without_a_time() {
    let group = group(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         BEGIN:VEVENT\r\n\
         UID:1\r\n\
         DTSTART;VALUE=DATE:20240101\r\n\
         DTEND;VALUE=DATE:20240102\r\n\
         END:VEVENT\r\n\
         END:VCALENDAR\r\n",
    );

    assert_eq!(entry(&group, "start"), json!("2024-01-01T00:00:00"));
    assert_eq!(entry(&group, "showWithoutTime"), json!(true));
    assert_eq!(entry(&group, "duration"), json!("P1D"));
    assert_eq!(again(&group), group);
}

#[test]
fn converts_a_todo_to_a_task_object() {
    let group = group(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         BEGIN:VTODO\r\n\
         UID:2\r\n\
         DUE;TZID=America/New_York:20240301T170000\r\n\
         PERCENT-COMPLETE:40\r\n\
         STATUS:IN-PROCESS\r\n\
         END:VTODO\r\n\
         END:VCALENDAR\r\n",
    );

    assert_eq!(entry(&group, "@type"), json!("Task"));
    assert_eq!(entry(&group, "due"), json!("2024-03-01T17:00:00"));
    assert_eq!(entry(&group, "timeZone"), json!("America/New_York"));
    assert_eq!(entry(&group, "percentComplete"), json!(40));
    // NOTE: A to-do's STATUS is its progress, not its status (draft 2.3.39).
    assert_eq!(entry(&group, "progress"), json!("in-process"));
}

#[test]
fn converts_a_recurrence_rule_to_a_rule_object() {
    let group = group(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         BEGIN:VEVENT\r\n\
         UID:3\r\n\
         DTSTART:20240101T010000Z\r\n\
         RRULE:FREQ=YEARLY;INTERVAL=2;BYMONTH=1;BYDAY=-1SU;BYHOUR=8,9\r\n\
         END:VEVENT\r\n\
         END:VCALENDAR\r\n",
    );

    assert_eq!(
        entry(&group, "recurrenceRules"),
        json!([{
            "@type": "RecurrenceRule",
            "frequency": "yearly",
            "interval": 2,
            "byDay": [{"@type": "NDay", "day": "su", "nthOfPeriod": -1}],
            "byHour": [8, 9],
            "byMonth": ["1"],
        }])
    );

    assert_eq!(again(&group), group);
}

#[test]
fn folds_a_recurrence_override_into_the_series_it_overrides() {
    let group = group(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         BEGIN:VEVENT\r\n\
         UID:4\r\n\
         DTSTART;TZID=Europe/Berlin:20240101T140000\r\n\
         SUMMARY:Standup\r\n\
         RRULE:FREQ=DAILY\r\n\
         END:VEVENT\r\n\
         BEGIN:VEVENT\r\n\
         UID:4\r\n\
         RECURRENCE-ID;TZID=Europe/Berlin:20240202T140000\r\n\
         DTSTART;TZID=Europe/Berlin:20240202T160000\r\n\
         SUMMARY:Standup\r\n\
         END:VEVENT\r\n\
         END:VCALENDAR\r\n",
    );

    // NOTE: One entry, not two: the override is a patch inside its series.
    assert_eq!(group["entries"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        entry(&group, "recurrenceOverrides"),
        json!({"2024-02-02T14:00:00": {"start": "2024-02-02T16:00:00"}})
    );

    assert_eq!(again(&group), group);
}

#[test]
fn keeps_a_standalone_instance_as_an_entry_of_its_own() {
    let group = group(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         BEGIN:VEVENT\r\n\
         UID:5\r\n\
         RECURRENCE-ID:20240202T140000Z\r\n\
         DTSTART:20240202T160000Z\r\n\
         END:VEVENT\r\n\
         END:VCALENDAR\r\n",
    );

    assert_eq!(group["entries"].as_array().map(Vec::len), Some(1));
    assert_eq!(entry(&group, "recurrenceId"), json!("2024-02-02T14:00:00"));
    assert_eq!(entry(&group, "recurrenceIdTimeZone"), json!("Etc/UTC"));
}

#[test]
fn converts_added_and_excluded_dates_to_overrides() {
    let group = group(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         BEGIN:VEVENT\r\n\
         UID:6\r\n\
         DTSTART:20240101T090000Z\r\n\
         RRULE:FREQ=WEEKLY\r\n\
         RDATE:20240110T090000Z\r\n\
         EXDATE:20240108T090000Z\r\n\
         END:VEVENT\r\n\
         END:VCALENDAR\r\n",
    );

    assert_eq!(
        entry(&group, "recurrenceOverrides"),
        json!({
            "2024-01-08T09:00:00": {"excluded": true},
            "2024-01-10T09:00:00": {},
        })
    );
}

#[test]
fn converts_an_attendee_to_a_participant() {
    let group = group(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         BEGIN:VEVENT\r\n\
         UID:7\r\n\
         ORGANIZER:mailto:chair@example.com\r\n\
         ATTENDEE;RSVP=TRUE;PARTSTAT=TENTATIVE;ROLE=OPT-PARTICIPANT;CN=Henry Cabot:mailto:hcabot@example.com\r\n\
         END:VEVENT\r\n\
         END:VCALENDAR\r\n",
    );

    assert_eq!(
        entry(&group, "replyTo"),
        json!({"imip": "mailto:chair@example.com"})
    );

    let participants = entry(&group, "participants");
    let attendee = &participants["2"];

    assert_eq!(attendee["name"], json!("Henry Cabot"));
    assert_eq!(attendee["participationStatus"], json!("tentative"));
    assert_eq!(attendee["expectReply"], json!(true));
    assert_eq!(
        attendee["roles"],
        json!({"attendee": true, "optional": true})
    );
    assert_eq!(
        attendee["sendTo"],
        json!({"imip": "mailto:hcabot@example.com"})
    );

    // NOTE: The organizer is a participant too, and owns the object.
    assert_eq!(participants["1"]["roles"], json!({"owner": true}));
}

#[test]
fn converts_an_alarm_to_an_alert() {
    let group = group(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         BEGIN:VEVENT\r\n\
         UID:8\r\n\
         DTSTART:20240101T090000Z\r\n\
         BEGIN:VALARM\r\n\
         UID:04DC2968\r\n\
         TRIGGER;RELATED=END:-PT30M\r\n\
         ACTION:DISPLAY\r\n\
         DESCRIPTION:Breakfast meeting\r\n\
         END:VALARM\r\n\
         END:VEVENT\r\n\
         END:VCALENDAR\r\n",
    );

    let alert = &entry(&group, "alerts")["04DC2968"];

    assert_eq!(alert["action"], json!("display"));
    assert_eq!(
        alert["trigger"],
        json!({"@type": "OffsetTrigger", "offset": "-PT30M", "relativeTo": "end"})
    );

    // NOTE: An alarm's UID and DESCRIPTION are both unmappable, and the second
    // is mandatory in iCalendar, so the hatch is where they have to be (draft
    // 2.2.2, Figure 10).
    assert_eq!(
        alert["iCalendar"]["properties"],
        json!([
            ["uid", {}, "text", "04DC2968"],
            ["description", {}, "text", "Breakfast meeting"],
        ])
    );

    assert_eq!(again(&group), group);
}

#[test]
fn keeps_an_unmapped_property_in_the_escape_hatch() {
    let group = group(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         BEGIN:VEVENT\r\n\
         UID:9\r\n\
         SUMMARY;X-FOO=bar:test\r\n\
         X-BAR:bam\r\n\
         END:VEVENT\r\n\
         END:VCALENDAR\r\n",
    );

    let hatch = entry(&group, "iCalendar");

    assert_eq!(hatch["name"], json!("vevent"));
    assert_eq!(
        hatch["properties"],
        json!([["x-bar", {}, "unknown", "bam"]])
    );

    // NOTE: A parameter the mapping cannot place is recorded against the member
    // its property became, which is what makes the round trip exact.
    assert_eq!(
        hatch["convertedProperties"]["title"],
        json!({"@type": "ICalProperty", "name": "summary", "parameters": {"x-foo": "bar"}})
    );

    assert_eq!(again(&group), group);
}

#[test]
fn keeps_an_unmapped_component_in_the_escape_hatch() {
    let group = group(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         BEGIN:VTIMEZONE\r\n\
         TZID:Europe/Berlin\r\n\
         END:VTIMEZONE\r\n\
         BEGIN:VEVENT\r\n\
         UID:10\r\n\
         END:VEVENT\r\n\
         END:VCALENDAR\r\n",
    );

    assert_eq!(
        group["iCalendar"]["components"],
        json!([["vtimezone", [["tzid", {}, "text", "Europe/Berlin"]], []]])
    );

    assert_eq!(again(&group), group);
}

#[test]
fn tells_apart_the_two_properties_that_share_the_updated_member() {
    let dtstamp = group(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:11\r\n\
         DTSTAMP:20240101T090000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    );
    let modified = group(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:11\r\n\
         LAST-MODIFIED:20240101T090000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    );

    assert_eq!(entry(&dtstamp, "updated"), entry(&modified, "updated"));

    // NOTE: DTSTAMP is what a reader assumes, so only LAST-MODIFIED is
    // recorded.
    assert_eq!(
        entry(&dtstamp, "iCalendar")["convertedProperties"],
        Value::Null
    );
    assert_eq!(
        entry(&modified, "iCalendar")["convertedProperties"]["updated"]["name"],
        json!("last-modified")
    );

    assert_eq!(again(&dtstamp), dtstamp);
    assert_eq!(again(&modified), modified);
}

#[test]
fn carries_a_member_no_property_holds_through_jsprop() {
    let group = json!({
        "@type": "Group",
        "entries": [{
            "@type": "Event",
            "uid": "12",
            "title": "Lunch",
            "useDefaultAlerts": true,
            "example.com:foo": {"bar": 1234},
        }],
    });

    let ical = Ical::from_jscalendar(&group).expect("a readable Group");
    let event = &ical.components[0];

    let pointers: Vec<&str> = event
        .props
        .iter()
        .filter(|prop| prop.name.eq_ignore_ascii_case("JSPROP"))
        .filter_map(|prop| match prop.params.first() {
            Some(ical::param::IcalParam::Unknown { values, .. }) => {
                values.first().map(|value| value.as_ref())
            }
            _ => None,
        })
        .collect();

    // NOTE: A JSON object is a set of members, and serde_json keeps it sorted,
    // so the pointers come out in that order rather than the source order.
    assert_eq!(pointers, ["example.com:foo", "useDefaultAlerts"]);
    assert_eq!(ical.to_jscalendar(), group);
}

#[test]
fn reads_a_lone_event_as_the_calendar_holding_it() {
    let event = json!({
        "@type": "Event",
        "uid": "13",
        "title": "Lunch",
        "start": "2024-01-01T12:00:00",
        "duration": "PT1H",
    });

    let ical = Ical::from_jscalendar(&event).expect("a readable Event");

    assert_eq!(ical.components.len(), 1);
    assert_eq!(&*ical.components[0].name, "VEVENT");
    assert_eq!(ical.to_jscalendar()["entries"][0], event);
}

#[test]
fn refuses_a_root_that_is_no_calendar_object() {
    use ical::jscalendar::IcalJscalendarError;

    assert_eq!(
        Ical::from_jscalendar(&json!("nope")),
        Err(IcalJscalendarError::NotAnObject)
    );
    assert_eq!(
        Ical::from_jscalendar(&json!({"@type": "Alert"})),
        Err(IcalJscalendarError::NotAGroup(String::from("Alert")))
    );
}

#[test]
fn round_trips_the_worked_examples_of_rfc_8984() {
    // NOTE: RFC 8984 6.1, 6.2, 6.4, 6.5 and 6.9, trimmed of the members this
    // conversion has no iCalendar word for, which ride the JSPROP hatch and
    // are covered on their own above.
    let examples = [
        json!({
            "@type": "Event",
            "uid": "a8df6573-0474-496d-8496-033ad45d7fea",
            "updated": "2020-01-02T18:23:04Z",
            "title": "Some event",
            "start": "2020-01-15T13:00:00",
            "timeZone": "America/New_York",
            "duration": "PT1H",
        }),
        json!({
            "@type": "Task",
            "uid": "2a358cee-6489-4f14-a57f-c104db4dc2f2",
            "updated": "2020-01-09T14:32:01Z",
            "title": "Do something",
        }),
        json!({
            "@type": "Event",
            "uid": "2a358cee-6489-4f14-a57f-c104db4dc343",
            "updated": "2020-01-09T14:32:01Z",
            "title": "April Fool's Day",
            "showWithoutTime": true,
            "start": "2020-04-01T00:00:00",
            "duration": "P1D",
            "recurrenceRules": [{"@type": "RecurrenceRule", "frequency": "yearly"}],
        }),
        json!({
            "@type": "Task",
            "uid": "2a358cee-6489-4f14-a57f-c104db4dc357",
            "updated": "2020-01-09T14:32:01Z",
            "title": "Buy groceries",
            "due": "2020-01-19T18:00:00",
            "timeZone": "Europe/Vienna",
            "estimatedDuration": "PT1H",
        }),
        json!({
            "@type": "Event",
            "uid": "2a358cee-6489-4f14-a57f-c104db4dc2f2",
            "updated": "2020-01-02T18:23:04Z",
            "title": "Delivery",
            "start": "2020-01-07T09:00:00",
            "timeZone": "Australia/Melbourne",
            "duration": "PT1H",
            "recurrenceRules": [{"@type": "RecurrenceRule", "frequency": "weekly"}],
            "recurrenceOverrides": {
                "2020-01-08T09:00:00": {"start": "2020-01-08T12:00:00"},
                "2020-01-15T09:00:00": {"excluded": true},
            },
        }),
    ];

    for example in examples {
        let ical = Ical::from_jscalendar(&example).expect("a readable JSCalendar object");
        assert_eq!(
            ical.to_jscalendar()["entries"][0],
            example,
            "\n  the example did not survive the round trip"
        );
    }
}

#[test]
fn converts_the_whole_corpus_to_a_stable_group() {
    // NOTE: The fixture counts the corpus sweep asserts; the ones a strict
    // parse refuses are skipped here, since a calendar that never decodes never
    // converts.
    let corpora = [
        ("rfc", 7),
        ("vcalendar", 1),
        ("libical", 40),
        ("ical4j", 104),
        ("icaljs", 46),
    ];
    let mut converted = 0;

    for (corpus, total) in corpora {
        common::each_fixture(corpus, total, |name, bytes| {
            let Ok(cst) = IcalCst::parse(bytes) else {
                return;
            };

            let ical = cst.decode().into_owned();
            let group = ical.to_jscalendar();

            // NOTE: The first conversion may normalise (a DTEND becomes a span,
            // an override folds into its series); a second one may not, or the
            // escape hatch did not catch what the first pass could not express.
            assert_eq!(
                again(&group),
                group,
                "not stable through JSCalendar: {name}"
            );
            converted += 1;
        });
    }

    // NOTE: The count is asserted so a fixture that stops parsing, and so stops
    // being converted, cannot pass unnoticed.
    assert_eq!(converted, 186);
}

#[test]
fn keeps_last_modified_beside_the_dtstamp_holding_updated() {
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:12\r\n\
               LAST-MODIFIED:20240101T080000Z\r\nDTSTAMP:20240102T090000Z\r\n\
               END:VEVENT\r\nEND:VCALENDAR\r\n";
    let group = group(ics);

    assert_eq!(entry(&group, "updated"), json!("2024-01-02T09:00:00Z"));
    assert_eq!(
        entry(&group, "iCalendar")["properties"],
        json!([["last-modified", {}, "date-time", "2024-01-01T08:00:00Z"]])
    );

    let back = IcalCst::from(Ical::from_jscalendar(&group).expect("a calendar")).to_string();
    assert!(back.contains("DTSTAMP:20240102T090000Z\r\n"), "{back}");
    assert!(
        back.contains("LAST-MODIFIED:20240101T080000Z\r\n"),
        "{back}"
    );
    assert_eq!(again(&group), group);
}

#[test]
fn tells_a_utc_until_on_the_zone_the_calendar_defines() {
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
               BEGIN:VTIMEZONE\r\nTZID:Paris\r\n\
               BEGIN:STANDARD\r\nDTSTART:19701025T030000\r\n\
               RRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\r\n\
               TZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\n\
               BEGIN:DAYLIGHT\r\nDTSTART:19700329T020000\r\n\
               RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\r\n\
               TZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nEND:DAYLIGHT\r\n\
               END:VTIMEZONE\r\n\
               BEGIN:VEVENT\r\nUID:13\r\n\
               RRULE:FREQ=MONTHLY;UNTIL=20270603T080000Z\r\n\
               DTSTART;TZID=Paris:20261203T100000\r\n\
               END:VEVENT\r\nEND:VCALENDAR\r\n";
    let group = group(ics);

    assert_eq!(
        entry(&group, "recurrenceRules")[0]["until"],
        json!("2027-06-03T10:00:00")
    );

    let back = IcalCst::from(Ical::from_jscalendar(&group).expect("a calendar")).to_string();
    assert!(
        back.contains("RRULE:FREQ=MONTHLY;UNTIL=20270603T080000Z\r\n"),
        "{back}"
    );
    assert_eq!(again(&group), group);
}

/// The calendar a Group reads back as, on the wire.
fn back(group: &Value) -> String {
    IcalCst::from(Ical::from_jscalendar(group).expect("a calendar")).to_string()
}

/// A monthly series starting at `start` and ending at `until`, both on
/// `zone`'s clock, as a JMAP server hands a lone Event over.
#[cfg(feature = "tzdb")]
fn monthly(zone: &str, start: &str, until: &str) -> Value {
    json!({
        "@type": "Event",
        "uid": "14",
        "start": start,
        "timeZone": zone,
        "recurrenceRules": [{
            "@type": "RecurrenceRule",
            "frequency": "monthly",
            "until": until,
        }],
    })
}

#[cfg(feature = "tzdb")]
#[test]
fn tells_a_utc_until_on_a_zone_only_the_database_knows() {
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:14\r\n\
               DTSTART;TZID=Europe/Paris:20261203T100000\r\n\
               RRULE:FREQ=MONTHLY;UNTIL=20270603T080000Z\r\n\
               END:VEVENT\r\nEND:VCALENDAR\r\n";
    let group = group(ics);

    assert_eq!(
        entry(&group, "recurrenceRules")[0]["until"],
        json!("2027-06-03T10:00:00")
    );

    let back = back(&group);
    assert!(
        back.contains("RRULE:FREQ=MONTHLY;UNTIL=20270603T080000Z\r\n"),
        "{back}"
    );
    assert_eq!(again(&group), group);
}

#[cfg(feature = "tzdb")]
#[test]
fn tells_a_local_until_back_to_utc_on_a_zone_only_the_database_knows() {
    let event = monthly("Europe/Paris", "2026-12-03T10:00:00", "2027-06-03T10:00:00");

    let lone = back(&event);
    assert!(
        lone.contains("RRULE:FREQ=MONTHLY;UNTIL=20270603T080000Z\r\n"),
        "{lone}"
    );

    let group = json!({"@type": "Group", "entries": [event]});
    let grouped = back(&group);
    assert!(
        grouped.contains("RRULE:FREQ=MONTHLY;UNTIL=20270603T080000Z\r\n"),
        "{grouped}"
    );
}

#[cfg(feature = "tzdb")]
#[test]
fn reads_a_local_until_in_a_gap_or_a_fold_as_a_written_time() {
    let gap = back(&monthly(
        "Europe/Paris",
        "2026-12-28T02:30:00",
        "2027-03-28T02:30:00",
    ));
    assert!(
        gap.contains("RRULE:FREQ=MONTHLY;UNTIL=20270328T013000Z\r\n"),
        "{gap}"
    );

    let fold = back(&monthly(
        "Europe/Paris",
        "2026-12-31T02:30:00",
        "2027-10-31T02:30:00",
    ));
    assert!(
        fold.contains("RRULE:FREQ=MONTHLY;UNTIL=20271031T003000Z\r\n"),
        "{fold}"
    );
}

#[cfg(feature = "tzdb")]
#[test]
fn tells_a_utc_until_in_a_fold_on_its_first_pass() {
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:14\r\n\
               DTSTART;TZID=Europe/Paris:20261231T023000\r\n\
               RRULE:FREQ=MONTHLY;UNTIL=20271031T013000Z\r\n\
               END:VEVENT\r\nEND:VCALENDAR\r\n";
    let group = group(ics);

    assert_eq!(
        entry(&group, "recurrenceRules")[0]["until"],
        json!("2027-10-31T02:30:00")
    );

    let back = back(&group);
    assert!(
        back.contains("RRULE:FREQ=MONTHLY;UNTIL=20271031T003000Z\r\n"),
        "{back}"
    );
}

#[cfg(not(feature = "tzdb"))]
#[test]
fn carries_the_until_of_an_undefined_zone_unshifted_without_the_database() {
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:14\r\n\
               DTSTART;TZID=Europe/Paris:20261203T100000\r\n\
               RRULE:FREQ=MONTHLY;UNTIL=20270603T080000Z\r\n\
               END:VEVENT\r\nEND:VCALENDAR\r\n";
    let group = group(ics);

    assert_eq!(
        entry(&group, "recurrenceRules")[0]["until"],
        json!("2027-06-03T08:00:00")
    );

    let back = back(&group);
    assert!(
        back.contains("RRULE:FREQ=MONTHLY;UNTIL=20270603T080000\r\n"),
        "{back}"
    );
}

#[test]
fn carries_the_until_of_a_zone_nothing_defines_unshifted() {
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:14\r\n\
               DTSTART;TZID=Custom/Nowhere:20261203T100000\r\n\
               RRULE:FREQ=MONTHLY;UNTIL=20270603T080000Z\r\n\
               END:VEVENT\r\nEND:VCALENDAR\r\n";
    let group = group(ics);

    assert_eq!(
        entry(&group, "recurrenceRules")[0]["until"],
        json!("2027-06-03T08:00:00")
    );

    let back = back(&group);
    assert!(
        back.contains("RRULE:FREQ=MONTHLY;UNTIL=20270603T080000\r\n"),
        "{back}"
    );
}

#[test]
fn keeps_the_until_of_a_utc_series_in_utc() {
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:14\r\n\
               DTSTART:20261203T090000Z\r\n\
               RRULE:FREQ=MONTHLY;UNTIL=20270603T090000Z\r\n\
               END:VEVENT\r\nEND:VCALENDAR\r\n";
    let group = group(ics);

    assert_eq!(entry(&group, "timeZone"), json!("Etc/UTC"));
    assert_eq!(
        entry(&group, "recurrenceRules")[0]["until"],
        json!("2027-06-03T09:00:00")
    );

    let back = back(&group);
    assert!(
        back.contains("RRULE:FREQ=MONTHLY;UNTIL=20270603T090000Z\r\n"),
        "{back}"
    );
    assert_eq!(again(&group), group);
}

#[test]
fn keeps_the_until_of_a_floating_series_floating() {
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:14\r\n\
               DTSTART:20261203T100000\r\n\
               RRULE:FREQ=MONTHLY;UNTIL=20270603T100000\r\n\
               END:VEVENT\r\nEND:VCALENDAR\r\n";
    let group = group(ics);

    assert_eq!(
        entry(&group, "recurrenceRules")[0]["until"],
        json!("2027-06-03T10:00:00")
    );

    let back = back(&group);
    assert!(
        back.contains("RRULE:FREQ=MONTHLY;UNTIL=20270603T100000\r\n"),
        "{back}"
    );
    assert_eq!(again(&group), group);
}

#[test]
fn keeps_the_until_of_an_all_day_series_a_date() {
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:14\r\n\
               DTSTART;VALUE=DATE:20261203\r\n\
               RRULE:FREQ=MONTHLY;UNTIL=20270603\r\n\
               END:VEVENT\r\nEND:VCALENDAR\r\n";
    let group = group(ics);

    assert_eq!(
        entry(&group, "recurrenceRules")[0]["until"],
        json!("2027-06-03T00:00:00")
    );

    let back = back(&group);
    assert!(
        back.contains("RRULE:FREQ=MONTHLY;UNTIL=20270603\r\n"),
        "{back}"
    );
    assert_eq!(again(&group), group);
}

/// A weekly Event in Paris with these overrides and participants.
fn weekly(overrides: Value, participants: Value) -> Value {
    json!({
        "@type": "Event",
        "uid": "15",
        "title": "Planning",
        "start": "2026-02-02T09:30:00",
        "timeZone": "Europe/Paris",
        "duration": "PT45M",
        "recurrenceRules": [{"@type": "RecurrenceRule", "frequency": "weekly"}],
        "recurrenceOverrides": overrides,
        "participants": participants,
    })
}

/// The lines of the component of `ics` holding `line`.
fn component<'a>(ics: &'a str, line: &str) -> Vec<&'a str> {
    ics.split("BEGIN:VEVENT\r\n")
        .map(|component| component.split("\r\n").collect::<Vec<_>>())
        .find(|lines| lines.contains(&line))
        .unwrap_or_else(|| panic!("no component holds `{line}` in:\n{ics}"))
}

#[test]
fn starts_an_override_naming_no_start_at_its_recurrence_id() {
    let event = weekly(
        json!({"2026-02-09T09:30:00": {"title": "Retro"}}),
        json!({}),
    );

    let ics = back(&event);
    let retro = component(&ics, "SUMMARY:Retro");

    assert!(
        retro.contains(&"RECURRENCE-ID;TZID=Europe/Paris:20260209T093000"),
        "{ics}"
    );
    assert!(
        retro.contains(&"DTSTART;TZID=Europe/Paris:20260209T093000"),
        "{ics}"
    );
}

#[test]
fn ends_an_override_naming_no_start_after_its_recurrence_id() {
    let mut event = weekly(
        json!({"2026-02-09T09:30:00": {"title": "Retro"}}),
        json!({}),
    );
    event["iCalendar"] = json!({
        "@type": "ICalComponent",
        "name": "vevent",
        "convertedProperties": {"duration": {"@type": "ICalProperty", "name": "dtend"}},
    });

    let ics = back(&event);

    assert!(
        component(&ics, "SUMMARY:Retro").contains(&"DTEND;TZID=Europe/Paris:20260209T101500"),
        "{ics}"
    );
}

#[test]
fn keeps_an_override_moved_onto_the_start_of_its_series() {
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
               BEGIN:VEVENT\r\nUID:15\r\nDTSTART;TZID=Europe/Paris:20260202T093000\r\n\
               SUMMARY:Planning\r\nRRULE:FREQ=WEEKLY\r\nEND:VEVENT\r\n\
               BEGIN:VEVENT\r\nUID:15\r\nRECURRENCE-ID;TZID=Europe/Paris:20260209T093000\r\n\
               DTSTART;TZID=Europe/Paris:20260202T093000\r\nSUMMARY:Retro\r\nEND:VEVENT\r\n\
               END:VCALENDAR\r\n";
    let group = group(ics);

    assert_eq!(
        entry(&group, "recurrenceOverrides"),
        json!({"2026-02-09T09:30:00": {"start": "2026-02-02T09:30:00", "title": "Retro"}})
    );

    let back = back(&group);
    assert!(
        component(&back, "SUMMARY:Retro").contains(&"DTSTART;TZID=Europe/Paris:20260202T093000"),
        "{back}"
    );
    assert_eq!(again(&group), group);
}

#[test]
fn moves_the_due_date_of_a_task_occurrence() {
    let task = |start: Value| {
        let mut task = json!({
            "@type": "Task",
            "uid": "16",
            "title": "Report",
            "due": "2026-02-02T17:00:00",
            "recurrenceRules": [{"@type": "RecurrenceRule", "frequency": "weekly"}],
        });
        if !start.is_null() {
            task["start"] = start;
        }
        task
    };

    let mut due = task(Value::Null);
    due["recurrenceOverrides"] = json!({"2026-02-09T17:00:00": {"title": "Final report"}});
    let ics = back(&due);
    assert!(
        ics.contains("SUMMARY:Final report") && ics.contains("DUE:20260209T170000\r\n"),
        "{ics}"
    );

    let mut both = task(json!("2026-02-02T09:00:00"));
    both["recurrenceOverrides"] = json!({"2026-02-09T09:00:00": {"title": "Final report"}});
    let ics = back(&both);
    assert!(
        ics.contains("DTSTART:20260209T090000\r\n") && ics.contains("DUE:20260209T170000\r\n"),
        "{ics}"
    );

    let group = group(&ics);
    assert_eq!(
        entry(&group, "recurrenceOverrides"),
        json!({"2026-02-09T09:00:00": {
            "start": "2026-02-09T09:00:00",
            "due": "2026-02-09T17:00:00",
            "title": "Final report",
        }})
    );
    assert_eq!(again(&group), group);
}

#[cfg(feature = "tzdb")]
#[test]
fn names_an_occurrence_on_the_clock_of_its_series() {
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
               BEGIN:VEVENT\r\nUID:15\r\n\
               EXDATE:20260216T083000Z\r\n\
               RDATE;TZID=Europe/London:20260218T083000\r\n\
               DTSTART;TZID=Europe/Paris:20260202T093000\r\n\
               SUMMARY:Planning\r\nRRULE:FREQ=WEEKLY\r\nEND:VEVENT\r\n\
               BEGIN:VEVENT\r\nUID:15\r\nRECURRENCE-ID:20260209T083000Z\r\n\
               DTSTART:20260209T093000Z\r\nSUMMARY:Planning\r\nEND:VEVENT\r\n\
               END:VCALENDAR\r\n";
    let group = group(ics);

    let overrides = entry(&group, "recurrenceOverrides");
    let ids: Vec<&String> = overrides.as_object().expect("overrides").keys().collect();
    assert_eq!(
        ids,
        [
            "2026-02-09T09:30:00",
            "2026-02-16T09:30:00",
            "2026-02-18T09:30:00"
        ]
    );
    assert_eq!(
        overrides["2026-02-16T09:30:00"],
        json!({"excluded": true}),
        "{group:#}"
    );

    let back = back(&group);
    for line in [
        "EXDATE;TZID=Europe/Paris:20260216T093000\r\n",
        "RDATE;TZID=Europe/Paris:20260218T093000\r\n",
        "RECURRENCE-ID;TZID=Europe/Paris:20260209T093000\r\n",
        "DTSTART:20260209T093000Z\r\n",
    ] {
        assert!(back.contains(line), "missing `{line}` in:\n{back}");
    }
    assert_eq!(again(&group), group);
}

#[test]
fn keeps_the_roles_a_line_does_not_tell() {
    let participant = |roles: Value| {
        json!({
            "@type": "Participant",
            "sendTo": {"imip": "mailto:ada@example.com"},
            "roles": roles,
        })
    };

    for roles in [
        json!({"attendee": true}),
        json!({"attendee": true, "optional": true}),
        json!({"informational": true}),
        json!({"attendee": true, "informational": true}),
        json!({"attendee": true, "example.com:scribe": true}),
        json!({"owner": true}),
        json!({"owner": true, "attendee": true, "chair": true}),
    ] {
        let mut event = weekly(json!({}), json!({"a/1": participant(roles.clone())}));
        event
            .as_object_mut()
            .expect("an object")
            .remove("recurrenceOverrides");

        let group = Ical::from_jscalendar(&event)
            .expect("a readable Event")
            .to_jscalendar();
        assert_eq!(
            entry(&group, "participants")["a/1"]["roles"],
            roles,
            "{group:#}"
        );
        assert_eq!(again(&group), group);
    }
}

#[test]
fn sets_a_member_inside_one_the_conversion_wrote() {
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:15\r\n\
               DTSTART:20260202T093000Z\r\n\
               ATTACH;JSID=doc:https://example.com/doc\r\n\
               JSPROP;JSPTR=\"links/doc/example.com:foo\":\"bar\"\r\n\
               JSPROP;JSPTR=\"links/doc/href\":\"https://example.com/other\"\r\n\
               END:VEVENT\r\nEND:VCALENDAR\r\n";
    let group = group(ics);

    let link = &entry(&group, "links")["doc"];
    assert_eq!(link["example.com:foo"], json!("bar"));
    assert_eq!(link["href"], json!("https://example.com/doc"));
}

#[test]
fn keeps_every_member_of_what_an_event_collects() {
    let link = json!({
        "@type": "Link",
        "href": "https://example.com/plan",
        "contentType": "application/pdf",
        "size": 4096,
        "rel": "enclosure",
        "title": "Plan, v2",
        "example.com:pages": [1, 2],
    });
    let event = json!({
        "@type": "Event",
        "uid": "15",
        "start": "2026-02-02T09:30:00",
        "links": {"plan": link},
        "locations": {
            "2": {
                "@type": "Location",
                "name": "HQ",
                "description": "Third floor",
                "coordinates": "geo:48.85,2.35",
                "locationTypes": {"office": true},
                "relativeTo": "start",
                "timeZone": "Europe/Paris",
                "links": {"map": link},
            },
            "a/b": {"@type": "Location", "name": "Annex", "relativeTo": "end"},
        },
        "virtualLocations": {"call": {
            "@type": "VirtualLocation",
            "uri": "https://example.com/call",
            "name": "Call",
            "description": "Code 1234",
            "features": {"audio": true, "video": true},
        }},
        "participants": {"3": {
            "@type": "Participant",
            "name": "Ada",
            "email": "ada@example.com",
            "description": "Speaks first\nand last",
            "sendTo": {"imip": "mailto:ada@example.com", "web": "https://example.com/reply"},
            "kind": "individual",
            "roles": {"attendee": true, "example.com:scribe": true},
            "locationId": "2",
            "language": "fr",
            "participationStatus": "accepted",
            "participationComment": "Late",
            "expectReply": true,
            "scheduleAgent": "client",
            "scheduleForceSend": true,
            "scheduleSequence": 3,
            "scheduleStatus": ["2.0", "1.1"],
            "scheduleUpdated": "2026-01-01T00:00:00Z",
            "invitedBy": "4",
            "memberOf": {"mailto:team@example.com": true},
            "links": {"photo": link},
        }},
        "alerts": {"soon": {
            "@type": "Alert",
            "trigger": {"@type": "OffsetTrigger", "offset": "-PT5M"},
            "action": "display",
            "relatedTo": {"late": {"@type": "Relation", "relation": {"parent": true}}},
        }},
        "relatedTo": {"16": {
            "@type": "Relation",
            "relation": {"child": true, "next": true},
        }},
    });

    let ics = back(&event);
    let group = group(&ics);

    for member in event.as_object().expect("an object").keys() {
        let mut held = entry(&group, member);

        // NOTE: A Location that was a component says so in a hatch of its own.
        if member == "locations" {
            held["2"].as_object_mut().expect("HQ").remove("iCalendar");
        }

        assert_eq!(held, event[member], "`{member}` in:\n{ics}");
    }
    assert_eq!(again(&group), group);
}

#[test]
fn gives_no_two_elements_one_key() {
    let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:15\r\n\
               DTSTART:20260202T093000Z\r\n\
               ATTENDEE;JSID=2:mailto:ada@example.com\r\n\
               ATTENDEE:mailto:bob@example.com\r\n\
               ATTENDEE:mailto:cy@example.com\r\n\
               ATTENDEE;JSID=1:mailto:dee@example.com\r\n\
               ATTENDEE;JSID=2:mailto:eve@example.com\r\n\
               JSPROP;JSPTR=\"participants/4/email\":\"fay@example.org\"\r\n\
               BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\n\
               BEGIN:VALARM\r\nJSID:1\r\nACTION:DISPLAY\r\nTRIGGER:-PT9M\r\nEND:VALARM\r\n\
               END:VEVENT\r\nEND:VCALENDAR\r\n";
    let group = group(ics);

    let participants = entry(&group, "participants");
    let addresses: Vec<(&String, &Value)> = participants
        .as_object()
        .expect("participants")
        .iter()
        .map(|(key, participant)| (key, &participant["sendTo"]["imip"]))
        .collect();
    assert_eq!(
        addresses,
        [
            (&"1".to_owned(), &json!("mailto:dee@example.com")),
            (&"2".to_owned(), &json!("mailto:ada@example.com")),
            (&"3".to_owned(), &json!("mailto:bob@example.com")),
            (&"5".to_owned(), &json!("mailto:cy@example.com")),
            (&"6".to_owned(), &json!("mailto:eve@example.com")),
        ],
        "a JSID holds its key, and no position takes one a JSID or a JSPTR names"
    );

    let alerts = entry(&group, "alerts");
    let offsets: Vec<&Value> = alerts
        .as_object()
        .expect("alerts")
        .values()
        .map(|alert| &alert["trigger"]["offset"])
        .collect();
    assert_eq!(offsets, [&json!("-PT9M"), &json!("-PT5M")], "{alerts}");
    assert_eq!(again(&group), group);
}
