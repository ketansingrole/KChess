# 0913. A game controller steps on typed inputs and numbers the effects it issues

Status: Accepted. 2026-12-13.

## Context
Each page drove its game model directly and performed the consequences itself: the local page
played a move on `LocalGame`, then chose the sound, saved the session and wrote game history in
the same GPUI handler. Nothing outside GPUI could drive a game, two windows could not be shown
to reach the same result for the same inputs, and a move made on a board that had changed since
the player saw it was played against the new position.

## Decision
- `kchess-games::controller` holds the contract every game controller follows: a `SessionId`,
  a `Revision` that advances only when the game state changes, and `step(input, context)`
  returning an `Outcome` whose effects each carry an `EffectId` (session, revision, index).
- A step's verdict is `Applied`, `Unchanged` (no effects, revision kept) or `Refused` with the
  controller's own refusal type (no effects, revision kept).
- A controller performs nothing itself: sounds, session saves and history writes are effects
  that whoever runs the controller performs, in the order issued.
- A move names the revision its board showed; a move from an older revision is refused as
  `StaleBoard`.
- `LocalController` is the first controller, built on `LocalGame` with the effects the local
  page performs today. The page keeps its own path until the vertical slice switches it over.

## Consequences
Identities that mean different things are different types and cannot be passed for each other.
Controllers can be replayed headlessly and compared effect by effect. A frontend that drives a
controller must keep the last revision it drew and send it with each move.

## Where
- `crates/kchess-games/src/controller.rs`
- `crates/kchess-games/src/local.rs`
