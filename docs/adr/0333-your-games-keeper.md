# 0333. Your games is rebuilt in the background from the player's games, once they go quiet, and only when their fingerprint changes

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
"Your games" (the database `own`, named `OWN_NAME`, whose id `OWN_ID` the explorer's choice of
database keeps) holds the player's own games kept in `kchess.db` (`store::own_games`): the
synced Lichess and Chess.com games and the finished games of Game history. Any store function
can change those games, and a sync writes them as a burst of pages. A rebuild is an import, and
the game database service runs one import at a time. Tests need to act while a rebuild
is under way.

## Decision
- **Counted writes, then quiet.** Every write that changes the own games is counted
  (`Database::own_games_changes`). The keeper waits until no write has come for `QUIET` (two
  seconds), so a sync's burst of pages is followed once, after its last write, and then writes
  the database again in the background. A pass reads every change counted before it starts.
- **New, then in place.** The first rebuild writes a new file; later ones write in place
  (`import::Target::Replace`), so a search reads the old games or the new ones, never a mix.
- **Fingerprint.** The games' fingerprint is stored as the import's `file` in the database; a
  pass whose games have the same fingerprint writes nothing. The first pass after the core
  starts is such a check, so a database missing or older than the games is written once.
- **No games, no database.** With no own games, or none that could be stored (a variant's,
  say), the file is removed rather than listed empty. Every change re-reads the list of
  databases in every window and forgets cached position searches.
- **Unwritable file.** A file this release cannot write (damaged, or from a newer KChess) is
  only a copy of the games: it is removed and written again from them.
- **One import at a time.** A rebuild waits for a player's import to end; an import that starts
  cancels the rebuild under way (held in `Own::build`), which runs again once the import ends.
- **Never written by hand.** The database is the games': it is never renamed, deleted or
  imported into (`refuse`). Removing the games (signing out, removing an account, deleting
  played games) is how it shrinks or goes.
- **Closing.** Closing the service ends the keeper and waits for it; a rebuild under way is
  cancelled and leaves the database as it was.
- **Memory.** A rebuild holds `TREE_ROWS` (229,376) tree rows in memory, some 15 MB, rather
  than an import's 130 MB: the own games are a few thousand, and a larger tree spills to run
  files as an import's does.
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
- **What the fingerprint covers.** It is a cheap read, not of the games' text: each synced
  game's account, id, last move time, status and the lengths of its PGN and moves, and each
  finished played game's id and save sequence, hashed after `FORMAT`. It changes when any of
  them does, and it carries the number of games.
- **Format version.** `FORMAT` changes the fingerprint whatever the games hold: it is raised
  when the PGN the own games are written as changes, so every database is written again.
- **One text, oldest first.** The synced games are read oldest first and the finished played
  games after them, oldest first too. A synced game stored without its PGN is written from its
  columns (players, result, date, ratings, moves).

## Consequences
A new writer of the own games needs nothing more: the count makes the keeper follow. A new
import path must take the import slot so it cancels a rebuild, and a new write to a database
must refuse `OWN_ID`. Raising `TREE_ROWS` costs memory on every rebuild for little gain.

## Where
- `crates/kchess-core-gamedb/src/gamedb/own.rs`: `keep`, `pass`, `claim`, `build`, `fingerprint`, `refuse`, `TREE_ROWS`, `QUIET`
- `crates/kchess-core-store/src/store/mod.rs`: `Database::own_games_changes`
- `crates/kchess-core-gamedb/src/gamedb/mod.rs`: `Importing`, `GameDbService::keep_own`, `GameDbService::stop`, `GameDbService::close`
- `crates/kchess-core-store/src/store/own_games.rs`: `watch`, `take_changes`, `FINISHED`, `FORMAT`, `fingerprint`, `own_games`, `pgn_from_columns`
- `crates/kchess-ui-data/src/database_target.rs`: `targets` (Your games is never offered as a
  target to copy games into: it holds only the player's own games)
- `crates/kchess-core-gamedb/src/gamedb/databases.rs`: `GameDbService::claim` (claiming the import
  slot cancels a rebuild of "Your games" under way)
