---
cairn: log
change: what-the-server-found
landed: 2026-12-21
---

# What the server found

Four defects Pimalaya Server recorded in the tests of its dates crate: an end in another zone than its start converting to JSCalendar with a wrong length, a series starting in a gap one date too long, a `BYDAY` that is not ASCII panicking the conversion, and an override naming a date its rule does not give.

## What landed

- src/jscalendar/clock.rs: `IcalClocks`, the zones a conversion reads, each held once as `IcalTzTransitions`. `span` measures from a start to an end, days on the start's clock and the rest on the timeline (RFC 8984 1.4.6), `end` adds a duration back the same way, and `UNTIL` goes through it too.
- Export: the zone of an end on another clock is `endTimeZone` in 2.0 and the `tzid` of the `duration` record in RFC 8984. A `DTEND` beside a zone nothing defines stays whole in the hatch. A `DUE` on another clock is told on the start's. `DTEND` and `DUE` convert after the start, whatever their order.
- Import: the end comes back on its own clock. One past year 9999 is kept as a `DURATION`: the addition overflowed and panicked on a `duration` such as `P99999999999999999D`.
- src/jscalendar/export/temporal.rs: `nday` cuts `BYDAY` on characters. The other places src/ cuts a text by position were read for the same fault, and none has it.
- src/recur/expand.rs: a start in a gap is yielded and counted when the rule names it. The set always held it, so the rule dropping it gave `COUNT` one date too many.
- src/recur/instant.rs: the length of an `RDATE` period is added saturating. Found by reading, no test shows it.
- src/tz.rs: `IcalTzTransitions::local`.

## Overrides stay as they were

An override naming no generated instance still stands. RFC 5545 does not settle it, and the reasons to show it are in the proposal and now in the spec.

## One test corrected

tests/recur_gap.rs held that a rule whose every instance falls in a gap yields nothing, its start included. RFC 5545 3.3.10 always counts `DTSTART`, so it now yields its start alone, and nothing when the start is before the first of them.

## Tests

Each new test but the property test and the one of `IcalTzTransitions::local`, written after the fix, failed on the code before: `PT6H` for the twelve hours of the flight, `PT10H` for a nine-hour night, 15:30 for 21:30 on a `DUE`, four occurrences for `COUNT=3`, a panic in `nday` and one on the overflow. A property test holds that an event's start and end name the same instants after a round trip in either version, over zones, gaps and folds.

Fuzzing, with no crash: `recur` 4.3 million runs in 241 seconds, `jscalendar` 61,714 in 301 on top of a 200 second run, `parse` 593,079 in 121.

Not timed: a conversion of a zoned event now reads each of its zones, once per conversion, and a walk in a zone compares each candidate with its start. To measure: `to_jscalendar` over a large calendar of zoned events and over a single one, and the zoned expansion bench.
