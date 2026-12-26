---
cairn: tasks
change: work-counted-in-steps
---

- [x] src/recur/expand.rs and src/recur/set.rs: every loop pays for what it does, a walk ends with its window
- [x] src/tz.rs and src/tzdb.rs: zones read once and held, their transitions paid for, `tzdb::zones_within`
- [x] src/recur/instant.rs: `of_uid_within`, `expand_within`, `first_within`
- [x] src/alarm.rs: `of_uid_within`, `firings_within`, `holders`, `timeline`, the alarms of the highest `SEQUENCE`
- [x] Tests in tests/recur_steps.rs and tests/alarm.rs
- [x] Same answers as before on random calendars, and the time a step takes measured
- [x] Fold into cairn/spec/recurrence.md, tz.md and alarm.md, log, CHANGELOG
