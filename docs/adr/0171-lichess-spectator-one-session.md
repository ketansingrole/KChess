# 0171. The spectator runs one watch at a time, its token cancelled in the lock that moves it on

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A viewer watches one game, TV channel or broadcast at a time, and a new watch replaces the
running one. A feed's task, its line-up tasks and its callbacks can still be running after the
watch moved on, and must then report nothing.

## Decision
`Control` holds the running session's number and its `CancellationToken`. `Inner::begin`,
`Inner::stop` and `Spectator::stop_session` cancel the token whenever they move `session` on,
under the same lock, so a cancelled token is a session no longer current: everything that may
still run checks only its token. A feed that ends by a stop or a newer watch is reported as
nothing (`Inner::outcome`), and a panic in a feed's task is a failure the viewer may retry
(`FEED_PANICKED`).

Each client connection has its own `Spectator`, made on first use (`Spectators::mine`), so two
windows watch two channels at once and each one's frames and states go only to its own client
(`HostSink::to`). A client that goes away stops its watch and its games streams
(`Spectators::forget`). A stop names the session it was sent for (`Spectators::stop_mine`), so a
stop sent before a newer watch began, but handled after it, does not end the newer one.

## Consequences
Any new way to end or replace a session must cancel its token under `Control`'s lock. A TV
channel's past games stay in `Control` for the spectator's lifetime, across watches.

## Where
- `crates/kchess-core-lichess/src/lichess/watch/spectator.rs`: `Control`, `Inner::begin`,
  `Inner::stop`, `Spectator::stop_session`, `Inner::outcome`, `Inner::follow_game_once`
- `crates/kchess-core-lichess/src/lichess/watch.rs`: `Spectators`, `Spectators::mine`,
  `Spectators::stop_mine`, `Spectators::forget`, `HostSink`
