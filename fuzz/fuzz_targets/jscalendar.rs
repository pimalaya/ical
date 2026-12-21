#![no_main]

//! Coverage-guided fuzz target for the JSCalendar conversion and the walk of
//! a series on the timeline. Two oracles: converting any calendar that parses
//! to JSCalendar and back, twice and in both versions, never panics, and
//! walking its series, before and after, never panics nor yields an occurrence
//! ending before it starts.
//!
//! What a conversion keeps is asserted in tests/, on calendars that say
//! something: an arbitrary one contradicts itself in ways no mapping settles.

use ical::{
    ical::Ical, jscalendar::IcalJscalendarVersion, recur::instant::IcalRecurTimeline,
    tree::cst::IcalCst, tzdb,
};
use libfuzzer_sys::fuzz_target;

/// How many occurrences one series is asked for.
const TAKE: usize = 16;

/// The last year the zones of the database are read to.
const THROUGH: i32 = 2040;

fuzz_target!(|data: &[u8]| {
    let Ok(cst) = IcalCst::parse(data) else {
        return;
    };

    let ical = cst.decode();
    walk(&ical);

    for version in [IcalJscalendarVersion::V1_0, IcalJscalendarVersion::V2_0] {
        let group = ical.to_jscalendar_as(version);
        let back = Ical::from_jscalendar(&group).expect("a Group reads back");
        walk(&back);

        let again = back.to_jscalendar_as(version);
        let _ = Ical::from_jscalendar(&again).expect("a Group reads back twice");
    }
});

/// Walks every component as a series of its own, on the calendar's zones
/// completed from the database.
fn walk(ical: &Ical<'_>) {
    let zones = tzdb::zones(&ical.components, THROUGH);

    for component in &ical.components {
        let timeline = IcalRecurTimeline::of_component(component, &zones);

        for instant in timeline.expand(i64::MIN / 4, i64::MAX / 4).take(TAKE) {
            assert!(instant.start <= instant.end, "an occurrence ends first");
        }
    }
}
