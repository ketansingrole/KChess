# 0651. The engine budget is one lease at a time, and a higher priority takes it at once

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The computer's move, the analysis board and a game review all search with a local engine on the
same machine and share one engine budget of threads, which yields on battery power.

## Decision
- **One lease.** A `Scheduler` is an independent engine budget: a core owns one and tests make
  their own. A search runs only while it holds that budget's one `Lease`; `Scheduler::with_lease`
  holds it as a guard owned by the future, so it is released on success, failure, cancellation
  and panic alike, and dropping it grants the next waiter.
- **Priority.** `Priority` orders `Review` below `Analysis` below `Computer`. When a higher
  priority asks (`Scheduler::acquire`), the active lease's cancellation token is cancelled at
  once, which stops its search; waiters are granted highest priority first. Cancelling a
  waiter's token while it waits removes it from the queue (`Queued`) and answers
  `search_cancelled()`.
- **Threads.** The budget is one short of the logical CPUs, within 1..=4 (`default_budget`).
  On battery power a search gets at most two threads (`Scheduler::search_threads`); the battery reading never makes a lease wait (ADR 0484).
- **Two engines on one position** search under one analysis lease and share its threads: the second
  engine gets half, at least one, and the first the rest (`shared_threads`). When only one of them
  opens, it gets them all, and the other's failure is reported at once.
- **Granting.** `Shared::pump` never holds the lock while it sends a lease. A waiter that left
  before its grant arrived gets nothing: its slot is freed (`State::end_active`) and the next
  waiter is tried.

## Consequences
A new engine search must run inside `Scheduler::with_lease` with its own cancellation token, and
must stop when that token is cancelled, or a higher priority waits on it. A search on a lower
priority can be stopped at any moment and must be able to start again. Raising the cap of four
threads or the two on battery changes every search's speed and the machine's load.

## Where
- `crates/kchess-core-engine/src/engine/scheduler.rs`: `Scheduler`, `Priority`, `Lease`, `Queued`, `Shared::pump`, `State::end_active`, `default_budget`, `Scheduler::acquire`, `Scheduler::with_lease`, `Scheduler::search_threads`
- `crates/kchess-core-engine/src/engine/analysis.rs`: `shared_threads`
- `crates/kchess-core-engine/src/engine/mod.rs`: `EngineContext::lease` (every engine service
  takes the budget through it: it waits at its `priority`, then runs `work` under
  `Scheduler::with_lease`, and a higher priority cancels its `token`, which stops the search)
