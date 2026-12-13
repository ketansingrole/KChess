# 0924. Background work is admitted within a share of each resource

Status: Accepted. 2026-12-13.

## Context
The engine scheduler (`kchess-core-engine/src/engine/scheduler.rs`) already gives a computer
move priority over analysis and reviews and stops a lower-priority search for it. Nothing
did the same for work outside the engines: an import or a download took what it could, and
with few cores a computer move competed with it for the processor.

## Decision
- `kchess_core_base::admission::Admission` admits work per resource (CPU, network, disk) and
  class (interactive, background). Each resource has a number of slots and a share reserved
  for interactive work; background work never holds more than the rest, and on a single slot
  it may still hold that slot.
- Waiting interactive work goes first. Background work that has waited longer than its
  patience (thirty seconds) goes before newer interactive work for the next background slot,
  so its wait is bounded; it still never takes the reserved share.
- `hold_back` keeps waiting background work queued, for a power or usage policy, and
  releases it once allowed. Work already admitted keeps running.
- A permit is given back when it is dropped, including when its work stops early; a wait
  that is cancelled leaves the queue. A job (ADR 0923) stays queued until admitted, and a
  cancel while it waits ends it as cancelled without running it.
- Waits, runs and admissions are counted per resource and class (`measured`).
- The engine scheduler keeps its own priorities and battery policy; engine work does not go
  through admission. Admission and the scheduler are never both waited on by one piece of
  work, so they cannot wait on each other in opposite orders.
- With `n` cores the CPU has `n - 1` slots (at least one), half of them reserved.

## Consequences
- The tablebase download waits for a network slot. The other kinds join as they become jobs.
- Nothing is held back yet; the battery policy still applies only to engines.
