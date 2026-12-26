# 0513. The Watch page streams only while it is shown, and opens its streams again after a reconnect

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Watch page follows live games, a broadcast round's boards, the Following tab's games and a
broadcast engine through streams the core holds open, and reads TV's channels, the followed
players' presence and the broadcasts. Each stream costs a Lichess connection and redraws, and is
worth nothing for a board no one sees. When the client's connection to the core is lost, every
stream on it ends with it, the engine's search included, and the core does not open them again on
its own. A failure shown on one tab says nothing about another, and the lists' offers to watch a
game depend on whether the player's own game is on.

## Decision
- `PageView::shown` for `WatchPage` starts the page's streams and reads on a first showing, not on
  a repeated one (`again`); `WatchPage::shown` loads channels, presence, broadcasts and alerts
  afresh and resumes the tab's feed (one at a time, ADR 0171).
- The broadcasts' covers are drawn by the Broadcasts tab alone, so the list is read with the page
  but its covers are asked for only on that tab: when the list arrives there, or when the page
  turns to it (`WatchPage::turn_to`).
- The boards side by side are drawn by the Boards tab alone, so their stream, and the export of
  their positions every 10 seconds, run only there: `WatchPage::turn_to` starts them on entering
  the tab and stops them on leaving, and `WatchPage::start_boards` opens nothing on another tab.
  Every change of tab goes through `turn_to`. The last known games and positions are kept.
- `WatchPage::hidden` stops the clock tick, the watched game, the followed players' games and the
  boards, and lets the engine know.
- On `ClientEvent::Reconnected`, while the page is shown, `WatchPage::reconnected` retries the
  engine's search, follows the players' games again on the Friends tab, starts the boards on the
  Boards tab, and watches the target or opens the resumable round again. A hidden page opens
  nothing.
- Leaving the Friends tab, by hand (`choose_tab`) or by a broadcast link (`open_broadcast`), stops
  the followed players' games.
- `WatchPage::choose_tab` clears the page's error: a failure belongs to the tab it happened on.
- A change to the player's own game redraws the page, since the lists offer games to watch only
  while none of the player's own is on.

## Consequences
Leaving Watch and coming back reopens every stream and reads the lists again; a game watched
behind another page is not followed. A new stream the page opens must be stopped in `hidden`,
resumed in `shown` and opened again in `reconnected`, or it keeps downloading off screen or stays
dead after a reconnect. Covers fill in just after the Broadcasts tab is first chosen, and
someone who never opens it downloads none. Turning to the Boards tab opens the boards' stream
then: a board seen for the first time shows the starting position until the export answers, and one
seen before shows its last known position until then.

## Where
- `crates/kchess-page-watch/src/lib.rs`: `WatchPage` (`PageView::shown`, `PageView::hidden`)
- `crates/kchess-page-watch/src/page.rs`: `WatchPage::subscribe`, `WatchPage::shown`,
  `WatchPage::hidden`, `WatchPage::reconnected`, `WatchPage::choose_tab`, `WatchPage::turn_to`
- `crates/kchess-page-watch/src/games.rs`: `WatchPage::start_boards`, `WatchPage::stop_boards`
- `crates/kchess-page-watch/src/broadcasts.rs`: `Broadcasts::load`,
  `Broadcasts::want_listed_covers`
