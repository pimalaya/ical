---
cairn: change
id: a-lazy-walk-within-steps
status: landed
created: 2026-12-26
---

# A lazy walk within a number of steps

## Why

Calendula, the Android bridge and the index of a pimdir store walk a series themselves and take so many occurrences from it at most. That bounds nothing where every occurrence is removed: on `RRULE:FREQ=MINUTELY` beside `EXRULE:FREQ=MINUTELY`, the walk looks for its first occurrence up to the year 9999. One such event, which an invitation is enough to file, held `calendula event list`, `neverest sync` and the calendar of the phone for ever.

The steps of [work-counted-in-steps](../work-counted-in-steps/proposal.md) bound the functions reading a whole window. The walks count them already, out of reach of a consumer.

## What

- `next_within` is public on the walk of a rule and on that of a set, beside `next`.
- `stop_after` is public on both, beside `skip_to`: a walk ends with its window.
- The header of the recurrence module no longer says that whoever takes from a lazy walk bounds it.

## Out

- A bound in `next` itself: an iterator has no way to tell a walk that is over from one given up.
