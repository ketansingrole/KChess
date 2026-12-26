# 0260. Watch's games streams follow Lichess's limits, reopen to drop a board, and keep early updates

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The Watch page follows live games through Lichess's games streams, opened by the core with
`watchPlayersGames` (the followed players' games against each other) and `watchGames` (the
boards watched side by side). Lichess streams the games of at most 300 users. Its stream of
games by id takes more games in but never lets one go, so a removed board would stay in it and
go on counting against its limit until no board could be added. Lichess names a game's players
by their ids, lower case, not as the player spells their name. Updates reach the page as events,
and one can arrive before the request that opened its stream has answered with the session it
belongs to.

In the core, each games stream is a session of its own, beside the one watch (`Spectator`): its
updates go to the client that opened it, as `watch:games`, the whole list each time, and stop
with it. A games stream (`/api/stream/games-by-users`, `/api/stream/games/{id}`) says only when a
game starts and ends; its records carry neither the position nor the players' names. Lichess's
export of games (`/api/games/export/_ids`) has both, but leaves out an ongoing game's last three
plies, as every spectator's view of Lichess does. Lichess's `/add` names a boards' stream that is
already open. The players' stream opens with the games in progress (`withCurrentGames`), so what
was known before it reopened is not. An export can be made before a game ended that the stream
has already reported as ended.

## Decision
- The followed players sent to `watchPlayersGames` are the first `LICHESS_MOST_STREAMED_PLAYERS`
  (300).
- Removing a board, while others remain, reopens the boards' stream without it rather than
  leaving it in the open one; the last board removed closes the stream.
- The boards' stream is open only while the Boards tab is shown
  ([0513](0513-watch-page-streams-only-while-shown.md)); a game picked on another tab is recorded
  and streamed with the others once that tab is.
- Games picked while the boards' stream is starting are added to it once it has answered.
- A games update whose session is not yet known is kept, the newest `MOST_EARLY_UPDATES_KEPT`
  (8) of them, and replayed once a stream's session is known; the feed keeps early frames the
  same way.
- The Following tab shows a streamed player's name as the followed list spells it, matched
  without regard to case, and lists a followed player playing someone else only when they are
  not already in one of the listed games.
- The boards' positions are read from the export at once, after each stream record and each
  board added, and every `REFRESH` (10 seconds) while one of their games is being played; a
  failed read is logged and tried at the next turn.
- One view follows at most `MOST_BOARDS` (100) boards, read back in one export.
- `GameStreams::add_boards` waits until Lichess has opened the boards' stream before calling
  `/add`.
- The players' stream clears its known games each time it opens.
- `merge` lets a stream record keep the position and names an export gave, and never lets an
  export restart a game the stream saw end.

Followed players' presence is kept by their lower-case name (`WatchPage::presence`), inserted
and looked up with `to_lowercase`, matching names without regard to case.

`StreamUsers`, the argument of `watchPlayersGames`, takes 1 to 300 trimmed Lichess usernames, as
Lichess's stream of users' games takes.

## Consequences
A change that removes a game from the open boards' stream in place must first find Lichess
letting it go. Raising the followed players past 300 needs a second stream. An update that
comes more than eight updates before its session's answer is lost.

A spectator's boards lag the game by up to three plies and up to `REFRESH`. A change to `merge`
must keep `an_older_export_does_not_restart_a_game_the_stream_saw_end` passing.

The TV feed shows the position now, so the missing plies are recovered where only one line joins
the export to it ([0565](0565-line-between-search.md)).

## Where
- `crates/kchess-page-watch/src/games.rs`: `WatchPage::follow_players_games`,
  `WatchPage::receive_games`, `WatchPage::replay_early_games`, `WatchPage::remove_board`,
  `WatchPage::start_boards`, `WatchPage::following_rows`
- `crates/kchess-page-watch/src/feed.rs`: `WatchPage::receive`, `MOST_EARLY_FEED_UPDATES_KEPT`
- `crates/kchess-core-lichess/src/lichess/watch/games.rs`: `REFRESH`, `MOST_BOARDS`,
  `GameStreams::add_boards`, `GameStreams::players_stream`, `GameStreams::boards_stream`,
  `GameStreams::read_boards`, `merge`
- `crates/kchess-page-watch/src/lib.rs`: `WatchPage::presence`
- `crates/kchess-page-watch/src/lists.rs`: `WatchPage::friends_list`
- `crates/kchess-domain/src/between.rs`: `line_between`
- `crates/kchess-contracts/src/check/online.rs`: `StreamUsers`
