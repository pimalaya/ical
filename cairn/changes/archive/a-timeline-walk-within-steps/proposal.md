---
cairn: change
id: a-timeline-walk-within-steps
status: landed
created: 2026-12-26
---

# A timeline's walk within a number of steps

## Why

The index of a pimdir store keeps the first 10,000 occurrences of an item. `IcalRecurTimeline::expand_within` lists the whole window before answering, up to ten million of them, and the lazy walk counted its steps out of a consumer's reach: [a-lazy-walk-within-steps](../a-lazy-walk-within-steps/proposal.md) opened those of a rule and of a set alone.

## What

- `next_within` is public on the walk of a timeline too.
