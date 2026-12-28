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
- **Older files read as they are, and upgraded behind the reads.** Opening a read lane also begins
  the file's upgrade (`Upgrades::begin`), which no read waits for: every read answers from every
  earlier format, as it always had to for a file that cannot be upgraded. Sorting by the most
  exciting games orders by rating until the scores are there. A finished upgrade emits
  `profile:changed` for the game databases, so what is shown is read again. It used to run before
  the first read, so nothing was listed until every file was done (100,000 games: seconds; a slow
  disk: over ten).
- **One upgrade at a time, once a run.** Upgrades take turns (`Upgrades::one_at_a_time`), since each
  uses every core. One that failed by itself is logged and not tried again until the next start, or
  until something writes to the file. One that a write ended may begin again on the next read after
  the write is over (`Upgrade::may_begin_again`), so a write that failed before it opened the file
  leaves no file behind.
- **A write, a removal and quitting end an upgrade, not wait for it.** `Upgrades::end` interrupts
  the running statement, waits until the connection is closed and keeps another from beginning
  while the `Writer` it gave is held. Every writer calls it first (`GameDbService::claim`,
  `rename`, the "Your games" build), so as not to wait for a whole step. `schema::open_write` then
  does the steps that are left. Each step commits by itself, so what was done is kept and the next
  start goes on from there. Only the last step, giving the room back (`VACUUM`), is not
  interrupted: nothing would do it again.
- **A step takes the write lock before it reads.** The migrations, the position index
  (`deep::ensure`), the scores (`interest::ensure`) and the lone rows (`lone::pack`) each read what
  they derive, and whether it is still to do, in the `BEGIN IMMEDIATE` transaction that writes it.
  A writer that did not end the upgrade, such as another process, therefore cannot change games a
  step has already read: it waits the five seconds of the busy timeout, then fails with "KChess's
  data is in use". The index and the scores were once read before the lock, and a game deleted or
  added meanwhile left them wrong
  (`a_writer_that_never_ends_a_position_index_upgrade_leaves_no_wrong_index`).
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
  slot's lock with no import running, no rebuild of "Your games" under way, no upgrade begun and no
  writer holding one off, as a rename does (`Upgrades::hold_off_if_no_file_is_written`), so none
  starts meanwhile.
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
current is only read. An upgrade ends with a checkpoint, also one that was stopped or failed (a full
disk), since the open read lane keeps SQLite from clearing the log, which holds a copy of the whole
file after a `VACUUM`. A file that could not be upgraded may lack `meta.player`; `info`
reads it as NULL there (`player_column`).

## Consequences
A change to the read path must keep searches off the writer's connection, and must answer from
every earlier format, also while its upgrade commits step after step
(`every_earlier_format_answers_alike_all_through_its_upgrade`). A new writer should end the file's
upgrade first, or it may fail as busy, and a new step must read inside its own transaction. A new kind of
leftover file needs its prefix in `Inner::sweep`. Raising `TREE_ROWS` costs memory on every
import; `FEW_ROWS` must stay small for saves from the board. A new long read over database files
must hold a `StopOnDrop` and open its files with `open_stoppable`. A fallback id is unique only
in practice, never unguessable.

## Where
- `crates/kchess-core-gamedb/src/gamedb/mod.rs`: `Inner::reader`, `Inner::release`, `Inner::sweep`, `Importing`, `Reporter`, `REPORT_EVERY`, `TREE_ROWS`, `FEW_ROWS`, `COPY_PREFIX`, `StopOnDrop`, `open_references`, `open_stoppable`, `new_id`
- `crates/kchess-core-gamedb/src/gamedb/upgrades.rs`: `Upgrades`
- `crates/kchess-core-gamedb/src/gamedb/references.rs`
- `crates/kchess-core-gamedb/src/gamedb/editing.rs`
- `crates/kchess-core-gamedb/src/gamedb/schema.rs`: `open_read`, `open_write`, `upgrade`, `player_column`
- `crates/kchess-core-gamedb/src/gamedb/databases.rs`: `GameDbService::status`
- `crates/kchess-page-database/src/lichess.rs`: `LichessDialog`
- `crates/kchess-core-gamedb/src/gamedb/reading.rs`: `GameDbService::games`, `GameDbService::lookup`
