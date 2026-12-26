# 0911. A check for a game in progress leaves an open seek or challenge alone

Status: Accepted. 2026-12-13.

## Context
Every client of the shared core asks whether a game is in progress (`resume_online`) when it
opens the online page and again after it reconnects. When Lichess reports no game, the check
used to end the online session, and ending a session cancels its seek stream and withdraws its
pending challenge. A second window opening the online page, or a window reconnecting to a core
that kept running, therefore withdrew a seek or challenge another window was waiting on. The
online game already keeps a seeking board seeking when a check ends with no game
(`Run::read_connection`, `Shared::checked`); only the core broke that.

## Decision
- When the check finds no game while the session waits for an opponent
  (`State::waiting_for_opponent`: a seek or a pending challenge and no live game), the core
  records the check as verified, reports the game lane idle under the same epoch, and keeps the
  session: no seek, stream or challenge is cancelled.
- Otherwise the check ends the session as before (ADR 0693).

## Consequences
A client that did not start the seek still learns nothing of it from the check: the core does
not yet publish a seeking state. Giving every client one shared view of the session is phase 3
of the architecture plan.

## Where
- `crates/kchess-core-lichess/src/lichess/online/session/sessions.rs`: `OnlineSession::resume`
- `crates/kchess-core-lichess/src/lichess/online/state.rs`: `State::waiting_for_opponent`
- `crates/kchess-core-lichess/tests/lichess/lichess_online.rs`
- `crates/kchess-domain/src/online_game/shared.rs`: `Shared::checked`
- `crates/kchess-domain/src/online_game/events.rs`: `Run::read_connection`
