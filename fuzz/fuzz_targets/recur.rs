#![no_main]

//! Coverage-guided fuzz target for the recurrence layer. Five oracles:
//! decoding an arbitrary rule must never panic, expanding whatever decodes
//! must never panic, an expansion must terminate and come out in
//! chronological order, skipping ahead must yield what the full walk yields
//! from that point on, and expanding in a zone must yield the occurrences of
//! the plain walk less those in a gap, the start kept, `COUNT` of them.
//!
//! The bound below is what makes the third oracle a test rather than a hang:
//! an endless rule is legitimate, so the target takes a fixed prefix and checks
//! that asking for it returns at all.

use std::sync::LazyLock;

use ical::{
    recur::{IcalRecurDateTime, IcalRecurRule, expand::IcalRecurExpand},
    tz::{IcalTz, IcalTzTransitions},
    tzdb,
};
use libfuzzer_sys::fuzz_target;

/// How many occurrences one input is asked for.
const TAKE: usize = 32;

/// The zone an expansion is filtered by.
static PARIS: LazyLock<IcalTz> = LazyLock::new(|| tzdb::zone("Europe/Paris", 2040).unwrap());

/// Checks an expansion in a zone against the plain one, filtered by hand and
/// counted after.
fn in_zone(rule: &IcalRecurRule, start: IcalRecurDateTime) {
    let endless = IcalRecurRule {
        count: None,
        ..rule.clone()
    };
    let count = rule.count.map_or(TAKE, |count| TAKE.min(count as usize));
    let mut zone = IcalTzTransitions::of_zone(PARIS.clone());

    let expected: Vec<_> = IcalRecurExpand::new(endless, start)
        .filter(|at| *at == start || !zone.is_gap(*at))
        .take(count)
        .collect();
    let zoned: Vec<_> = IcalRecurExpand::new(rule.clone(), start)
        .in_zone(PARIS.clone())
        .take(TAKE)
        .collect();

    assert_eq!(zoned, expected, "a zone filters more or less than gaps");
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = core::str::from_utf8(data) else {
        return;
    };

    // The rule and the start both come off the wire, so split the input into
    // the two of them rather than pinning the start.
    let (start, rule) = text.split_once('\n').unwrap_or(("19970902T090000", text));

    let Ok(rule) = IcalRecurRule::parse(rule) else {
        return;
    };
    let start = IcalRecurDateTime::parse(start).unwrap_or(IcalRecurDateTime::date(1997, 9, 2));

    let walked: Vec<_> = IcalRecurExpand::new(rule.clone(), start)
        .take(TAKE)
        .collect();

    let mut previous = None;
    for occurrence in &walked {
        assert!(*occurrence >= start, "an occurrence precedes the start");
        if let Some(previous) = previous {
            assert!(*occurrence > previous, "occurrences are out of order");
        }
        previous = Some(*occurrence);
    }

    in_zone(&rule, start);

    // NOTE: Skip to an occurrence and to the second after the one before it,
    // so both an exact hit and a gap are checked.
    let half = walked.len() / 2;
    if half == 0 {
        return;
    }

    let after = IcalRecurDateTime::from_seconds(walked[half - 1].seconds() + 1);
    for from in [walked[half], after] {
        let mut expand = IcalRecurExpand::new(rule.clone(), start);
        let skipped: Vec<_> = expand.skip_to(from).take(TAKE - half).collect();

        assert_eq!(
            skipped,
            walked[half..],
            "skipping ahead disagrees with the full walk"
        );
    }
});
