# 0564. The puzzle attempt log is append-only, outlives the puzzles, derives its totals on read, and is read through its indexes

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Every Practice, Downloaded and Rated attempt is kept in `puzzles.db`, which the puzzle service
alone writes (ADR 0359). Players keep that log across releases and across deleting and
downloading the puzzles again, so a later release must read a log an earlier one wrote. Totals and
the day streak could be kept as counters, but counters drift from the attempts they count. The
progress read runs after every recorded attempt, and the review schedule on every visit, so
neither can afford to read the whole log. SQLite uses no index for a filter such as
`?1 IS NULL OR day = ?1`.

## Decision
- `create_schema` only appends: the table, then each later column (`wrong_moves`, added when
  `pragma_table_info` does not list it, as `TEXT NOT NULL DEFAULT ''`, like ADR 0452) and each
  later index, all with `IF NOT EXISTS`, on every open. Nothing already created is rewritten.
- Deleting the downloaded puzzles (`clear_stored`) leaves `puzzle_attempts` alone.
- Totals and the day streak are derived from the log on every read (`totals`, `progress`); no
  counter is stored.
- `idx_puzzle_attempts_first` (`retry, day, outcome, found, tried`) covers the first-attempt
  totals and solved days, so `progress` reads them from that index alone and a day's totals
  read only that day. A day's totals and all totals are two queries (`DAY_TOTALS`, `ALL_TOTALS`)
  so each can use it. `idx_puzzle_attempts_outcome` and `idx_puzzle_attempts_puzzle` let
  `schedule` find the missed puzzles and their attempts without reading the whole log.
- Outcome and mode are stored as their wire words. `word_column` turns a word no build of KChess
  writes into an error, so `attempt_from` refuses such a row and `schedule` reads each
  attempt's outcome from it. `MISSED_PUZZLES` names the outcomes that are not a solve
  (`partial`, `missed`, `revealed`) rather than excluding `solved` and `hinted`.
- Wrong first tries are stored as space-separated `index:uci` words.

## Consequences
A schema change appends a column with a default or an index, and must stay harmless when run
again at every open; renaming or dropping a column loses players' history. A new
`PuzzleAttemptOutcome` must be added to `MISSED_PUZZLES` when it is not a solve, or its puzzles
never come back for review.
A new query over first attempts should keep to the columns of `idx_puzzle_attempts_first` and
avoid optional filters, or progress starts reading the whole log.

## Where
- `crates/kchess-core/src/puzzles/attempts.rs`: `create_schema`, `record`, `attempt_from`,
  `word_column`, `DAY_TOTALS`, `ALL_TOTALS`, `SOLVED_DAYS`, `MISSED_PUZZLES`, `totals`,
  `progress`, `schedule`
- `crates/kchess-core/src/puzzles/queries.rs`: `clear_stored`
