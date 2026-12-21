---
cairn: tasks
change: what-the-server-found
---

- [x] src/jscalendar/clock.rs: `IcalClocks`, the zones of one conversion read once each, `span` and `end` on them
- [x] Export: `DTEND` measured on both clocks, its zone in `endTimeZone` or the record, whole in the hatch when a zone is unknown; `DUE` told on the start's clock, after the start whatever their order
- [x] Import: `endTimeZone` and the recorded zone told back, days on the clock and the rest on the timeline
- [x] A length past year 9999 kept as a `DURATION`, the addition overflowing before
- [x] `UNTIL` through the same clocks, `until_zone` removed
- [x] `nday` cut on characters, and the other cuts of text by position in src/ read for the same fault
- [x] `IcalRecurExpand`: the start kept and counted in a gap
- [x] `IcalTzTransitions::local`
- [x] Tests failing first; a property test of the instants an event keeps
- [x] Fuzz: `jscalendar` target, `recur` in a zone
- [x] Fold into jscalendar, recurrence and tz, log, CHANGELOG
