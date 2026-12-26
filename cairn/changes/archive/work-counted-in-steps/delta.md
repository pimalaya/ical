---
cairn: delta
change: work-counted-in-steps
---

The first requirement of each list belongs to spec/recurrence.md, with the second modified one; the other two added go to spec/alarm.md and the last modified to spec/tz.md.

## ADDED Requirements

### Requirement: Work is counted in steps, on request

Every function reading a whole window, or all of a calendar's zones, SHALL have a twin taking the steps it may spend: `IcalRecurTimeline::of_uid_within`, `expand_within` and `first_within`, the first occurrence alone, here; `IcalAlarms::of_uid_within` and `firings_within` ([alarm](./alarm.md)); `tzdb::zones_within` ([tz](./tz.md)). A twin SHALL lower the steps by what it does and answer `None` once none is left, never a part of the answer, so the same steps given to several calls bound them together.

A step is one small thing done: a day tried against a rule, a date read, a zone's transition placed, a repetition passed over. The time and the memory of a call SHALL both stay in proportion to the steps it spends, whatever the calendar says. With steps enough a twin SHALL give what the plain function gives, and the same calendar, zones and window SHALL always take the same steps, on any machine.

An ordinary series SHALL take few, however long it has run: twenty years of a weekly series are read, one of its weeks walked and its alarms listed, in under twenty thousand.

#### Scenario: A rule recurring every second
- GIVEN an event with `RRULE:FREQ=SECONDLY`, alone or beside the `EXRULE` removing its every instance
- WHEN a week of it is walked within 200,000 steps
- THEN the answer is `None`

#### Scenario: The first occurrence of an endless rule
- GIVEN an event with `RRULE:FREQ=MINUTELY`
- WHEN its first occurrence in a week is asked for within 20,000 steps
- THEN it is the week's first minute, and `None` once an `EXRULE:FREQ=MINUTELY` removes every instance

#### Scenario: A rule matching nothing
- GIVEN an event of January with `RRULE:FREQ=MINUTELY;BYMONTH=2;BYMONTHDAY=30`
- WHEN a week of July is walked within 20,000 steps
- THEN the answer is an empty list, not `None`: the walk ends with the week

#### Scenario: The same steps for several calls
- GIVEN the steps that reading a series, walking it and listing its firings take together
- WHEN the three are given exactly those
- THEN the last answers `None`, and with one more step all three answer

### Requirement: The components behind the firings

The alarms SHALL be read from the components the occurrences are: of a `UID` stated several times, the series and the overrides of the highest `SEQUENCE` ([recurrence](./recurrence.md)), so the alarms of a revision replaced fire no more. `IcalAlarms::holders` SHALL name each of them once, by the identity a firing's `over` holds and its place among the components read, and `IcalAlarms::timeline` SHALL give the walk the occurrences come from, so a consumer reads what it tells of a firing, a summary or a start, without searching the calendar again.

#### Scenario: Two revisions in one calendar
- GIVEN a weekly series at `SEQUENCE:2` with a `-PT10M` alarm and the same event at `SEQUENCE:1` listed after it with a `-PT1H` alarm
- WHEN its firings are listed
- THEN each fires ten minutes before its start, none an hour before, and the holder is the first component

### Requirement: Firings within a number of steps

`IcalAlarms::of_uid_within` and `IcalAlarms::firings_within` SHALL read the alarms and list the firings within a number of steps ([recurrence](./recurrence.md)), an occurrence, an alarm tried on it, a repetition and a firing each costing some. `firings_within` SHALL give each firing with the occurrence it is counted from, start and end included, and none for an absolute trigger.

#### Scenario: A repetition without end
- GIVEN an alarm with `REPEAT:4294967295` and `DURATION:PT1S`
- WHEN its firings are listed over a week within 200,000 steps
- THEN the answer is `None`

#### Scenario: A repetition leaving the window
- GIVEN the same alarm with `DURATION:P1D`
- WHEN its firings are listed over a week within 200,000 steps
- THEN the week's come out, the repetitions past it costing nothing

## MODIFIED Requirements

### Requirement: A series walks to instants over a window

`IcalRecurTimeline::of_uid` SHALL read the series of one `UID` among a calendar's components, its overrides included, through a given list of zones, and `IcalRecurTimeline::expand` SHALL walk it over a window `[from, until)` of Unix seconds, lazily and in identity order, to occurrences carrying their identity (civil on the series' clock, and as an instant), their start and their end as instants, whether an override placed them, whether they were read on no zone, and whether they are all-day.

Each civil time SHALL be resolved through the zone its own clock names only once the set has placed the occurrence, as a written `DATE-TIME` (RFC 5545 3.3.5); an instance a rule generates in a gap is dropped as recurrence drops it. A floating or date time, or one under a `TZID` none of the zones defines, SHALL be read as if on UTC and flagged floating, so its civil time reads back from its instant exactly.

The end SHALL come from the occurrence's own component: its `DTEND` (a `VTODO`'s `DUE`) on its own clock, else its `DURATION`, else RFC 5545 3.6.1's default, a day for a `VEVENT` on a date and none otherwise. A `DTEND` span SHALL apply to every other instance as the exact seconds it measures (RFC 5545 3.8.5.3), an `RDATE` period's own span to its instance, and an instance a `RANGE=THISANDFUTURE` override shifts SHALL end as that override's own component does, the latest in force winning. A nominal duration SHALL be added in wall-clock days on the start's clock before resolution, an exact one in seconds after. An end before its start SHALL be swapped with it, the identity staying on `DTSTART` so a `RECURRENCE-ID` or an `EXDATE` still names it, and the walk SHALL reach an occurrence whose swapped start falls in the window.

An occurrence SHALL be yielded when it starts before `until` and ends after `from`, or, lasting no time, starts within the window, an override moving an instance in from outside the window included. The walk SHALL skip ahead to the window rather than walk from `DTSTART` and SHALL end with it, a rule matching nothing more followed no further; it SHALL bound nothing else itself: a consumer bounds what one series costs with steps (below), or takes from the walk. A series with no start, a `DTSTART` or a task's `DUE`, SHALL yield nothing and not fail. The same components, zones and window SHALL always yield the same occurrences.

#### Scenario: A one-day duration across a transition
- GIVEN `DTSTART;TZID=Europe/Paris:20261024T120000`, `DURATION:P1D` and the Paris `VTIMEZONE`
- WHEN the series is walked over that weekend
- THEN the occurrence ends at 12:00 Paris time on 25 October, 25 hours after it starts

#### Scenario: An exact duration across the same transition
- GIVEN the same start and `DURATION:PT24H`
- WHEN the series is walked
- THEN the occurrence ends 24 hours after it starts, at 11:00 Paris time

#### Scenario: An override in another zone
- GIVEN a daily Paris series and an override moving one instance to `TZID=America/New_York`
- WHEN the series is walked
- THEN that occurrence's start and end are the New York instants its own component states, and its identity is still the Paris instance it replaced

#### Scenario: An end in another zone
- GIVEN `DTSTART;TZID=Europe/Paris:20260706T090000`, `DTEND;TZID=America/New_York:20260706T090000` and a daily rule
- WHEN the series is walked
- THEN every occurrence lasts six hours, from 07:00Z to 13:00Z on its day

#### Scenario: An override moved in from years away
- GIVEN a weekly series from 2020 and an override moving its second instance to 8 July 2026
- WHEN the series is walked over 7 to 9 July 2026
- THEN that override is the one occurrence, unless an `EXDATE` removes the instance it names

#### Scenario: An end written before its start
- GIVEN `DTSTART:20260706T090000Z`, `DTEND:20260706T083000Z` and a daily rule
- WHEN the series is walked
- THEN each occurrence runs from 08:30Z to 09:00Z, its identity still 09:00Z

#### Scenario: A tail made longer
- GIVEN a series lasting two hours and a `RANGE=THISANDFUTURE` override moving one instance three hours earlier and making it last seven
- WHEN the series is walked
- THEN every later instance starts three hours earlier and lasts seven hours

### Requirement: The highest SEQUENCE is the revision

Of the components of one `UID` with no `RECURRENCE-ID`, the one with the highest `SEQUENCE` (RFC 5545 3.8.7.4) SHALL be the series, the last listed of equals; of the overrides naming one instance, the highest `SEQUENCE` SHALL win, the first listed of equals; a missing `SEQUENCE` SHALL count as 0. `IcalRecurSet::of_uid_in`, `IcalRecurTimeline::of_uid` and `IcalAlarms::of_uid` SHALL all read them so.

An override carrying an `RRULE`, with a lower `SEQUENCE` than the series, and naming an instance the series does not generate SHALL be dropped: it is a former series a reschedule left behind. Every other override naming no generated instance SHALL still stand, as above.

#### Scenario: A former series left behind
- GIVEN a series at `SEQUENCE:2` whose `UNTIL` stops on 20 July, and a component at `SEQUENCE:1` carrying an `RRULE` and a `RECURRENCE-ID` of 29 July
- WHEN the series is walked
- THEN 29 July is not an occurrence

### Requirement: A zone the calendar omits resolves from the database, opt-in

Behind the `tzdb` feature, `tzdb::zone` SHALL build the `IcalTz` an IANA name stands for from every transition the database states up to the end of a given year, exact over the whole history to that year, and usable wherever a zone read from a `VTIMEZONE` is. A Windows time zone name (`Pacific Standard Time`) SHALL read as the IANA zone CLDR maps it to for territory 001, the zone keeping the name it was asked by; `tzdb::is_known` and `tzdb::vtimezone` stay IANA only. `tzdb::zones` SHALL list a calendar's own zones (`IcalTz::of_components`) followed by a database zone for every `TZID` its components name and no `VTIMEZONE` defines, so a reader taking the first zone of a name resolves through the calendar's own `VTIMEZONE`, else the database, else as floating. A `VTIMEZONE` the calendar carries SHALL win over the database over the span it is valid for, from its earliest observance on (RFC 7808 7.1); before that, a name the database knows SHALL read through the database's own transitions, since a producer may truncate the history it does not need. The span SHALL end at its `TZUNTIL` (RFC 7808 7.1), or, when no observance recurs without end, after its latest onset if its last offset matches the database there (RFC 5545 3.6.5 wants every instance covered); past it a known name SHALL read through the database. A definition disagreeing there is the sender's own and keeps its last offset. Without the feature, or for a name the database does not know, the time SHALL read as it does without a database.

`tzdb::zones_within` SHALL list the same zones within a number of steps ([recurrence](./recurrence.md)), a zone read from the database costing at least a thousand: a component may name as many as it has lines, and every spelling of a name is another.

#### Scenario: An event naming a zone it does not carry
- GIVEN `DTSTART;TZID=Europe/Paris:20260706T090000` and no `VTIMEZONE` in the calendar
- WHEN its occurrences are walked through `tzdb::zones`
- THEN the occurrence starts at 07:00Z, as it would with the Paris `VTIMEZONE`

#### Scenario: The sender's own definition
- GIVEN a calendar whose `VTIMEZONE` for `Europe/Paris` states +0300 all year
- WHEN its occurrences are walked through `tzdb::zones`
- THEN 09:00 in that zone is 06:00Z, the database notwithstanding

#### Scenario: A zone whose rules changed
- GIVEN `tzdb::zone("America/New_York", 2026)`
- WHEN noon on 20 March 2006 and on 20 March 2007 are resolved
- THEN the first is standard time and the second daylight time, the rule having moved in 2007

#### Scenario: A VTIMEZONE truncated to recent years
- GIVEN a `VTIMEZONE` for `Europe/Berlin` whose earliest observance is 28 October 2018, and an event at 14:00 Berlin time on 3 December 2016
- WHEN it is walked through `tzdb::zones`
- THEN it starts at 13:00Z, winter time as the database states it, not at the summer offset the first observance came from

#### Scenario: A VTIMEZONE truncated to recent years, read later
- GIVEN a `VTIMEZONE` for `Europe/Berlin` whose observances are dated only and end with the onset of 31 March 2019, and an event at 14:00 Berlin time on 4 December 2023
- WHEN it is walked through `tzdb::zones`
- THEN it starts at 13:00Z, winter time as the database states it, not at the +0200 the last observance came to

#### Scenario: A definition that states its end
- GIVEN a `VTIMEZONE` for `Europe/Berlin` with `TZUNTIL:20200101T000000Z` and a yearly `RRULE` per observance
- WHEN a time in 2024 is walked through `tzdb::zones`
- THEN it reads through the database

#### Scenario: A Windows zone name
- GIVEN `DTSTART;TZID=Pacific Standard Time:20230105T100000` and no `VTIMEZONE` of that name
- WHEN it is walked through `tzdb::zones`
- THEN it starts at 18:00Z, as America/Los_Angeles

## REMOVED Requirements
