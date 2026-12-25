# 0924. Background work is admitted within a share of each resource

Status: Accepted. 2026-12-13.

## Context
The engine scheduler (`kchess-core-engine/src/engine/scheduler.rs`) already gives a computer
move priority over analysis and reviews and stops a lower-priority search for it. Nothing
did the same for work outside the engines: an import or a download took what it could, and
with few cores a computer move competed with it for the processor.

## Decision
- `kchess_core_base::admission::Admission` gives background work a number of slots per resource,
  first come, first served: one for the disk, three for the network, and for the CPU half of the
  cores left beside the first, rounded down but at least one. The rest stays free for a computer
  move and for what the player asks for, which never waits here.
- A slot is given back when its permit is dropped, including when its work stops early; a wait
  that is cancelled leaves the queue. A job (ADR 0923) stays queued until admitted, and a
  cancel while it waits ends it as cancelled without running it.
- The engine scheduler keeps its own priorities and battery policy; engine work does not go
  through admission. Admission and the scheduler are never both waited on by one piece of
  work, so they cannot wait on each other in opposite orders.

## Consequences
- Downloads, imports and account syncs wait for a slot. Reviews wait for the engine scheduler.
- The battery policy applies only to engines.

## History
Until 2026-12-25 admission also had an interactive class with a reserved share, a patience after
which background work overtook it, `hold_back` for a power policy, and counters of waits and runs.
Every job was admitted as background work and nothing called the rest, so only the background
share remained, with the same limits.
