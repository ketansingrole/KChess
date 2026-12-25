# 0451. Offline puzzles are picked at random in Rust over seeks of the rating index, never by SQL `RANDOM()`, `COUNT`, `OFFSET` or a sort

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The offline puzzle database holds a sample of Lichess's puzzle file, indexed only by rating
(`idx_puzzles_rating`). Ordering by SQL `RANDOM()`, counting a range, walking it with `OFFSET` or
sorting it all leave that index and scan the table. A theme is a whole token of a row's themes or
opening keys, but `LIKE` treats `_` as a wildcard and opening keys are full of underscores, and a
longer key may start with a shorter one (`Kings_Gambit_Accepted_Other`). Without a prefilter in
SQLite, a rare theme transferred 5,000 non-matching rows to be filtered in Rust. The sample is
thin at the ends of the rating scale.

## Decision
- The caller supplies the randomness as `random`, a function returning values in `[0, 1)`: the
  puzzle service a real one (`random`), tests a seeded one (`seeded`). No SQL `RANDOM()` is used,
  so the indexed plans stay the same.
- `query_puzzles` reads only the `rowid`s of the whole rating range, which `idx_puzzles_rating`
  covers, draws from them at random in Rust without repeats (`take_random`), and reads the drawn
  rows one by one until `count` match. Until 2026-12-25 it read at most 5,000 full rows
  (`CANDIDATE_CAP`) in rating order and picked among those, so a range holding more only ever gave
  its easiest puzzles. A random starting rating is no substitute: many puzzles share a rating.
- A theme is prefiltered in SQLite, on each drawn row, by matching the space-padded `ANGLES` with
  `LIKE`; `has_theme` then decides exact whole tokens. A theme with fewer than `count` matches
  reads every row of the range once and returns them all.
- The draw runs in one read transaction: the rows come from the snapshot the `rowid`s came from,
  and thousands of draws for a rare theme do not each take and release the database's lock.
- `pick_window` picks a ladder step from one rating window: a random pivot splits it into two
  index-range scans of at most 8 rows each. `query_ladder` widens the window (30, 80, 200, then
  500 points) until it finds a puzzle the ladder has not used yet.

## Consequences
The `rowid`s of the whole range are held in memory while drawing: 8 bytes a puzzle, so
under 1 MB for each 100,000 puzzles.

A query added here must keep to seeks on `rating` or `rowid`: no `ORDER BY`, `COUNT`, `OFFSET` or
`RANDOM()`. `has_theme` must stay the authority on theme matches, since `LIKE` over-matches.

## Where
- `crates/kchess-core/src/puzzles/queries.rs`: `query_puzzles`, `query_ladder`, `pick_window`, `take_random`, `has_theme`, `ANGLES`
- `crates/kchess-core/src/puzzles/mod.rs`: `random`
