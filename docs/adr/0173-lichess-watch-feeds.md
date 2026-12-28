# 0173. Watching a Lichess feed asks again when it goes quiet or its connection drops

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The spectator reads Lichess's watch feeds, which behave in ways the code cannot show:

- The TV feed (`/api/tv/{channel}/feed`, and `/api/tv/feed` for the featured game, which sends
  the same records) and a game's stream (`/api/stream/game/{id}`) have no keep-alive. They are
  silent while a player thinks, and a new request answers at once with the game as it stands.
  On 2026-12-03 a think past the read's idle deadline ended a watch with "Reconnecting…" and
  nothing reconnected: a simul's host going round his boards leaves each game quiet for long.
- A reconnected TV feed sends its featured game again, as a `featured` record for a game
  already shown.
- Lichess closes a game's stream once the game is over.
- A game stream's description carries the starting position as `initialFen`, not `fen`, and is
  sent first and again as the game ends.
- The game export (`/api/games/export/_ids`) answers PGN unless the request asks for NDJSON,
  one line per game.
- A broadcast PGN feed ends every game with two blank lines, and a new request sends every game of
  the round again first.
- A game's stream sends every position from the start again on each connection.
- A feed that drops with a connection error may be back in a second. Until 2026-12-26 any such
  error ended the watch, and it stayed dead until the player pressed Try again.

## Decision
- `follow_tv` and `follow_game` take a `Followed::Stalled` read of a session still current as a
  cue to ask again, not as a failure; every other end goes to `Followed::ended`.
- Every watch feed (TV, a game, a broadcast, and the boards' and the followed players' games in
  `GameStreams`) that has been open opens again after a failure for now
  (`CoreError::is_transient`), through `Reopening`. The wait and the limit are online play's (ADR
  0367): `Backoff`, cut short when the computer is back online, and `RETRY`'s ten minutes, counted
  from the drop because a quiet broadcast can be silent for longer. The waits start again from the
  shortest only after a connection that lasted as long as the longest wait, so a link that keeps
  dropping is not asked for every second.
- A feed that never opened, a refusal, a missing game, a login, a clean close of anything but a TV feed, which
  has no end of its own, and a finished game end at once. A rate limit is waited out by the request policy before the next request. A
  cancelled token ends the wait, so a page that is hidden or left asks for nothing more.
- A first failed attempt says nothing; from the second the feed carries online play's words
  (`CONNECTION_INTERRUPTED_RECONNECTING`): `WatchState` in the `Connecting` phase, or an update with
  `reconnecting`. The page shows them as a hint, not as an error.
- While a TV feed is away (`TvLive::away`) a line-up changes neither the board nor its error; its
  first failure for now is never shown, because it can fail a moment before the feed does.
- A game's stream opened again shows none of the positions before the one reached
  (`Reached::replayed`) until the replay pauses for `REPLAY_OVER_AFTER`, so after moves taken back
  during the drop the next one played is shown at once. Lichess does not mark the replay's end, so
  until that move the board shows the position reached. The clock of the side to move goes on from
  when that position came (`Reached::run_down`).
- A broadcast's half-received game is dropped with its connection, and `GameStreams::read_boards`
  asks for no positions until the boards' stream is open.
- A `featured` record for the game already shown goes on with it (`Featured::go_on`): its moves,
  details and line-up are kept, and only a game with another id replaces it.
- A game stream that ends with its game finished is reported as `WatchPhase::Ended` with no
  message; one that ends otherwise offers a retry.
- A description with no `fen` shows the position the stream already reached for that game, or
  else its `initialFen`, or else the standard start; the description sent again at the end keeps
  the position reached.
- One game is fetched from the export with `Accept: application/x-ndjson`, outside the bulk
  export lane, so it does not wait behind bulk downloads.
- A record that does not parse as JSON ends the feed as it arrives.
- `take_pgn_games` splits the broadcast text at `"\n\n\n"` and keeps the last part until more
  arrives or the feed ends.

## Consequences
A change to the stream reader's idle deadline or to `Followed` must keep the TV feed and a
watched game reconnecting on silence. A watched game that ends shows no retry. The featured
game's move list survives a reconnect.

## Where
- `crates/kchess-core-lichess/src/lichess/watch/spectator.rs`: `Inner::follow_tv`,
  `Inner::tv_featured`, `Featured::go_on`, `Inner::follow_game`, `Inner::follow_game_once`,
  `GameRecord`, `Inner::fetch_tv_game`, `Spectator::watch`
- `crates/kchess-core-lichess/src/lichess/watch/spectator/rounds.rs`: `Inner::follow_pgn`,
  `take_pgn_games`
- `crates/kchess-core-lichess/src/lichess/stream.rs`: `Followed`, `Reopening`, `reconnect_wait`
- `crates/kchess-core-lichess/src/lichess/watch/games.rs`: `GameStreams::players_stream`,
  `GameStreams::boards_stream`, `GameStreams::read_boards`
- `crates/kchess-core-lichess/tests/lichess/lichess_watch_reopens.rs`
- `crates/kchess-core-lichess/tests/lichess/lichess_watch.rs`:
  `a_game_that_ends_keeps_its_final_position` (the description Lichess sends again as a game ends
  has no `fen`; seen 2026-11-15, when the last frame went back to the start and lost the last
  move)
