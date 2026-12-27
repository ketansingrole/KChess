# 0509. The Lichess game sync walks back from its cursor a page at a time, and re-reads unfinished games by ID

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess's games export (`/api/games/user/{name}`) filters by `since` in milliseconds and answers
newest first, at most `max` games per request, at some 60 games a second to the account's owner. A sync that asked once from its cursor would
silently lose games after a long gap between syncs. The clocks of KChess and Lichess can disagree,
so a cursor taken from KChess's clock can sit a little after a game Lichess dates earlier. A game
still being played when it is exported is saved later, when it ends, but its creation time may
then lie before the next sync's window. Lichess analyses a finished game only when asked, often
soon after it ends. A page of 1000 games is several megabytes, and a link that keeps dropping may
never carry a whole one. Lichess's `until` leaves out the games created in that very millisecond.

## Decision
- `run_sync` asks from the account's cursor less `SYNC_OVERLAP_MS` (60 s), in pages of
  `SYNC_PAGE` (1000) games, and walks back with `until` set to the oldest game of the page before.
  It stops at a whole page that is short or holds no game older than the page before, or at
  `MAX_GAMES`. The cursor saved afterwards is the time the sync started.
- An account without a cursor is asked for its newest `FIRST_GAMES` (100) first, then for the
  `REST_OF_FIRST_PAGE`: the 900 that complete an ordinary page and, with `until` one millisecond
  after the hundredth, that one again, so games created together with it are not lost. Every page
  after that is an ordinary one. The first of its pages that brings a game announces
  `ProfileArea::LichessGames` once, so that a new player sees games after seconds instead of when
  the whole walk ends. The pages that listen (Home, Insights, Your games) read again only while
  they show no games; what they show stays as it is until the sync ends.
- A page whose connection drops or goes silent keeps the games received whole
  (`Request::records_until_dropped`). They are saved, and after a pause (`Backoff`) the same sync
  asks again with `until` one millisecond after the oldest of them, so games created together are
  not lost. Such a page never ends the walk, however short it is. A sync that has received no game,
  or none older after going on `DROPS_WITHOUT_NEW_GAMES` (4) times in a row, fails as before, and
  so does one that has gone on `MOST_RESUMES` (100) times. Going on rests on Lichess sending the
  newest games first, so a dropped page in any other order fails the sync too. Quitting, logging
  out or removing the account ends the pause, and any refusal (429, 5xx) ends the sync.
- Unfinished games are kept in `pending_game_sync`, and every sync first re-reads them by ID
  (`refresh_pending_games`, `/api/games/export/_ids`, 300 to a request). An ID Lichess does not
  return stays pending; a failed request fails the sync before its cursor moves.
- A finished game counts as checked for Lichess's analysis (`mark_checked`) once Lichess returned
  a review of it, or once it ended more than `ANALYSIS_SETTLED_MS` (a day) ago. Lichess's
  analysis of synced games is asked through the same export by ID, at most `MAX_REVIEW_IDS` (300)
  games to a request.
- A game record is in progress by JavaScript's truth of its `status`, as Lichess sent it
  (`kchess_domain::records::games::is_game_in_progress`).

## Consequences
A first sync of 100 games or more asks one request more than ordinary pages would.
The overlap downloads a few games twice; saving them is an upsert. A sync that fails moves no
cursor, so the next one walks the same window again from the newest game: where a failed walk
stopped is not kept between syncs. A change to the page walk must still reach
every game since the cursor, up to `MAX_GAMES`.

## Where
- `crates/kchess-core-lichess/src/lichess/accounts/sync.rs`: `SYNC_PAGE`, `FIRST_GAMES`, `REST_OF_FIRST_PAGE`, `SYNC_OVERLAP_MS`, `ANALYSIS_SETTLED_MS`, `Lichess::run_sync`, `Lichess::fetch_games_page`, `Lichess::refresh_pending_games`, `is_game_in_progress`, `DROPS_WITHOUT_NEW_GAMES`, `MOST_RESUMES`
- `crates/kchess-core-lichess/src/lichess/client.rs`: `Request::records_until_dropped`
- `crates/kchess-core-lichess/tests/lichess/lichess_dropped_sync.rs`: `a_moved_cursor_means_every_game_is_stored_once_whatever_the_link_and_quits`, `a_first_sync_asks_for_a_hundred_games_and_announces_them_once`
- `crates/kchess-page-home/src/lichess.rs`: `LichessActivity::show_first_games`
- `crates/kchess-page-insights/src/page.rs`: `InsightsPage::show_first_games`
- `crates/kchess-page-history/src/lichess.rs`: `HistoryPage::show_first_games`
- `crates/kchess-core-store/src/store/games.rs`: `pending_game_ids`, `keep_pending`
- `crates/kchess-core-store/src/store/reviews.rs`: `mark_checked`
- `crates/kchess-core-lichess/src/lichess/reviews.rs`: `MAX_REVIEW_IDS`, `fetch_lichess_reviews`
