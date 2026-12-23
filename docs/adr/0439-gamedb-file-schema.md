# 0439. A game database file names its players and events by id, indexes their words, and stores a game as one byte a move

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A game database can hold millions of games but only a few hundred thousand distinct player and
event names. A search for a player or an event must not read every game, nor every name. Counting
the rows of `games` reads millions of rows. A player's database is made from a Lichess download
that an update must repeat, and a newer release may record that download in a shape this one
cannot read. Building a table's indexes row by row while millions of games go in is much slower
than building them once afterwards.

## Decision
- **Names by id.** A game names its players and event by id (`players`, `events`), each name
  stored once with its folded form (`norm`, from `kchess_domain::gamedb::fold_name`), so a name
  search reads the names rather than the games.
- **Names' words indexed.** `player_words` and `event_words` hold each word of each folded name,
  so a search reads the names whose words start with what was typed from an index
  (`search::names`). The migration that adds them splits the names a file already has on single
  spaces, which holds because a folded name is its words joined by one space. A search word keeps
  the names with a word from it up to it followed by `char::MAX`, one range read off the words'
  index per word, the words intersected, so the words match in any order ("magnus c" finds
  "Carlsen, Magnus") in about a millisecond rather than a scan of every name. A search with no
  word a folded name can hold (only punctuation) matches no name. An older file whose upgrade
  could not add the word tables is searched name by name (`search::worded` false): `LIKE` on
  `norm` for a name starting with the word or holding it after a space; the same games, slower.
  The patterns need no escaping because a folded name holds only letters, digits and spaces, so
  no `LIKE` wildcard reaches one.
- **Moves.** A game's moves are `kchess_domain::gamedb`'s one byte a move; the rest of its text
  (`extra`, packed by `notes::pack`) is kept only when the columns cannot write it again. `tree` is the opening tree: one row a
  position and the move played from it, up to `meta.index_depth` plies (`INDEX_DEPTH` by
  default), with the best-rated and the latest game through it.
- **Dates.** A game without a known `Date` takes its `UTCDate`, the only date in Lichess's older
  monthly files. The header itself stays as the file wrote it.
- **Indexes after the games.** A new database's indexes on `games` (`INDEXES`) are built once its
  games are in (`finish`), not kept up to date row by row. Finding duplicates
  (`edit::duplicates`) compares a game only with the earlier games of the same White on the same
  `date_key`, which `games_white` in `INDEXES` finds; the query must keep both equalities or it
  reads every game for each game.
- **Counts from imports.** Each finished import records how many games it kept, and `info` sums
  those rather than counting `games`. Removing a game takes one off the `games` count of the
  import it came in by (`edit::remove`), so `info` keeps matching the games held.
- **The player's download.** A player's database records the download it was made from as JSON
  (`meta.player`, a `PlayerGames`), which `info` lists and an update repeats. JSON this release
  cannot read, written by a newer one, only loses the update.
- **Lichess databases.** A Lichess database's rating floor is read from its id
  (`lichess-2400`, `lichess::rating_of`).

## Consequences
A change to `fold_name` must keep a folded name as words joined by one space, or the word index
of older files disagrees with new ones. Every place that adds, renames or removes a name must
keep `player_words` and `event_words` in step. An import must record its kept games in `imports`,
or `info` undercounts. A change to `PlayerGames` must leave older JSON readable or accept that
those databases cannot be updated. A change to `fold_name` that lets `%` or `_` into a folded
name must escape the `LIKE` patterns of `search::names`.

## Where
- `crates/kchess-core-gamedb/src/gamedb/schema.rs`: `MIGRATIONS`, `INDEXES`, `INDEX_DEPTH`, `finish`, `info`, `set_player`
- `crates/kchess-core-gamedb/src/gamedb/search.rs`: `names`, `worded`
- `crates/kchess-core-gamedb/src/gamedb/names.rs`
- `crates/kchess-core-gamedb/src/gamedb/edit.rs`: `remove`, `duplicates`
- `crates/kchess-domain/src/gamedb/mod.rs`: `fold_name`
