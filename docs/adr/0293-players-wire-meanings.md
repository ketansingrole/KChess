# 0293. The players' wire types carry Lichess's units, key forms, orders and scales

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The player contract types (`crates/kchess-contracts/src/types/players.rs`) cross the wire
between the core and every frontend, and most mirror what Lichess sends, field names included:
renaming one breaks serde and every caller. Several fields carry a unit, a key form, an order or
a scale that their name and type do not show, and frontends look values up, chart and label
them by it.

## Decision
The core fills the types with these meanings, and frontends rely on them.

Units and formats
- Times are milliseconds since 1970: `PlayerNote.date` (when the note was written),
  `ActivityDay.start` and `TimelineEntry.date` (the start of the day).
- `LichessUser.play_time` (`PlayTime.total`) is seconds spent playing; it grows with every
  finished game.
- `StormDay.id` is the day, `YYYY/MM/DD`. `FideRatingPoint.month` is 1 for January.
- `FidePlayer.id` is the FIDE id; `FidePlayer.federation` is FIDE's three-letter code (`IND`).
- `PresenceReport.latency_ms` is the round trip of the status request itself, so it measures
  this computer's latency to Lichess.

Keys
- `LichessUser.perfs` is keyed by Lichess's rating category, which is wider than `Perf`:
  `puzzle`, `storm` and `streak` are keys too. For Storm and Streak, `UserPerf.runs` and
  `UserPerf.score` are the runs played and the best score.
- `Crosstable.users` and `PresenceReport.users` are keyed by lower-cased username; a user
  Lichess did not report is absent from `PresenceReport.users`. Frontends look a player up by
  their lower-cased name. `Crosstable.users` holds points: wins plus half-points for draws.

Orders
- `PuzzleDashboard.themes` keeps Lichess's order of themes. `Keyed` reads a JSON object
  into its entries in the order they arrive and writes them back in that order;
  wherever such an object passes through a `serde_json::Value`, the workspace's `serde_json`
  feature `preserve_order` (`Cargo.toml`) is what keeps that order.
- `FideRatingHistory` lists each time control oldest first. A rating holds until the next
  point: of months in a row at one rating Lichess lists only the first and the last, so a chart
  draws steps, not a line between points.
- `ActivityDay` and `TimelineEntry` come newest first.

Scales and meanings
- `UserPresence.signal` runs 1 (poor, lag over 500 ms) to 4 (great, lag under 150 ms), as
  Lichess grades it; `UserPresence.playing_id` is the game they are playing, when Lichess says.
- Your own connection's quality is graded from its last round trip in the same bands Lichess uses
  for its signal bars (under 150 ms great, under 300 ms good, under 500 ms fair, else poor), so
  both players' connections read on one scale.
- `UserPerf.prog` is the rating's recent change, `UserPerf.prov` that the rating is provisional
  (too few games to settle); `PerfStats.percentile` is the share of players they rate above,
  `PerfStats.rank` their place on the leaderboard when ranked, `PerfCount.op_avg` the
  opponents' average rating, and `LeaderboardEntry.progress` the rating change over the last
  games.
- `PuzzleResults.nb` counts puzzles played, `first_wins` those solved at the first try and
  `replay_wins` those failed at first and solved when played again, so the puzzles still
  unsolved are `nb - first_wins - replay_wins`.
- `PerfStats.count` is null when Lichess sent no game counts.
- `FollowedUser.followed_by` names the connected accounts that follow the player;
  `already_added` means they are a friend in KChess already, or one of your own accounts;
  `dismissed` that they were removed as a friend earlier and are not suggested again unless
  asked. `FollowingProblem.needs_reconnect` means connecting the account again grants the
  missing permission.

## Consequences
A change to the core that fills these types keeps each meaning, or changes every frontend that
reads it in the same change. Turning off `preserve_order` would let a theme list that passed
through a `Value` come back sorted by key instead of in Lichess's order.

## Where
- `crates/kchess-domain/src/keyed.rs`: `Keyed`
- `crates/kchess-contracts/src/types/players.rs`: `PresenceReport`
- `crates/kchess-contracts/src/types/players.rs`: `FideRatingHistory`
- `crates/kchess-core-lichess/src/lichess/fide.rs`: `rating_points`
- `crates/kchess-core-lichess/src/lichess/online/session/play.rs`: `fetch_presence`
- `crates/kchess-page-online/src/game/connection.rs`: `opponent_connection_panel`,
  `lichess_signal_from_latency`, `own_connection_panel`
- `crates/kchess-page-puzzles/src/stats.rs`: `theme_rows`
