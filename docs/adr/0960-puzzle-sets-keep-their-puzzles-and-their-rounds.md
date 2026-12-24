# 0960. A puzzle set keeps its own puzzles, and its rounds stay out of puzzle progress

Status: Accepted, 2026-12-24.

## Context
The Woodpecker method solves one fixed set of puzzles again and again, faster each round. The
puzzle database is downloaded, replaced and deleted on its own, and its queries draw at random.

## Decision
- **A set stores its puzzles whole** in the profile, in the order drawn, so every round is the same
  one and a set outlives the database it came from.
- **The core decides the place.** The round and place follow from the saved answers, and only the
  answer to the current place is kept, so a result resent after a lost connection counts once
  (0925). A set is made under an id the caller chose, for the same reason.
- **Time runs from the position shown to the first result**, stops while the page is not shown, and
  is cut at ten minutes a puzzle, so a walk away does not decide a round.
- **Rounds are not puzzle attempts.** They are repeats, so they change no schedule, streak or history.

## Consequences
A set of 300 puzzles adds well under a megabyte to the profile. Ten puzzles is the fewest a set may
have. Looking at the solution or taking a hint counts as not solved.

## Where
- `crates/kchess-core-store/src/store/puzzle_sets.rs`
- `crates/kchess-contracts/src/types/puzzles.rs`: `PuzzleSet::round`, `PuzzleSet::place`
- `crates/kchess-page-puzzles/src/sets.rs`: `Stopwatch`, `LONGEST`
