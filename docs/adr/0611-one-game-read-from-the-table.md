# 0611. A game or a position is looked up by its key without planning the read again

Status: Accepted. Recorded from code comments, 2026-12-12. Extended to every read by key, 2026-12-26.

## Context
Opening a game, a lookup's best game and a report's games read one game's row by its id, through a
cached prepared statement. The `games_replay` index starts with the id, so SQLite could read the
row through it. SQLite weighed that index by the id it was given, from the database's statistics
(an import ends with `ANALYZE`, and the bundled SQLite keeps samples of each index's values, its
STAT4), so the statement was prepared again for each game it read.

Such a statement is prepared again even when it is cached, and even when the value is the same.
An export of 100,000 games spent about half its time preparing one statement again for each game.
It happens where a bound value is compared with a column of an index that has samples and SQLite
does not already know that one row answers: a read that joins another table, a range of ids, or the
first column of a longer key, such as a position's moves in `tree`. A read or a write of one table by
its whole key (`WHERE id = ?1`, `WHERE key = ?1 AND mv = ?2`) is spared.

A value is worth planning for where it says how many rows match, as in a search's rating, year or
name. The id of a game or the key of a position says nothing: there is one way to read it.

## Decision
- A statement that reads one game, one run of ids or one position after another by its key is
  prepared with `keyed::prepare`. It writes each `?1` as `+?1`: SQLite looks up a sampled value only
  for a bare parameter, so the plan no longer depends on the value and the cached statement is
  prepared once. The index is still used, since the sign is on the value and not on the column.
- The statement stays plain SQL where it is written and the sign is added in that one place: a lone
  `+` beside a parameter reads as a slip and would be tidied away.
- The statement that reads one game's row for a list (`search::one_game`) names the table
  `NOT INDEXED` instead, which has the same effect for every id but 1: SQLite plans a join again
  when a value changes to or from 0 or 1, so the test starts at game 2.
- A search, a count or a page (`search::filters`, `explore`) is never prepared this way: its plan
  should follow the values. For the same reason a connection does not turn on SQLite's planner
  stability guarantee (`SQLITE_DBCONFIG_ENABLE_QPSG`), which would hold for every statement on it.

## Consequences
A new read by key that runs once for each game or position goes through `keyed::prepare` and is
added to the test in `keyed.rs`, which fails when reading one more game or position makes SQLite
compile anything. `keyed::prepare` rewrites every `?` in the text, so a statement given to it holds
no `?` inside a quoted string.

## Where
- `crates/kchess-core-gamedb/src/gamedb/keyed.rs`: `prepare`
- `crates/kchess-core-gamedb/src/gamedb/search.rs`: `one_game`, `stored`, `filters`
- `crates/kchess-core-gamedb/src/gamedb/scan.rs`: `looked`
- `crates/kchess-core-gamedb/src/gamedb/tree.rs`: `moves`
- `crates/kchess-core-gamedb/src/gamedb/lone.rs`: `unpacked_moves`
- `crates/kchess-core-gamedb/src/gamedb/explore.rs`
- `crates/kchess-core-gamedb/src/gamedb/opening.rs`
- `crates/kchess-core-gamedb/src/gamedb/report.rs`
- `crates/kchess-core-gamedb/src/gamedb/schema.rs`: `games_replay`, `finish`
