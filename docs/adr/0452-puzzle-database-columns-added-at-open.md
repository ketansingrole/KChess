# 0452. A column added to `puzzles.db` is added at open when missing, and stays empty until the next download

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
`puzzles.db` holds a sample of Lichess's puzzle file. Later releases keep more of each puzzle:
its opening keys (Lichess's `OpeningTags`) and the Lichess game it comes from. A database
downloaded by an earlier release lacks those columns, and only a new download can fill them.

## Decision
`create_schema` creates the tables and then, on every open, adds each later column when
`pragma_table_info` does not list it, as `TEXT NOT NULL DEFAULT ''`. New columns are only ever
appended this way. Puzzles imported before a column existed read it as empty: `DbPuzzle::openings`
and `DbPuzzle::game_id` are empty strings, and a puzzle with no game has `Puzzle::game_id` `None`.

## Consequences
Every later column needs an empty default, and code reading it must treat empty as unknown until
the player downloads the database again. Adding a column twice must stay harmless, since the check
runs at every open.

## Where
- `crates/kchess-core/src/puzzles/queries.rs`: `create_schema`, `puzzle_from_db`
- `crates/kchess-core/src/puzzles/mod.rs`: `add_missing_column`
- `crates/kchess-domain/src/puzzle.rs`: `DbPuzzle`
