# 0131. The live game's state keeps only the latest answer to each kind of request

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The core answers the online page's requests in any order. A challenge list read before a
challenge arrived, answered after it, hid that challenge; the list the core pushes is newer than
any read in flight. Each call to stay connected waits for the joined tournaments before naming
an account, so after two quick account switches the first account's stream opened last. A check
for a game in progress is repeated after a reconnect, and an answer about engine help may be
older than a report the core has pushed since.

The core runs the same kinds of request from several windows and tasks at once, and its state
sits behind a blocking mutex.

## Decision
Each kind of request carries a turn: `challenge_reads` (also moved on by every pushed list or
received challenge), `stay_connected_turns`, `ongoing_loading`, `resumes` for `resumeOnline`,
and `assistance_reports` counting the `online:assistance` reports seen. An answer whose turn is
no longer current is dropped.

In the core, an account's challenges are listed one listing at a time
(`Inner::listing_challenges`), so an older answer never lands after a newer one; a newer
attachment supersedes an older one (`State::attach_generation`); the state hook's runs follow one
another (`Inner::state_hook_turn`, `OnlineSession::run_state_hook`); and the assistance last
reported on `online:assistance` (`Inner::assistance_reported`) is held while the next is worked
out and sent, so the reports leave in the order they were true. `State` is never held across an
await.

`OnlineState::refresh_ongoing` with no account connected stops `ongoing_loading` and clears the
games, so an answer from before signing out, like a poll overtaken by a change, cannot bring back
older games or notify their moves.

## Consequences
A new request of one of these kinds, or a push that replaces its answer, must move its turn on.
An answer that arrives late is lost, never merged.

## Where
- `crates/kchess-page-online/src/state/mod.rs`: `OnlineState`, `resume_quietly`
- `crates/kchess-page-online/src/state/challenges.rs`: `OnlineState::stay_connected`, `OnlineState::load_challenges`, `OnlineState::refresh_ongoing`
- `crates/kchess-page-online/src/state/assistance.rs`: `OnlineState::read_assistance`
- `crates/kchess-ui-board/src/testing.rs`: `follow_assistance`
- `crates/kchess-core-lichess/src/lichess/online/state.rs`: `Inner`, `State`
- `crates/kchess-core-lichess/src/lichess/online/session/play.rs`: `OnlineSession::run_state_hook`
