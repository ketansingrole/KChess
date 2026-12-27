# 0461. A player's games download into a database of their own, replaced whole, from a `.partial` file

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
To prepare against a player, KChess downloads their games from Lichess or Chess.com: every game
or those of the newest months, of some speeds, rated only when asked. Downloading the same player
again must not leave a search seeing a mix of old and new games, and a failure or a Cancel must
leave the database as it was. Lichess and Chess.com compare usernames without case, and names
may hold underscores. Lichess's export (`/api/games/user/{name}`) sends variants' games unless
told which speeds to send. Insights reads a player's time use and mistakes from each move's clock
and, where Lichess analysed a game, its eval (`gamedb::insights`, ADR 0348). Games arrive in
pieces as a network read gives them, so a game's first tag can be split across two pieces. Once
Cancel comes, the site's request may end in an error, a partial answer or success.

## Decision
- **Id from site and name.** A player's database id is the site, then 12 hex digits of a SHA-256
  of the site and the lowercased name (`id`), so every name makes an id of the same form and a
  second download of the same player replaces their games in place (`import::Target::Replace`).
- **What is asked.** With no speeds named, Lichess is asked for its standard speeds
  (`LICHESS_SPEEDS`) so variants' games are not downloaded only to be skipped; the export asks for
  tags, opening names, clocks and evals (`lichess_query`). Chess.com's archives are read from the
  first month asked (`chesscom_from`), keeping standard chess of the speeds asked, Chess.com's
  rapid standing for rapid and classical and daily for correspondence (`chesscom_keeps`).
- **Downloaded to a `.partial` file.** The games are written as they arrive to
  `<id>.pgn.partial` in the databases folder (`Sink`) and read in once all have arrived.
  `Sink::pgn` counts games by `\n[Event ` across pieces: it keeps the end of the last piece
  (`last_piece_end`), starting as a newline so a game at the very start of the text counts too.
  `Partial` removes the file however the download ends; a file already gone is not an error,
  and what a crash leaves behind `Inner::sweep` removes (ADR 0371).
- **A dropped Lichess download goes on.** Lichess sends a player's games newest first in one answer
  that lasts as long as the games take (some 20 to 30 a second). `Lichess::export_pgn` hands on
  whole games only. When the connection drops or goes silent it leaves out the game cut off and asks
  again with `until` one second after the oldest whole game, since a PGN dates a game to the second,
  passing over the games of that second it already has. It waits longer each time
  (`WAITS_IN_SECONDS`, about two minutes in all, from the start again once more games came), goes on
  after a 429 or a server error too, since Lichess counts a broken download for a while and one
  refusal would throw every game away, and goes on `MOST_RESUMES` times at most. It goes on only
  while every game came with its time and no newer than the one before; otherwise the download
  fails, as does one that received no whole game.
- **Cancel wins.** Once Cancel has come, the download is cancelled however the site's request
  ended (`bring_player`).
- **Request kept.** The request is stored with the database (`schema::set_player`), so an update
  asks for the same games again.
- **Search cache forgotten.** After the import, the last position search's results are forgotten
  (`inner.listed.forget()`), since they may be this database's old games.
- **Tournament downloads alike.** A Lichess arena's or Swiss event's games download the same way
  (`GameDbService::tournament_install`): into `<id>.pgn.partial` through the same `Sink` and
  `Partial`, read in once all have arrived, with a failure or Cancel leaving every database as it
  was, and the last position search's results forgotten after the import. They go into a database
  already on this computer (never Your games, `own::refuse`) or a new one named for them; an event
  with no games yet is refused before anything is read in.

When the dialog opens for an update, it takes the stored request's months even when its period is
no longer one the dialog offers (from an earlier release): the period list then shows none chosen,
and the download asks for the stored months unchanged (`PlayerDialog::new`).

## Consequences
Changing `id` orphans every downloaded player's database. Dropping clocks or evals from the
Lichess query empties Insights' time use and mistakes for downloaded players. A new way to end a
download must still drop its `Partial`. Any write that replaces a database's games must forget
the listed search results.

## Where
- `crates/kchess-core-gamedb/src/gamedb/player.rs`: `id`, `LICHESS_SPEEDS`, `lichess_query`,
  `chesscom_from`, `chesscom_keeps`, `Sink`, `GameDbService::player_install`,
  `bring_player`
- `crates/kchess-core-lichess/src/lichess/accounts/exports.rs`: `Lichess::export_pgn`, `Received`
- `crates/kchess-core-gamedb/src/gamedb/master.rs`: `Partial`
- `crates/kchess-core-gamedb/src/gamedb/schema.rs`: `set_player`
- `crates/kchess-page-database/src/player.rs`: `PlayerDialog::new`
- `crates/kchess-core-gamedb/src/gamedb/tournament.rs`: `GameDbService::tournament_install`
- `crates/kchess-core/tests/core/gamedb_player.rs`: `Sites::serve` (the Lichess stand-in
  lowercases the name it is asked for, as Lichess compares usernames without case)
