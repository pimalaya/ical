---
cairn: log
change: a-rule-ends-with-its-last-period
landed: 2026-12-26
---

# A rule ends with its last period

`FREQ=HOURLY;BYMINUTE=0,30` from 09:30 ending `UNTIL` 12:00 stopped at 11:30. The walk compared `UNTIL` with its cursor, which carries the minute and second of the start at `HOURLY` and `MINUTELY`: 12:30 was past the end, and the occurrence at 12:00 went with it. A yearly rule on `BYWEEKNO=1` lost the same way the days its last first week spends in December, `UNTIL=20251231` leaving out 29 December 2025, the Monday of week 1 of 2026.

The bound is now compared with the earliest date-time the period can hold. An `EXRULE` ended early like any rule, so it left in the instance it was written to remove, which is how this was found: while counting the work of a walk, a random calendar gave one occurrence more once each walk ended with its window.

Checked against python-dateutil with a throwaway generator, not kept. Of 10,000 rules ending at a random `UNTIL`, 299 stopped too early and none does now. What still differs is `BYWEEKNO` beside an `INTERVAL` above 1: a week belongs to its ISO week-year here, and to the year its days fall in there.

Capabilities moved: recurrence.
