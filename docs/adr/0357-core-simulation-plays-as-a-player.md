# 0357. The core's seeded simulations play as a person would, on what the core reports

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The seeded simulations run the real core against the in-memory Lichess (`lichess_sim`) on the
paused clock, on a network each seed makes slow, lossy or both. Each seed is a different
interleaving of answers, Bob's moves, split lines, dropped and silent streams, and lost, failed
and throttled moves; a run takes a few milliseconds. `SEED=<n>` replays one run and
`ITERATIONS=<n>` tries more (ADR 0064); `SIM_TRACE=1` prints what each run did. They only prove
what a player meets if the player acts on what the core reports, never on what the simulation
knows, and if the checks hold the core to what Lichess and the app actually do:

- The app's online game (`kchess_domain::online_game`) ends a game on the event stream's
  `gameFinish`, even before the game's own stream says so.
- In an arena the next pairing takes the board as soon as it starts, and the game before it
  shows no more.
- The board may lag a game already over, so only Lichess's games say whether a real-time game is
  on. A game is over for good once it is, so one still on after the core answered was on
  throughout.
- Lichess says no game is on only once the game is over, or brings another game once it is; a
  correspondence game is not resumed but opened from the account's games.
- A player cannot tell a lost answer from a move that never arrived.

## Decision
The player reads the board from the core's `online:event`s (`board`, `replaced`). It moves when
that board says it is white's turn, sometimes with a double click (one try of two calls), tries
again only after a failed try on a board that still shows the same position a while later, and
waits for the board after one that succeeded. Now and then it leaves the game and resumes it,
asking again while Lichess is unavailable, as the app's button would (`resume`); a game that ends
while it is away is one the board never heard of. Help must stay locked while any real-time game
is on, the player away or not, and come back once none is (`assert_help_locked`,
`assert_help_returns`). Once a game is over (`check_live`): the board comes to show the whole
game, its last move too, unless the player had left or the next game took the board first; each
move went to Lichess at most once a try, neither a lost or failed answer nor a double click
sending it again; and a move Lichess refused was a later try whose first was played, never a copy
the core sent of a single try, except for a move Alice's phone played first in a correspondence
game.

## Consequences
A new simulation must drive the core only through what the core reports and count tries as the
player makes them, or `check_live`'s at-most-once check proves nothing. A change to how the app
reads a game's end or an arena's next pairing must change `board` and `replaced` with it.

## Where
- `crates/kchess-core/tests/core/simulation/mod.rs`: module
- `crates/kchess-core/tests/core/simulation/mod.rs`: `board`
- `crates/kchess-core/tests/core/simulation/mod.rs`: `replaced`
- `crates/kchess-core/tests/core/simulation/mod.rs`: `assert_help_locked`
- `crates/kchess-core/tests/core/simulation/mod.rs`: `Live`
- `crates/kchess-core/tests/core/simulation/mod.rs`: `resume`
- `crates/kchess-core/tests/core/simulation/mod.rs`: `play_live`
- `crates/kchess-core/tests/core/simulation/mod.rs`: `check_live`
- `crates/kchess-domain/src/online_game/events.rs`
