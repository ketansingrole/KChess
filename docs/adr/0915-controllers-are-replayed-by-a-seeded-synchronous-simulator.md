# 0915. Controllers are replayed by a seeded, synchronous simulator

Status: Accepted. 2026-12-13.

## Context
The Lichess simulator in `crates/kchess-core/tests/support/lichess_sim.rs` replays the network
under seeded faults, but it drives the whole core through tokio, so an ordering it finds cannot
always be replayed, and it has no notion of several clients or of a controller's effects. Game
controllers (ADR 0913) need a harness that two logical clients can drive, with late and lost
answers, without wall-clock sleeps.

## Decision
- `kchess_games::sim` (feature `test-support`) steps one controller synchronously. All
  randomness comes from one seeded generator drawn in a fixed order, and the clock is a
  millisecond count that moves only when the simulation steps.
- Each step picks a client, lets it choose an input from the board it last saw, steps the
  controller and records the input, the verdict, the revision, the effect ids and a digest of
  the state. Other clients catch up with the new revision at random, so their boards lag.
- A world's `answer` scripts what an effect answers (an engine's best move, a provider's
  reply); answers are delivered as inputs on a later step. Faults make answers late or lose
  them at a chosen rate; `delay_next_answer` and `lose_next_answer` inject one deliberately;
  `hold` and `release` are delivery barriers.
- The journal is the record: replaying a seed must give the same journal, entry for entry.

## Consequences
Concurrency inside the owner (ADR 0914) is tested by the owner's own tests; the simulator tests
decisions and their order. A failure found by a seed is reproduced by running that seed again.

## Where
- `crates/kchess-games/src/sim.rs`
- `crates/kchess-games/src/sim/tests.rs`
