---
cairn: change
id: nothing-dropped-inside-an-event
status: landed
created: 2026-12-26
---

# Nothing dropped inside an event

## Why

A JMAP calendar client reads an event as iCalendar, edits it and sends back what differs from the JSCalendar object it read. Whatever the conversion loses on the way is then a difference, and is erased on the server by an edit that never touched it.

The audit of 2026-12-26 found two losses: an override naming no `start`, which is how Stalwart returns an occurrence whose title alone changed, was read at the start of its series, and the roles a `ROLE` has no word for were dropped. Reading random events both ways showed they were two of a kind: any member of a participant, place, link or alert its line does not tell was dropped, two elements could take one key and the second replace the first, a participant with it, and an `EXDATE` in UTC on a zoned series named another occurrence.

## What

- Read an override at its recurrence id, and name on export the dates that are not that.
- Tell a recurrence id on the clock of the series, as `UNTIL` is.
- Give no two elements of a collection one key.
- Import a component, convert it back, and carry in a `JSPROP` whatever of its collections that does not give back, in place of a list of what each mapping loses.
