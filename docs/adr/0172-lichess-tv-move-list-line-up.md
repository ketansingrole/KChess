# 0172. A TV game's move list is lined up with Lichess's export and never shows a wrong move

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The TV feed sends positions and, sometimes, the move that reached each one; it does not send the
game's moves so far. Lichess's game export does, but leaves out an ongoing game's last three
moves: it reaches a position the feed showed only three moves after the feed started or
reconnected, however long those take. Finding the moves the export leaves out searches
thousands of positions. A TV channel's game is in that channel's variant when the channel is a
variant's; any other channel (a speed, the best players, bots) can show any variant, which only
the export tells.

## Decision
- `TvTrack` records every position the feed showed: `feed[i]` as a `position_key`, `raw[i]` the
  FEN the feed sent for it, with its move number and clock, and `live[i]` the move from
  `feed[i]` to `feed[i + 1]` when the feed named it. `tv_moves` and `tv_moves_since` rely on
  these indices lining up.
- A feed move extends the move list only when the list is complete and the feed named the move;
  otherwise the list stops one more ply short (`moves_behind`). Moves made while the feed was
  away are not named, so the list stops short of them too. The list never takes a guessed move.
- `Inner::line_up` fetches the export at once after each feed move (`TvFollow::moved`, since the
  export then has one more ply), and every `LineUpTiming::delay` for `LineUpTiming::attempts` tries
  after the last move; a quiet feed ends the tries and its next move, or the feed opening again
  after a drop, starts them again. Whether to stop is decided under the track's lock, which a move
  takes to ask for a line-up, so a move either restarts the tries or finds none running.
- The export is lined up off the track's lock, on a blocking thread (`line_up_export`), then
  brought up to the feed as it is now under that lock (`Lined::caught_up`).
- An export that says less than the list already shows changes nothing.
- A new featured game shows the channel's variant, or standard chess, until the export says
  otherwise; an export in a variant KChess does not play stops the line-up and says so
  (`UNPLAYABLE`).
- A feed move's frame is sent under the live state's lock, so a line-up's frame never overtakes
  a newer move.

`align_tv_moves` lines the export up only once it reaches a position the feed showed; until then
`tv_moves` looks for the one line of at most `MOST_BRIDGED` (3, the plies Lichess's export leaves
out of an ongoing game) plies that joins the export's last position to the position after the
feed's last unnamed move, then follows it with the moves the feed named since. An export whose
ply already reaches the feed's but matches none of its positions is another line, and gives
`TvMoves::Unknown`. When no single line joins them, the export's moves are shown as
`TvMoves::Behind` with the plies they stop short of the feed's last position.

`tv_moves_since` counts the plies it falls behind from the FENs' move numbers (`fen_ply`), not
from the records: a feed that reconnected sends one record for every move it missed.

## Consequences
The move list may lag the board by a few plies until the export catches up, but it is never
wrong. Each feed move during a line-up costs an export request. The lock order (live state, then
track) must be kept.

## Where
- `crates/kchess-core-lichess/src/lichess/watch/spectator.rs`: `TvTrack`, `TvFollow`, `Lined`,
  `Featured::go_on`, `Featured::first_frame`, `Inner::tv_move`, `Inner::line_up`,
  `Inner::lining_up`, `Inner::line_up_export`, `Inner::apply_line_up`
- `crates/kchess-core-lichess/src/lichess/watch/feed.rs`: `tv_moves`, `tv_moves_since`,
  `align_tv_moves`, `MOST_BRIDGED`, `TvMoves`, `fen_ply`
- `crates/kchess-core-lichess/src/lichess/watch.rs`: `LineUpTiming`
- `crates/kchess-core-lichess/tests/lichess/lichess_watch.rs`:
  `moves_brought_up_to_a_feed_that_reconnected_count_the_plies_it_missed`,
  `the_moves_an_export_leaves_out_are_found_from_the_feeds_position`
