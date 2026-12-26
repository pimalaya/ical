---
cairn: log
change: alarm-instants
landed: 2026-10-29
---

# When an alarm fires

Landed [alarm-instants](../changes/archive/alarm-instants/proposal.md), released in 0.7.0: src/alarm.rs resolves the `VALARM`s of one `UID` to the instants they fire at over a window, on top of the walk of a series to instants. This entry, the specification and the line of the changelog were written on 2026-12-26, the release having gone out without them.

The answers the change calls provisional are the ones released, and stand: a trigger counting from the start of a to-do with a `DUE` alone counts from its `DUE`, a dated event with no end lasts its day, an absolute trigger without its `Z` reads on the floating clock, and the firings come as a sorted list rather than lazily.

Capabilities moved: alarm (new).
