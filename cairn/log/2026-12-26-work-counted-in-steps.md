---
cairn: log
change: work-counted-in-steps
landed: 2026-12-26
---

# Work counted in steps

Landed [work-counted-in-steps](../changes/archive/work-counted-in-steps/proposal.md), from the audit of the coroutine-v2 family, whose alarm daemon reads calendars that anybody may write in.

**The count.** A `&mut u64` goes down through every loop whose length the calendar decides, 0 meaning that no step is left, and a plain function runs the same code with `u64::MAX`. The weights come from measures, so that a step takes 1 to 36 ns and what a call holds in memory is paid for too. An ordinary item takes 1,200 to 40,000 steps to be read, or to have its firings listed; a million steps took 53 ms at most on the items written to be the slowest.

**The walk.** A rule matching nothing more was followed to the year 9999, however short the window. Each walk now ends its rules with its window. Reading a series also compared each override with every other: 300 of them took 90 ms, and take 0.4.

**The revision.** 0.7.0 made the occurrences follow the highest `SEQUENCE`, while the alarms kept to the last series listed and the first override, so an event listed twice could fire the alarms of the revision it replaced. Both now come from one choice.

Checked with a throwaway program, not kept, reading random calendars with the code of 0.7.3 and with this one, the two repairs of the day carried over to the first: 13,007 calendars and 2,150,784 answers were the same, and each twin gave the plain answer, taking the same steps twice. It is what found the rule ending before its `UNTIL`, logged apart.

Capabilities moved: alarm, recurrence, tz.
