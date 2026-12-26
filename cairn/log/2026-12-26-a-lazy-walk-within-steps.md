---
cairn: log
change: a-lazy-walk-within-steps
landed: 2026-12-26
---

# A lazy walk within a number of steps

`IcalRecurSetExpand::next_within` and `IcalRecurExpand::next_within` are public: the next occurrence, within the steps given. So is `stop_after`, which ends either walk with a window. A consumer taking so many occurrences from a walk had no bound where every one is removed, and three programs were held for ever by one such event.

Capabilities touched: recurrence.
