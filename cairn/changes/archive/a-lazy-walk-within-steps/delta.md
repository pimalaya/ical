---
cairn: delta
change: a-lazy-walk-within-steps
---

## MODIFIED Requirements

### Requirement: Work is counted in steps, on request

A paragraph is added after the first, and a scenario:

A consumer walking a series itself SHALL have the same bound: `next_within`, beside `next`, on the lazy walks of a rule (`IcalRecurExpand`) and of a set (`IcalRecurSetExpand`). It answers `None` at the end of the walk as well, the steps left telling the two apart. `stop_after`, beside `skip_to`, SHALL end every rule of either walk with a window, the dates and the overrides past it still yielded. Taking so many occurrences from a walk is no such bound: where every one is removed, `next` looks for the first up to the year 9999.

#### Scenario: A lazy walk yielding nothing
- GIVEN a set of `RRULE:FREQ=MINUTELY` and `EXRULE:FREQ=MINUTELY`
- WHEN its walk is asked for its next occurrence within 200,000 steps
- THEN the answer is `None` and no step is left, and some are when the walk is stopped after a day
