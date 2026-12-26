# 0315. Watching's wire types carry fixed units, sessions and meanings of absence

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The watch contract types (`crates/kchess-contracts/src/types/watch.rs`) cross the wire between
the core and every frontend, and their field names are part of that wire. Many fields hold a
unit, an order or an absence that means something, none of which the name and type show, and
several follow what Lichess sends: its TV feed, its delayed game export, its broadcast PGN feed
and its listings.

## Decision
The core fills the types with these meanings, and frontends rely on them.

Sessions and staleness
- `WatchFrame.session` and `WatchState.session` name the `watch` call they belong to; frames of
  an earlier call are stale. `WatchState.kind` gives the kind of failure of an `error` phase, so
  the viewer is offered a retry only when one can help.
- `BroadcastUpdate.games` holds the games that changed, all of them in the first update;
  `GamesUpdate.games` (`watch:games`, from `watchPlayersGames` and `watchGames`) holds every game
  the stream knows, each time. `ended` on either says the feed ended: the round is over, Lichess
  closed it, or it failed (`error`). An `error` without `ended` says the feed is being opened again
  after a drop: the games shown stay, and the next update without one takes it back.

Units and formats
- Clocks (`WatchFrame.white_clock`/`black_clock`, `BroadcastGame.white_clock`/`black_clock`)
  are seconds: when the frame was sent, or from each side's last PGN comments.
  `WatchFrame.clock` is the time control in seconds.
- `Simul.starts_at` is milliseconds since 1970.
- `WatchFrame.fen` is placement and side to move; Crazyhouse pockets are dropped
  (`strip_trailing_pocket`). `TvPastGame.fen` is the last position the feed sent;
  `LiveGame.fen` is the position as far as Lichess has told.
- `WatchFrame.variant` is Lichess's key, `fromPosition` for standard chess from another start.
- `WatchFrame.moves` and `BroadcastGame.moves` are UCI, from `start_fen`; a broadcast's are its
  main line. `BroadcastGame.id` is the study chapter id; `BroadcastGame.pgn` is the game as PGN
  for the analysis board.
- `TvChannel.game_id` is sent as `game_id`, unlike every other key, so `TvChannel` has no
  `rename_all`.
- `FEATURED_CHANNEL` (`featured`) is the channel Lichess features on its own TV page, read from
  `/api/tv/feed` rather than a channel's own feed.

Meanings of absence
- `WatchFrame.rated` is unknown until the game's details arrive; `WatchFrame.clock` is absent for
  correspondence and until those details arrive.
- `WatchFrame.start_fen` arrives with the move list. `WatchFrame.moves` is absent until Lichess's
  delayed export of a TV game arrives. `WatchFrame.moves_behind` counts the plies played after
  `moves` that Lichess has not named yet, and is absent when the list reaches the board.
  `WatchFrame.moves_error` says why the moves will not simply arrive with the next ones: Lichess
  refused the export, or KChess does not play the variant.
- `WatchFrame.previous` is the games the channel showed earlier in this session, newest first,
  each a `TvPastGame` with its result once Lichess has it.
- `PlayerGame.ongoing` is false for the last game a player finished, when none is in progress.
- `Simul.host_game` is present only while the simul runs; `Simul.applicants` counts players
  waiting before it starts, `Simul.pairings` its games once started.
- `BroadcastAlert.round_id` none alerts every round of the tournament. `BroadcastAlert.told`
  lists the rounds already announced, or under way when the alert was set, never announced
  (again) on `broadcast:round-started`.
- A stored `BroadcastAlert` is kept only when `BroadcastAlert::readable`: ids of at most 12
  characters as Lichess gives, a tournament name of at most 200 bytes, a round name of at most
  120 and at most 100 rounds told.

## Consequences
A change to the core that fills these fields, or to a frontend that reads them, must keep these
units and meanings, or change both sides and this record together. Renaming a field breaks the
wire.

## Where
- `crates/kchess-contracts/src/types/watch.rs`: `WatchState`, `WatchFrame`, `TvPastGame`, `BroadcastGame`, `BroadcastUpdate`, `GamesUpdate`, `TvChannel`, `FEATURED_CHANNEL`, `PlayerGame`, `LiveGame`, `Simul`, `BroadcastAlert::readable`
- `crates/kchess-core-lichess/src/lichess/watch/spectator.rs`
- `crates/kchess-core-lichess/src/lichess/watch/feed.rs`: `strip_trailing_pocket`
- `crates/kchess-core-store/src/store/library.rs`
- `crates/kchess-core-lichess/src/lichess/watch/listings.rs`: `current_game`
