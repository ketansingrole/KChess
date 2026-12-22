# 0371. Each game database is its own SQLite file read through its own lane, and one import at a time writes

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The local game databases live in `databases/*.kdb` in the profile, and the game database
service alone owns them. Searches must go on while an import writes for minutes. An import's
opening tree is gathered in a hash table before it is written as run files: a table of 2^21
slots at 64 bytes a slot holds 7/8 of its slots (1,835,008 rows) without growing, some 130 MB,
while the few games saved from the board make some forty rows. Files written by an older
release lack what lookups and searches now read (the replay index, the words of its names). A
stopped run leaves partial files and run files behind. Lookups that a caller gives up on may be
in the middle of one long SQLite statement. A system can fail to give random bytes.

## Decision
- **One file, one read lane.** Each database is one SQLite file; removing a database removes its
  file. Searches read each file through its own read-only `Lane` (ADR [0213](0213-sqlite-lane.md)), made on first use
  (`Inner::reader`), so they go on while an import writes. A file is released (`Inner::release`)
  before it is replaced or removed.
- **Older files upgraded on open.** Opening a read lane first runs `schema::upgrade`; a file that
  cannot be upgraded is logged and still read, more slowly.
- **One import at a time.** One import or download (the broadcast games, `master`; a player's
  games, `player`) holds the `running` slot at a time. Its progress reaches every window as
  `gamedb:progress`, at most every `REPORT_EVERY` (250 ms) unless forced (`Reporter`); a
  broadcast download adds the earlier months' counts (`Reporter::earlier`) and names the month.
  When the run ends without saying how, as when its caller went away, dropping `Importing`
  cancels it and reports it cancelled. The Download Lichess games dialog's Download is disabled
  while a download or import holds the `running` slot (`LichessDialog`).
- **Memory.** An import holds `TREE_ROWS` tree rows before it writes a run file; games saved
  from the board hold `FEW_ROWS` (4,096), since the full table would take 130 MB for one game.
- **Leftovers swept only while nothing writes.** `Inner::sweep` removes the run files of the
  opening tree (`.tree-`) and of the position index (`.deep-`), the copies an edit writes before
  importing them (`COPY_PREFIX`) and `.partial` files, but only while it holds the `running`
  slot's lock with no import running and no rebuild of "Your games" under way, so none starts
  meanwhile.
- **Reads that can be given up.** A lookup's caller holds a `StopOnDrop`, so the replay it starts
  ends when the caller drops it. A read over several databases opens each with `open_stoppable`,
  which interrupts the running statement once the flag is raised, not only the loop between
  statements (`stop_when`); `open_references` leaves out a database being written for the first
  time, which has nothing to read yet. A page of games (`GameDbService::games`) holds a
  `StopOnDrop` as a lookup does, so a search its caller dropped (a newer one replaced it, a letter
  typed later) stops replaying games and counting matches for nobody and frees the file's lane.
- **Ids.** A new database's id is its folded name's letters, then three random bytes so names
  may repeat (`new_id`); without random bytes the clock's low bytes still tell two imports a
  second apart.
- **Tests.** A held `Reporter` blocks on cancellation inside `reading`, which runs on the
  import's own blocking thread, so waiting holds only the import.
- **An unreadable file is left out, never removed.** A database file that cannot be read is
  logged and left out of the list (`GameDbService::status`), so it does not hide the others; its
  file stays, since it is the person's and deleting it is theirs to ask (test
  `an_unreadable_database_does_not_hide_the_others`).

A file opened to add games to (`schema::open_write`) is migrated, its position index built
first, and its journal WAL so searches go on meanwhile; `schema::open_read` opens read-only so a
search can never change a file, and refuses one a newer release wrote. `schema::upgrade` reopens
a file for writing only when it is behind (an older schema or no position index); a file already
current is only read. A file that could not be upgraded may lack `meta.player`; `info` reads it
as NULL there (`player_column`).

## Consequences
A change to the read path must keep searches off the writer's connection. A new kind of
leftover file needs its prefix in `Inner::sweep`. Raising `TREE_ROWS` costs memory on every
import; `FEW_ROWS` must stay small for saves from the board. A new long read over database files
must hold a `StopOnDrop` and open its files with `open_stoppable`. A fallback id is unique only
in practice, never unguessable.

## Where
- `crates/kchess-core-gamedb/src/gamedb/mod.rs`: `Inner::reader`, `Inner::release`, `Inner::sweep`, `Importing`, `Reporter`, `REPORT_EVERY`, `TREE_ROWS`, `FEW_ROWS`, `COPY_PREFIX`, `StopOnDrop`, `open_references`, `open_stoppable`, `new_id`
- `crates/kchess-core-gamedb/src/gamedb/references.rs`
- `crates/kchess-core-gamedb/src/gamedb/editing.rs`
- `crates/kchess-core-gamedb/src/gamedb/schema.rs`: `open_read`, `open_write`, `upgrade`, `player_column`
- `crates/kchess-core-gamedb/src/gamedb/databases.rs`: `GameDbService::status`
- `crates/kchess-page-database/src/lichess.rs`: `LichessDialog`
- `crates/kchess-core-gamedb/src/gamedb/reading.rs`: `GameDbService::games`, `GameDbService::lookup`
