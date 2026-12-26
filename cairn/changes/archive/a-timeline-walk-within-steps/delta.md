---
cairn: delta
change: a-timeline-walk-within-steps
---

## MODIFIED Requirements

### Requirement: Work is counted in steps, on request

The paragraph on a consumer walking a series itself names the walk of a timeline too:

A consumer walking a series itself SHALL have the same bound: `next_within`, beside `next`, on the lazy walks of a rule (`IcalRecurExpand`), of a set (`IcalRecurSetExpand`) and of a timeline (`IcalRecurTimelineExpand`). It answers `None` at the end of the walk as well, the steps left telling the two apart. `stop_after`, beside `skip_to`, SHALL end every rule of the first two with a window, as a timeline's walk does itself, the dates and the overrides past it still yielded.
