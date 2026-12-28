# 0494. Home's account card paints what was saved first, shows each Lichess answer on its own, and builds a Chess.com player's card from the synced games

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Home → Your Lichess activity shows the account's games and ratings, its rating history by mode
and range, and its latest synced games. Lichess's profile and rating history take a round trip;
a copy saved last time is at hand at once. The two Lichess reads can fail separately: the card
once threw away the profile's answer when the rating history failed. Chess.com keeps no profile
KChess asks for, so a Chess.com player (`name@chess.com`) has no profile to read. An empty list
of saved games means nothing while the read is still out.

## Decision
- A Lichess account paints what was saved last time first (`calls::CachedProfile`) together with
  the games kept here, then Lichess's answer (`calls::Profile`, `calls::RatingHistory`) replaces
  it (`LichessActivity::load`). Every answer is dropped unless its read is still the current turn.
- Lichess's profile and its rating history are shown each on its own
  (`LichessActivity::show_lichess`): a failure of one is logged and leaves what was saved last
  time of it, and never discards the other's answer.
- A Chess.com player's card is the same card built from the games synced here
  (`local_profile`): each speed's latest rating from `gameRatingHistory`, and its games from
  `gamesBySpeed`, which counts the games the `insights` report's `bySpeed` does without building
  the rest of that report. When that count fails, the ratings and games still show. Its chart
  hint (`CHESSCOM_HINT`) says the chart is built from synced games; a Lichess account without rating history gets `LICHESS_HINT`.
- The games, wins, losses and draws are Lichess's lifetime counts when the profile has them,
  else the synced games' record by account (`LichessActivity::counts`).
- "No synced games yet" shows only once the saved games are known to be none, not while they
  load, and a failed read of them shows in their place (`LichessActivity::shows_empty`).
- When a sync that was running when the accounts last changed ends, the card reads the account
  again so the new games show (`LichessActivity::new`, the `syncing` field). While a sync still
  goes on, a card without games reads the saved ones again when the core announces the first
  (ADR 0509), without asking Lichess for anything (`LichessActivity::show_first_games`). An older
  read of the saved games never replaces a newer one (the `stored_games` field).
- Rating cards follow Lichess's order of speeds (`PERFS`); the speeds played most are shown,
  most games first with ties in that order, at most `MOST_RATING_CARDS`; Blitz and Rapid show
  until the profile is known (`shown_perfs`).
- The rating cards choose the chart's speed as tabs would, so they carry the tab role and
  selection (`LichessActivity::perf_card`, inside the `home-perfs` tab list).

## Consequences
The card can show an old profile until Lichess answers, and keeps it when Lichess fails. A
change that merges the two Lichess reads must keep a failure of one from erasing the other. A
change to what Chess.com offers (a profile KChess could read) would replace `local_profile`.
Home does not build the Insights page's default report, so the first opening of that page does.

## Where
- `crates/kchess-page-home/src/lichess.rs`: `LichessActivity::load`, `LichessActivity::show_lichess`, `LichessActivity::show_stored`, `LichessActivity::counts`, `LichessActivity::shows_empty`, `LichessActivity::perf_card`, `local_profile`, `shown_perfs`, `PERFS`, `Source`
- `crates/kchess-core-store/src/store/insights.rs`: `games_by_speed`
