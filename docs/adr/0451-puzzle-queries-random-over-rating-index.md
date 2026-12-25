# 0451. Offline puzzles are picked at random in Rust over seeks of the rating index, never by SQL `RANDOM()`, `COUNT`, `OFFSET` or a sort

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The offline puzzle database holds a sample of Lichess's puzzle file, up to 1,800 puzzles for each 50
rating points and more for rare themes, indexed only by rating (`idx_puzzles_rating`). Ordering by
SQL `RANDOM()`, counting a range, walking it with `OFFSET` or sorting it all read every row whole. A
theme is a whole token of a row's themes or opening keys, but `LIKE` treats `_` as a wildcard and
opening keys are full of underscores, and a longer key may start with a shorter one
(`Kings_Gambit_Accepted_Other`). The sample is thin at the ends of the rating scale.

## Decision
- The caller supplies the randomness as `random`, a function returning values in `[0, 1)`: the
  puzzle service a real one (`random`), tests a seeded one (`seeded`). No SQL `RANDOM()` is used,
  so the indexed plans stay the same.
- `query_puzzles` reads the row number of every puzzle in the rating range (`IN_RANGE`) straight off
  the index, draws `count` of them in Rust (`take_random`, a partial Fisher-Yates) and reads only
  those rows. The index lists the lowest ratings first, so a read cut short by a `LIMIT` would draw
  from the bottom of the range only.
- A theme is matched in the same read as a whole token: `instr` over the space-padded `ANGLES`,
  which has no wildcards and minds case.
- `pick_window` picks a ladder step the same way, from one rating window with a random pivot.
  `query_ladder` widens the window (30, 80, 200, then 500 points) until it finds a puzzle the
  ladder has not used yet.

## Consequences
A query added here must keep to index seeks on `rating`: no `ORDER BY`, `COUNT`, `OFFSET` or
`RANDOM()`, and no `LIMIT` that decides which ratings are drawn from. A theme over the whole scale
reads the themes of every row once.

## Where
- `crates/kchess-core/src/puzzles/queries.rs`: `query_puzzles`, `query_ladder`, `pick_window`, `take_random`, `IN_RANGE`, `ANGLES`
- `crates/kchess-core/src/puzzles/mod.rs`: `random`
