---
cairn: log
change: nothing-dropped-inside-an-event
landed: 2026-12-26
---

# Nothing dropped inside an event

Landed [nothing-dropped-inside-an-event](../changes/archive/nothing-dropped-inside-an-event/proposal.md), from the audit of the coroutine-v2 family, whose io-jmap sends an edited event as its difference with the one it read.

**Dates.** An override naming no `start` was a copy of its series, so it came out at the series' start: `patch::unfold` now starts from an occurrence whose `start` is its recurrence id (RFC 8984 4.3.5), a Task's `due` moving with it. The other way, `patch::fold` names a `start` or `due` that is not what `unfold` would give, which is what an occurrence moved exactly onto its series' start needed. An `EXDATE`, `RDATE` or `RECURRENCE-ID` kept its digits whatever its zone, so `EXDATE:20260216T083000Z` on a 09:30 Paris series excluded nothing: `local::told` tells it on the series' clock, with the zones and the gap and fold rules `UNTIL` already had.

**Keys.** An element with no `JSID` took its position even when another held it. In 2.0 the `ORGANIZER` converts first and took `1`, so an organizer that was not the first participant removed the one that was. `Keys` hands them out: a stated key unless it is held, else the next position nobody names, `JSPTR`s included, so that a new line never inherits the members of a removed one. The position only goes up, which keeps a hostile list of keys linear.

**Members.** Rather than add to each mapping what it loses, the import converts the component it wrote back and carries every member that is missing, by pointer. The export already read a `JSPROP`, but ignored one pointing inside a member it had written; it now ignores only one whose target exists.

Checked with two throwaway generators, not kept: 8,369 events of every nested member of RFC 8984 and 2.0 came back the same through the text of the calendar, 2.0's outranked roles aside, and 5,789 occurrences of 2,331 series had the members an independent reading of 4.3.5 gives. The tests kept state one case of each, and each fails on 0.7.3.

Left as found: in RFC 8984, removing the organizer from one occurrence leaves its `replyTo`, so a second conversion writes a bare `ORGANIZER` there; a Location that was a `VLOCATION` says so in a hatch of its own even when its members already do.

Capabilities moved: jscalendar.
