# 0926. The online page reads its phase from the online model

Status: Accepted. 2026-12-13.

## Context
The online page shows one phase (checking, idle, seeking, playing, finished, disconnected).
It derived most of it from the domain's online model, but set "checking" and "idle" itself:
on opening, on a reconnect and when Lichess answered the check. The model already kept
whether a check was under way, so the page had a second copy that could disagree with it,
and any part of the app could write the phase.

## Decision
- The model starts as `Model::starting()`: idle, with a check under way. The page's phase is
  checking exactly while the model is idle and checking, and follows the model's game phase
  otherwise.
- A reconnect is the model's `reconnected` transition: it forgets the old core's session
  numbers and checks for a game in progress if one was being played or sought. Readying a
  challenged game is `preparing`. The page writes no field of the model itself.
- The page no longer writes its phase. `OnlineState::phase()` reads it; the field is private
  to the online state, and only its transitions change it.

## Consequences
- The phase a window shows changes only through the model's transitions, which the domain's
  tests cover without a window.
- A report that the connection is idle no longer ends a check that has not answered, so
  assistance stays paused until Lichess has answered.
