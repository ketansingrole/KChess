# 0333. Your games follows the player's games in the background, once they go quiet, writing only the games that changed

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
"Your games" (the database `own`, named `OWN_NAME`, whose id `OWN_ID` the explorer's choice of
database keeps) holds the player's own games kept in `kchess.db` (`store::own_games`): the
synced Lichess and Chess.com games and the finished games of Game history. Any store function
can change those games, and a sync writes them as a burst of pages. The usual change is one game
finished, and an account that holds its most games (5,000) loses its oldest for each new one.
Writing every game again for that took 10 to 14 s at 100,000 games. The game database service runs
one import at a time. Tests need to act while a rebuild is under way.

## Decision
- **Counted writes, then quiet.** Every write that changes the own games is counted
  (`Database::own_games_changes`). The keeper waits until no write has come for `QUIET` (two
  seconds), so a sync's burst of pages is followed once, after its last write, in the
  background. A pass reads every change counted before it starts. A search counts a game the
  player no longer has for those two seconds and the pass, or until a player's import that holds
  the slot ends.
- **Only what changed.** The database keeps a row for each source game (`own_sources`: account
  and id, or the played game's id, with its version and the ids of the stored games it gave). A
  pass reads the text of the games that differ and, in one transaction, removes those that changed
  or went (`edit::remove_within`, ADR 0106) and adds those that changed or came (`own_write::follow`). A search reads the old games or the new ones, never a mix, and a
  cancel or a crash leaves the file as it was. The table is in the own database alone: it is
  neither a migration of `kchess.db` nor of the other game databases.
- **Which games differ.** Every pass compares every game's version with the one in the file
  (`compared`), so a change that was written to `kchess.db` and never followed, by a crash or an
  earlier release, is found by the next pass. Having each connection name the games it changed
  would save that read (15 ms of 5,000 games, 370 ms of 100,000), but a name lost would leave the
  file wrong.
- **From every game.** A file without the table or with another `WRITTEN_AS` (an earlier
  release's, or one an earlier release wrote again), a damaged file, no file, or more than
  `MOST_CHANGED` changed games is written from every game (`own_write::write_afresh`): a new file
  the first time, in place after that. `WRITTEN_AS` is raised when the PGN the own games are
  written as, or what is stored of it, changes.
- **A mistake does not stay.** Before a pass commits, the games stored, the games its rows name
  and the count of the import must agree (`adds_up`); where they do not, the pass is undone and
  the file written from every game. So is a file last written that way more than
  `WRITTEN_AFRESH_EVERY_MS` (a week) ago, at the next pass, which bounds how long a fault
  that adds up, or a disk's, could last.
- **A new file is on the disk before it has its name.** It is written without a journal, so a
  power cut could leave a renamed file with parts missing. Later writes go through SQLite's log,
  where a cut loses the pass whole and the next start follows again.
- **Ids keep the order.** Games of the same day are listed by id, and the tree breaks ties by id,
  so the ids must run in the order of writing afresh. That writes them `ID_STEP` apart, with room
  after the synced games for new ones to come before the played games, and a new game takes an id
  between its neighbours'. Where none is left, as when a second
  account's sync puts five games between two of the first's, the database is written afresh. Ids are
  therefore neither a count of games nor next to each other: a search counts games by
  `schema::finished_games` and measures gaps between them by `search::ids_per_game`. The ids stay
  within 32 bits, which the indexes keep. A
  file written in place takes ids above the ones it had, and starts from the bottom again past
  `LAST_ID_TO_COUNT_ON_FROM`.
- **Short reads.** Texts are read `SOURCES_AT_ONCE` games at a time and versions
  `VERSIONS_AT_ONCE`, so other work on `kchess.db`'s one connection goes between them. A game
  that changes between two reads is found by the next pass.
- **No games, no database.** With no own games, or none that could be stored (a variant's,
  say), the file is removed rather than listed empty. Every change re-reads the list of
  databases in every window and forgets cached position searches.
- **Unwritable file.** A file this release cannot write (damaged, or from a newer KChess) is
  only a copy of the games: it is removed and written again from them.
- **One import at a time.** A pass waits for a player's import to end; an import that starts
  cancels the pass under way (held in `Own::build`), which runs again once the import ends.
- **Never written by hand.** The database is the games': it is never renamed, deleted or
  imported into (`refuse`). Removing the games (signing out, removing an account, deleting
  played games) is how it shrinks or goes.
- **Closing.** Closing the service ends the keeper and waits for it; a pass under way is
  cancelled and leaves the database as it was.
- **Memory.** Writing from every game holds `TREE_ROWS` (229,376) tree rows in memory, some
  15 MB, rather than an import's 130 MB; a larger tree spills to run files as an import's does.
  The games' text is never held whole: a few reads wait to be written. Their keys and versions
  are, some 150 bytes a game.
- **Tests.** `settle` looks at the games at once and answers when a pass begun after it has
  finished; `report` tells when a rebuild is under way, so a test can close or import during one.

When an import ends, dropping `Importing` wakes a rebuild of "Your games" waiting for it (`own.idle.notify_waiters`).
- **Counted by the connection.** The count lives in a temporary table (`own_games_changes`)
  that temporary triggers on `games` and `archived_games` keep, created per connection by
  `watch`, so every store function's write is counted without calling anything. Nothing of it
  is stored: the table and triggers live with the connection. `take_changes` reads and resets
  the count.
- **Only finished played games.** A game of Game history still being played changes with every
  move, so it is neither counted nor read until it ends (`FINISHED`). A body that is not JSON
  counts as unfinished rather than failing the write that stores it.
- **What a version covers.** It is a cheap read, not of the game's text: a synced game's times,
  status, result, players and ratings and the lengths of its PGN and moves, and a finished played
  game's save sequence. A game a sync saves again unchanged writes nothing.
- **Each game alone.** Each source's text is read as its own PGN, so a damaged one cannot take in
  the game after it, and one that gives no game keeps a row that says so.
- **One text, oldest first.** The synced games are read oldest first and the finished played
  games after them, oldest first too. A synced game stored without its PGN is written from its
  columns (players, result, date, ratings, moves).

## Consequences
A new writer of the own games needs nothing more: the count makes the keeper follow. A new
import path must take the import slot so it cancels a pass, and a new write to a database
must refuse `OWN_ID`, or `own_sources` would no longer tell what the file holds. A new column that
the games' text is written from belongs in a version (`LIGHT`). Removing a game reads the other
games' openings once (ADR 0106), so that part still grows with the number of games.

Measured on a release build, in place of the 0.7 s (5,000 games) and 13 s (100,000) that writing
every game took after each change:

| A pass with | 5,000 games | 100,000 games |
| --- | --- | --- |
| nothing changed | 15 ms | 370 ms |
| one game added | 21 ms | 350 ms |
| one added, the oldest gone | 28 ms | 490 ms |
| 300 removed | 170 ms | 1.5 s |

## Where
- `crates/kchess-core-gamedb/src/gamedb/own.rs`: `keep`, `pass`, `claim`, `differing`, `compared`, `follow`, `build`, `refuse`, `QUIET`
- `crates/kchess-core-gamedb/src/gamedb/own_write.rs`: `follow`, `write_afresh`, `place`, `adds_up`, `WRITTEN_AS`, `WRITTEN_AFRESH_EVERY_MS`, `MOST_CHANGED`, `ID_STEP`, `TREE_ROWS`
- `crates/kchess-core-store/src/store/mod.rs`: `Database::own_games_changes`
- `crates/kchess-core-gamedb/src/gamedb/mod.rs`: `Importing`, `GameDbService::keep_own`, `GameDbService::stop`, `GameDbService::close`
- `crates/kchess-core-store/src/store/own_games.rs`: `watch`, `take_changes`, `FINISHED`, `LIGHT`, `source`, `pgn_from_columns`
- `crates/kchess-ui-data/src/database_target.rs`: `targets` (Your games is never offered as a
  target to copy games into: it holds only the player's own games)
- `crates/kchess-core-gamedb/src/gamedb/databases.rs`: `GameDbService::claim` (claiming the import
  slot cancels a pass of "Your games" under way)
