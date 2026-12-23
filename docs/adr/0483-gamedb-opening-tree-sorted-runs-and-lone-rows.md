# 0483. An import builds the opening tree in bounded memory from sorted runs, and stores a move one game played as that game's id

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The opening tree counts the games that played each move from each position, keyed by the
position's Zobrist key and the packed move, up to `index_depth` plies of each game. An import may
read millions of games, far more rows than memory can hold at once, and SQLite inserts fastest
when it receives rows in the order its B-tree stores them. A hash table that grows holds its old
table beside the new one while it copies, and a sorted copy of the rows in memory would double
what they take. Most moves deep in the tree are played by one game only, and a full `tree` row
for each repeats what that game's own row already says.

A row's best game is the game with the highest average rating through the move; of games rated
alike, the first (the lowest id), whatever order they were counted in. Its latest game is the
one with the latest date (`YYYYMMDD`). An unrated game counts as rating 0, which never beats an
empty row's 0, so a row that started empty would never take an unrated game as its best game.

## Decision
- **Bounded memory.** `TreeBuilder` adds rows to a map made at its full `capacity` at once.
  When the map holds `capacity` rows they are written out as one run file, sorted by reference
  rather than copied (`TreeBuilder::sorted`), and the map is cleared keeping its size for the next
  run. Run files go in a private directory inside the databases folder, on the same disk as the
  database (`Runs::new`, with a prefix of the builder's own), removed with the builder, so a failed
  or abandoned import leaves none; the caller gives the error that says what failed when the disk
  does.
- **Merged in key order.** At the end, the remaining rows are spilled too, the map's memory is
  given back, and every run is merged in key order, rows of the same position and move from
  different runs added together. The heap orders records by key alone: their counts compare equal
  (`Unordered`).
- **Rows start as their first game.** A row starts as its first game's `Stats`, never as an empty
  row, so an unrated first game can still be the best game.
- **`lone` and `tree` rows.** A move only one game played is written as that game's id in `lone`;
  every other move as a full `tree` row (`insert`). A `lone` row is read back from its game's row
  in `games` (`game_stats`, `lone_stats`), so a game that counts in no result must never be added.
  Adding an import to an existing database sums into the `tree` rows already there; a `lone` row
  a second game plays becomes a `tree` row. The caller holds the transaction, in a new file too
  (`finish_import`): without one every row is its own, which took half of a new database's import.
  A debug build refuses to write either index outside one.

## Consequences
Memory stays at one map of `capacity` rows whatever the import's size, at the cost of writing and
reading every row once more through the run files. A change to what a game counts (`Stats::of`)
must keep `lone_stats` reading a game back to the same `Stats`, or `lone` rows and the import
disagree. The SQL that adds to an existing `tree` row must keep the same tie rules as
`Stats::add`: an equal rating keeps the earlier best game, an equal date takes the later one.
`Unordered` must keep comparing equal, or the merge would order by counts and split one position.

## Where
- `crates/kchess-core-gamedb/src/gamedb/tree.rs`: `Stats`, `Stats::add`, `TreeBuilder`, `TreeBuilder::new`, `TreeBuilder::add`, `TreeBuilder::sorted`, `TreeBuilder::spill`, `TreeBuilder::merged`, `TreeBuilder::write`, `insert`, `game_stats`, `lone_stats`, `Unordered`, `moves`
- `crates/kchess-core-gamedb/src/gamedb/runs.rs`: `Runs`
- `crates/kchess-core-gamedb/src/gamedb/schema.rs`: `MIGRATIONS`
