# 0914. A session owner revokes intake before it cancels, and closes once

Status: Withdrawn on 2026-12-25. Accepted on 2026-12-13.

No session ever ran on this owner: the pages drive their controllers directly (ADR 0916), so the
code went, unused, with its tests. What follows is the design as it was accepted.

## Context
A game controller (ADR 0913) only decides. Something has to feed it inputs one at a time,
perform its effects in order, feed an effect's answer back, and end it cleanly when its window
or connection goes away. Without one owner, a late engine or provider answer could reach a
session that had already been closed, and two closes could release its resources twice.

## Decision
- `application::owner::Owner` owns one controller. Inputs arrive through a bounded queue:
  `send` waits for room and `offer` is refused with `Full`; both answer with the step's
  `Outcome`.
- One task steps inputs in arrival order. Effects are performed in issued order by one worker
  in the owner's task `Scope`; an effect may answer with one input, which is stepped next.
- `close` moves `Active` to `Closing` to `Closed`. It first takes the intake away, so new input
  is refused, then cancels and awaits the owner's child work, answers every input still
  waiting with `Closed`, and releases the controller. Input or answers that arrive while closing
  are never stepped.
- A second `close` waits for the first to finish; the controller is released exactly once. An
  owner dropped without `close` stops its task and releases the controller too.
- Each owner has its own scope: closing one leaves every other owner's work running. Shared
  profile jobs are not owned by a session.

## Consequences
A late completion cannot revive a closed session. A stalled session holds at most its queue
capacity of input. Answers fed back from effects are not bounded by the queue, only by the
effects issued.

## Where
- Removed on 2026-12-25: it was the module `application::owner` of `kchess-core`.
