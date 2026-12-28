# 0928. A client joining a live game starts no recovery

Status: Accepted. 2026-12-13.

## Context
Every window and the CLI ask `resumeOnline` when they start, so that the core knows whether a
game is in progress before it allows assistance. When no check was running, each such call
began a new recovery: it showed "Checking Lichess for an ongoing game" in every window, which
pauses assistance, asked Lichess for the games in progress, and attached the game again, which
reopened the account's event stream and the game's stream. A second client joining a live game
therefore disturbed the game the first was playing.

## Decision
- `resumeOnline` answers with the attached game, without asking Lichess, when the core is
  attached to a live game whose event and game streams are running, whose last game report is
  connecting, connected or reconnecting, and whose recovery and accounts are verified.
- Otherwise it checks as before: a game that was left, a lost stream, a login that is needed,
  or an unverified recovery are all looked for on Lichess again, and overlapping checks still
  join one another (ADR 0920).
- The core keeps the game's latest full report with its latest state merged in, and sends it
  again as an online event when it answers this way, so the joining client learns the
  players, clock and moves at once instead of at the next move. A game told again as it
  stands plays no move and raises no alert in a client that already follows it.

## Consequences
- Running the CLI during a game, or a window reconnecting to the service, neither pauses
  assistance nor reconnects the game.
- A stream that has silently died but still reports itself connected is not checked again by a
  joining client; its keep-alive, the computer moving
  ([0157](0157-lichess-asked-one-thing-at-a-time.md)) and reconnection remain what notices it.
