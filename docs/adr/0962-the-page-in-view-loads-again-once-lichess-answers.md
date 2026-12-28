# 0962. The page in view loads again once Lichess answers

Status: Accepted. 2026-12-27.

## Context
When Lichess could not be reached, a page that failed to load (TV, Broadcasts, a player,
Tournaments, Teams, the bots, a puzzle, the bookmarks) kept its error and Try again until it was pressed or left, however
long Lichess had been back. The live streams came back by themselves within a second
([0367](0367-online-streams-reconnect-on-progress.md)), so the app looked half broken.

What the computer knows of its network cannot tell a page when to load again. `network:revised`
says that a route exists, which is true of a Wi-Fi whose router has no internet, and is looked at
every few seconds only while the route is missing. Signed out there is no event stream to come
back either.

## Decision
- The core has one question, `UntilLichessAnswers`, that ends once Lichess answers again. Any
  answer to any request ends it (`Policy::heard`), but a 429 or a 5xx, which say that Lichess
  cannot serve a page yet. Nothing is sent for it for 2 s; after that the core asks for
  `/robots.txt` with a `HEAD`, 2 s apart, doubling to 30 s, and starts over when the computer's
  network returns. The request goes in `Lane::Background`, so it never goes beside another
  ([0157](0157-lichess-asked-one-thing-at-a-time.md)), waits out a 429, and is not metered. It is
  given up as soon as another request waits for its place, so on a connection that hangs nothing
  the player asks for waits behind it. Once Lichess has answered it `MOST_REFUSALS` (60) times
  with a failure, about half an hour, nothing more is sent, and only another request's answer ends
  it. A 429 to it is waited out as long as Lichess says before it is asked again.
- Only a page in view that failed for want of an answer (`ErrorKind::Offline` or `TimedOut`) or
  because Lichess was not working (`Unavailable`, a 5xx) asks it (`CoreError::is_unanswered`). A
  page lists what to load again in `PageView::unanswered`, and `Returns` beside the pages asks and
  then runs each once. A page that shows what it loaded
  lists nothing, nor does one refused with a 401, 404 or 429, or one already loading.
  A name or a search is loaded again only while its field still says what was asked, and a player
  that arrives leaves a name typed meanwhile in the field.
- Puzzles lists its board only while the board says that it could not get a puzzle
  (`PuzzleSession::unanswered`), so a puzzle on the board, played or not, is never replaced. A FIDE
  player is read from Lichess too, and is loaded again as any player is.
- Bookmarks and imported games opened without a network are not asked for, so there is no failure
  to list. They are listed while nothing was loaded, or they would show as loading for good.
- The opening explorer, on the Openings page and on the analysis board, looks its position up again,
  as the board's cloud evaluation, an opening line's popularity and its description are asked for
  again. They come from other addresses than the one asked, which a lost connection takes away with
  it; where only one of them is down, `MOST_IN_A_ROW` bounds the asking. Only the position still on
  the board is looked up, and on the analysis board only while the explorer is shown.
- Leaving the page, or anything that ends the failure such as the player pressing Try again, drops
  the question, and with it the asking.
- When Lichess answers and the page fails again, the next question waits 5 s, doubling to 60 s,
  until two minutes pass without one or another page is shown. After `MOST_IN_A_ROW` (8) such
  loads, about five minutes, the page is left to the player until it has loaded or is shown again.
  A connection that comes and goes, or one part of Lichess that stays down while the rest answers,
  cannot make a loop.
- A page refused with a 429 is left to the player, even once the cooldown is over. A limit
  may last longer than the minute KChess waits when no `Retry-After` says how long, which is enough
  only "in most cases" ([0157](0157-lichess-asked-one-thing-at-a-time.md)). Loading again then would
  be asking during the limit, and its 429 would hold up every other request for another minute
  ([0184](0184-lichess-request-admission.md)).

## Consequences
Nothing is sent or timed while pages load. During an outage the page in view costs one small
request every 30 s, each given 10 s to be answered. A page is loaded about 30 s after Lichess is
back at the latest, 40 s if a check was hanging, and at once if anything else is answered first.

A network's own log-in page, where it is served as Lichess's answer at all, ends the wait: the page
loads once, is refused as unreadable, and is left to the player.

A page whose load may fail for want of Lichess overrides `PageView::unanswered`. Cards inside a
page that hide when they fail, a FIDE player's rating chart, the Studies page (which asks again by
itself), the other tabs of Puzzles, and lookups to Chess.com do not. Nothing that changes something
on Lichess, such as uploading a study, is ever sent again this way.

## Where
- `crates/kchess-core-lichess/src/lichess/policy/returns.rs`: `Policy::heard`,
  `Policy::until_an_answer`, `ASK`, `MOST_REFUSALS`
- `crates/kchess-core-lichess/src/lichess/client.rs`: `LichessClient::until_it_answers`
- `crates/kchess-domain/src/misc/constants.rs`: `ErrorKind::is_unanswered`
- `crates/kchess-contracts/src/error.rs`: `CoreError::is_unanswered`
- `crates/kchess-ui-app/src/loading.rs`: `Loading::unanswered`
- `crates/kchess-ui-nav/src/page.rs`: `PageView::unanswered`
- `crates/kchess-ui-explorer/src/lib.rs`: `PositionExplorer::unanswered`
- `crates/kchess-games/src/analysis.rs`: `CloudLookup::unanswered`
- `crates/kchess-ui-nav/src/returns.rs`: `Returns`, `pause_after`, `MOST_IN_A_ROW`
- `crates/kchess-core-lichess/tests/lichess/lichess_returns.rs`,
  `crates/kchess-ui-nav/src/returns/tests.rs`
