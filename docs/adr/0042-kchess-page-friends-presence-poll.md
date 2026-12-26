# 0042. Following polls presence every 20 seconds while it is shown

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Asking who is online is cheap: a small request per fifty players (`PRESENCE_CHUNK`). Pages are kept once opened, so a poll that lasts as long as the page would go on until the app quits, taking turns with the player's other Lichess requests.

## Decision
`FriendsPage::shown` asks for presence at once and starts a timer, held in `_poll`, that polls it every `PRESENCE_EVERY` (20 s). `FriendsPage::hidden` drops the timer and ignores answers still on their way.

## Consequences
The poll's cost grows with the players followed; a costlier presence request would need a slower poll.

## Where
- `crates/kchess-page-friends/src/lib.rs`: `FriendsPage::shown`
- `crates/kchess-page-friends/src/lib.rs`: `FriendsPage::hidden`
- `crates/kchess-page-friends/src/tests.rs`: `a_hidden_page_asks_nobody_who_is_online`
