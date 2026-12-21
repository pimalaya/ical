---
cairn: delta
change: what-the-server-found
---

## ADDED Requirements

### Requirement: An end is measured on its own clock

In jscalendar. A `DTEND` converts to the length between the instants the start and the end name, each read on its own clock, days counted on the start's and the rest on the timeline (RFC 8984 1.4.6), and a duration is added back the same way. The zone of an end on another clock is the `endTimeZone` of 2.0 and stays in the RFC 8984 record. An end no zone places stays whole in the escape hatch. A `DUE` on another clock than its `DTSTART` is told on the start's.

## MODIFIED Requirements

### Requirement: What JSCalendar normalises

In jscalendar. An event ending in another zone than it starts in comes back as written.

### Requirement: JSCalendar 2.0

In jscalendar. `endTimeZone` is written and read.

### Requirement: A nonexistent local time is dropped and not counted

In recurrence. The start of an expansion is kept and counted wherever it falls.

### Requirement: Overrides replace instances

In recurrence. Why an override naming no generated instance stands.

### Requirement: The crossing to an instant follows the RFC's two answers

In tz. `IcalTzTransitions::local` answers as `IcalTz::local`.

## REMOVED Requirements
