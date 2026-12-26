---
cairn: change
id: work-counted-in-steps
status: landed
created: 2026-12-26
---

# Work counted in steps

## Why

An event is written by anybody who can send an invitation, and whoever writes it decides how much work reading it takes. A few lines are enough: a rule recurring every second, two thousand alarms each counting back over a year of occurrences, `REPEAT:4294967295`, an `EXRULE` removing every instance of an endless rule. A lazy walk leaves the bound to whoever takes from it, but a function giving a whole window has nobody to stop it, and `IcalAlarms::firings` is one: the audit of 2026-12-26 showed that one such event in a watched calendar silences every alarm of a daemon.

Bounding from outside does not hold. The audit wrote that repair, which counted the occurrences and the alarms of an item before asking for its firings. Four events, each within every bound, still took minutes, and the bounds silenced a sound event whose alarm was far from it.

## What

- Count the work where it is done, in steps: a day tried, a date read, a transition placed.
- Give each function that reads a whole window a twin that takes the steps it may spend, lowers them, and answers `None` once none is left. The plain functions keep their signatures and run the same code.
- End a walk with its window, rather than follow a rule that matches nothing more to the year 9999.
- Give a consumer what it needs beside a firing without reading the calendar again: the occurrence it counts from, the component holding the alarm, the timeline.
- Read the alarms from the revision the occurrences are read from: naming the components showed that they were not.

## Out

- A bound in the plain functions: a program reading its own calendar has no use for one.
- The parser, whose work is in proportion to the text it is given.
