# 0367. A live Lichess stream reconnects while it makes progress, counting keep-alives and not refused lines

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Online play keeps Lichess streams open (the account's event stream, a game's board stream, a
seek) and reconnects them when they drop. Facts the code cannot show:
- A quiet account's event stream sends nothing but keep-alive blank lines. When only events
  counted as progress, it gave up after a few drops however long each connection had lasted.
- Lichess replays the account's pending challenges and ongoing games on every connect, so a line
  the checks refuse comes back on each connection. Counted as progress, such a connection would
  reconnect about once a second forever.
- A failure for now (`CoreError::is_transient`: no connection, Lichess unavailable or busy) can
  pass; a refused login, a refusal or a missing resource (`ErrorKind::Login`, `Refused`,
  `NotFound`) does not change by reconnecting.

## Decision
- A stream is read with `heartbeats`, so each keep-alive reaches `on_line` and marks the
  connection as having `received` something.
- The first malformed line ends the connection as a failure, and a connection that ended on one
  counts as no progress (`StreamRead::malformed`).
- `listen_loop` resets its counts when a connection received something and ended on no refused
  line. It gives up (`listen_lost`) after more than `MAX_RECONNECTS` connections in a row that
  made no progress for a reason other than a transient failure, or once nothing has been heard
  for `RETRY`'s budget (ten minutes); the wait after a transient failure ends early when the
  computer is back online (`reconnect_wait`).
- When the computer moved ([0157](0157-lichess-asked-one-thing-at-a-time.md), `Connectivity::glance`), a game's and an account's event stream
  is replaced rather than dropped (`read_and_replace`): the old one is read until Lichess has
  answered the new one, so a false alarm loses nothing and shows nothing. A replacement that
  fails for now is tried `TRIES` times with the usual backoff, and one Lichess is too busy for is
  not tried again; then the old one is kept until it ends by itself. What the old one still has is
  read before the new one's first line, so the board never goes back, and a finished game's stream is
  not opened again. A seek is never replaced: reading it is what posts it.
- A stream waiting to reconnect tries at once after such a move, as when the computer is back online
  (`Connectivity::back_online`), at most every `JOINED_SPACING` (15 s).
- Moves close together are heard of ever less often (`Moves`: 5 s doubling to 60 s, back to at
  once after a minute's calm), each stream keeping its own count, and the last is never missed.
- A move whose sending failed without an answer, after the game stream was replaced under it, asks
  for one more replacement (`LiveGame::look_again`): the board waits for a fresh account of the
  game to know whether it was played, and the stream replaced before the failure has none to give.
- A move still being sent when a newly opened game stream shows it played counts as sent
  (`LiveGame::recounted`), so the next one need not wait for an answer that was lost. Only a count
  heard after the sending began says so: an earlier one can be higher, before a takeback.
- `stream_failed` ends listening at once on a permanent kind, reporting `AuthRequired` for a
  refused login and `Disconnected` otherwise.
- `RETRY` (1 s doubling to 60 s, for ten minutes) is also how a transient request elsewhere is
  sent again; a request Lichess answered for good is not.

## Consequences
A change to what counts as progress must keep a quiet but alive stream connected and a stream
that only replays a refused line from reconnecting forever.

## Where
- `crates/kchess-core-lichess/src/lichess/online/session.rs`: `RETRY`, `OnlineSession::read_stream`, `OnlineSession::listen_loop`, `OnlineSession::read_once`, `OnlineSession::stream_failed`, `StreamRead`
- `crates/kchess-core-lichess/src/lichess/online/session/fresh.rs`: `OnlineSession::read_and_replace`, `Fresh`, `TRIES`
- `crates/kchess-core-base/src/connectivity.rs`: `Moves`
- `crates/kchess-core-lichess/src/lichess/client.rs`: `Request::heartbeats`
- `crates/kchess-core-lichess/src/lichess/online/state.rs`: `MAX_RECONNECTS`
- `crates/kchess-core/src/facade/tournaments.rs`
- `crates/kchess-core-lichess/src/lichess/stream.rs`: `reconnect_wait` (shared with the watch feeds,
  ADR 0173), `LineOptions::heartbeats` (passes
  keep-alive blank lines on as empty lines, for a reader that counts them as signs the
  connection is alive)
