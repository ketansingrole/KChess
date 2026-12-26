# 0137. A game database import leaves the database as it was when it fails or is cancelled

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
An import can run for minutes over millions of games, and KChess can be stopped, the import cancelled or the disk filled at any point. A search that saw half an import, or an opening tree counting games that were later undone, would report figures no file holds.

## Decision
- A new database is written to a `.partial` file with no journal (`schema::create`) and renamed into place only once it is complete, so a failure or a cancel leaves no database behind.
- Games added to an existing database are committed in batches under their import's id and stay invisible to searches until the import is marked finished (`search::visible`). The opening tree rows and the position index are written only in the final transaction (`finish_import`), so a failure deletes the import's games (`undo`) and the tree is untouched.
- A database rebuilt in place (`Target::Replace`) drops its earlier games, their tree rows, their position index and the names only they had in that same final transaction: a search sees the old games or the new ones, never a mix.
- An import that never finished leaves games no search sees. The next import or edit of that database deletes them before it begins (`begin_import`), because the next import to finish would otherwise make them visible. A failed undo is reported beside the import's own error (`undone`) and cleaned up next time. Removing games (`edit::remove`) deletes an unfinished import's games and its `imports` row first too, inside its own transaction, since those games were never seen by the search that chose what to remove.
- An import reads only a regular file outside the profile (`Source::chosen`), so a chosen path can never import the profile's own files.

A new file needs no journal because nothing reads it until it is renamed into place and a
failure throws it away; `finish` builds its indexes, runs `ANALYZE` and turns its journal to WAL,
as every reader expects.

Games are read on one thread, turned into rows and index entries on every core
(`prepare::games`, sized by ADR 0021), and written on the import's own thread in the file's order,
so the file is the same whatever the core count. The queues between them hold a few batches of
`BATCH_GAMES` games or `BATCH_BYTES`, so memory does not grow with the file, and an error or a
cancel while writing ends the reading.

The import's argument is the chosen file's path, never its text, as the file may be gigabytes: the
contract checks only that the path is absolute, at most 4,096 bytes, without NUL and ends in
`.pgn`, `.pgn.zst`, `.pgn.bz2`, `.zip` or `.7z` (`PgnFilePath`); the core opens it itself and
checks there that it is a readable regular file outside the profile (`Source::chosen`).

## Consequences
A change to the import must keep every write before `finish_import` invisible, and the tree and position index written only in that final transaction. Leftover unfinished imports cost a delete at the start of the next import. That delete can read the whole games table, so `begin_import` first asks, in the same transaction, whether an import never finished, and skips the delete when none did: saving one game to a large database does not wait for it.

## Where
- `crates/kchess-core-gamedb/src/gamedb/import.rs`: `run`, `read_into`, `begin_import`, `finish_import`, `undone`, `undo`, `Source::chosen`
- `crates/kchess-core-gamedb/src/gamedb/prepare.rs`: `games`
- `crates/kchess-core-gamedb/src/gamedb/schema.rs`: `create`, `finish`
- `crates/kchess-core-gamedb/src/gamedb/search.rs`: `visible`
- `crates/kchess-core-gamedb/src/gamedb/mod.rs`: `Inner::new_target`, `Inner::run_import`, `Inner::sweep`
- `crates/kchess-contracts/src/check/gamedb.rs`: `PgnFilePath`
- `crates/kchess-core-gamedb/src/gamedb/edit.rs`: `remove`
