# 0088. The Lichess simulation draws each request's and each actor's luck from a generator of its own

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The simulated Lichess answers the real core on tokio's paused clock, and every run of a seed must
be the same run. But the core's blocking work (its credential store, its files) runs on real
threads, so two requests sent at one instant can reach the simulation in either order. With one
shared generator, whichever came first would take the other's draws, and a seed would not replay.
A request the core drops on its way, which may or may not happen at the instant another goes out,
must not shift anyone's draws either.

## Decision
Each request draws from a generator made from the seed, its method, its path, the instant on the
paused clock and how many requests with the same method and path were answered at that instant
(`World::request_rng`). Its latency is drawn uncounted as it arrives; the counted generator is
made only once it is answered, so a dropped request takes nobody's draws. Each thing Lichess does
later by itself (Bob's reply, Alice's phone, a pairing, a gallery) seeds a
generator of its own from the one that started it. An actor holds the world through `Turn`, which
swaps its generator into the world's for as long as it holds it; between turns the world's
generator is the test's own.

## Consequences
A new route or background actor must take its draws through `SimLichess::turn` with its own
generator, never from a generator another actor shares, or seeds stop replaying.

## Where
- `crates/kchess-core/tests/support/lichess_sim.rs`: module docs
- `crates/kchess-core/tests/support/lichess_sim.rs`: `World::request_rng`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `SimLichess::turn`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `Turn`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `World::rng`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `<SimLichess as Transport>::execute`
