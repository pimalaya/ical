---
cairn: change
id: what-the-server-found
status: landed
created: 2026-12-21
---

# What the server found

## Why

Pimalaya Server reads every event through this crate, its expansion and its JSCalendar conversion both, and its tests recorded four defects on 2026-12-21.

1. An event ending in another zone than it starts in converts to a wrong length. `DTEND` was subtracted from `DTSTART` digit by digit, whatever clock each is told on: 09:30 in Paris to 15:30 in New York read `PT6H` where twelve hours pass, and came back ending in Paris six hours early. The same subtraction ignored a change of clock between a start and an end of one zone, an hour off on those nights (RFC 8984 1.4.6 adds hours on the timeline), and a `DUE` in another zone than its `DTSTART` kept its digits on the wrong clock.
2. A series starting in the gap of a change of clock holds one date more than its `COUNT`. The rule dropped its own first date as a generated instance in a gap (RFC 5545 3.3.10) and counted `COUNT` others, beside the `DTSTART` the set always holds.
3. Converting a rule whose `BYDAY` ends on a character that is not ASCII panics: `nday` cut the last two bytes off. The 2026-08-08 fix of the same cut in `IcalRecurWeekdayNum` had not reached the conversion, which no fuzz target ran.
4. An override naming a date the rule does not give is a date of the series. Asked whether it should be.

## What

1. Measure between instants, each end on its own clock, days on the start's clock and the rest on the timeline, and add a duration back the same way. Keep the end's zone: `endTimeZone` in 2.0, the `TZID` left over in the escape hatch's record in RFC 8984. Keep an end no zone places whole in the hatch rather than state a wrong length. Tell a `DUE` on the start's clock the same way.
2. The start of an expansion is written, not generated: it happens in a gap too (3.3.5) and always counts as the first occurrence (3.3.10), so a rule naming it yields and counts it.
3. Cut `BYDAY` on characters.

A fuzz target runs the conversion both ways, and the `recur` one checks an expansion in a zone against the plain one.

## Not changed

A start in a gap was already placed right. The server's test calls 01:30Z "before the gap" for `DTSTART;TZID=Europe/Paris:20260329T023000`, but the gap opens at 01:00Z: 02:30 read at the offset before it is 01:30Z, which the clock shows as 03:30, RFC 5545 3.3.5's own example. With `DTEND` at 03:30, the same instant, that series does last no time, and 3.8.5.3 gives every other instance the same exact length.

An override naming a date no rule gives still stands (4), as ruled with the maintainer on 2026-10-29 ([what-the-timeline-oracle-found](../what-the-timeline-oracle-found/proposal.md)). RFC 5545 does not settle it: 3.8.4.4 has a `RECURRENCE-ID` name an instance of the set and says nothing of one that does not. Three reasons weigh for showing it. RFC 5546 sends an attendee invited to one date that component alone, with no series to check it against, so one naming no known date is ordinary. A series whose rule or start moved leaves its edited dates behind, each written by somebody, and hiding one loses a meeting silently where showing it is seen and deleted. The one case known to be wrong, a former series a reschedule left behind, is told apart by its own `RRULE` and lower `SEQUENCE` and is dropped already. It takes no `COUNT` slot, and an `EXDATE` on its identity removes it.
