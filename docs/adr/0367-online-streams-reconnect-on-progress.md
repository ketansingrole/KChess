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
- `stream_failed` ends listening at once on a permanent kind, reporting `AuthRequired` for a
  refused login and `Disconnected` otherwise.
- `RETRY` (1 s doubling to 60 s, for ten minutes) is also how a transient request elsewhere is
  sent again; a request Lichess answered for good is not.

## Consequences
A change to what counts as progress must keep a quiet but alive stream connected and a stream
that only replays a refused line from reconnecting forever.

## Where
- `crates/kchess-core-lichess/src/lichess/online/session.rs`: `RETRY`, `OnlineSession::read_stream`, `OnlineSession::listen_loop`, `OnlineSession::read_once`, `OnlineSession::stream_failed`, `StreamRead`
- `crates/kchess-core-lichess/src/lichess/client.rs`: `Request::heartbeats`
- `crates/kchess-core-lichess/src/lichess/online/state.rs`: `MAX_RECONNECTS`
- `crates/kchess-core/src/facade/tournaments.rs`
- `crates/kchess-core-lichess/src/lichess/stream.rs`: `reconnect_wait` (shared with the watch feeds,
  ADR 0173), `LineOptions::heartbeats` (passes
  keep-alive blank lines on as empty lines, for a reader that counts them as signs the
  connection is alive)
