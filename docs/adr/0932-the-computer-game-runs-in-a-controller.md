# 0932. The computer game runs in a controller, and only its own search can answer it

Status: Accepted. 2026-12-14.

## Context
The computer page decided where each computer move comes from: a player's games, the opening
explorer, a human-like engine or Stockfish, each falling back to the next. Only the last step
checked that the game still waited for that move. An opening lookup that answered after a
takeback or a new game still moved on to the next source: it started an engine search for a
position nobody was playing, and marked the new game as out of its opening, so it stopped
playing from real games.

## Decision
- `ComputerController` (`crates/kchess-games/src/computer.rs`) owns the game and the plan for
  its searches. The page sends it inputs (moves, answers, the clock, engine readiness,
  assistance) and performs the effects it returns; it asks the core nothing itself.
- An answer names the search it is for. One for another search changes nothing.
- The rules stay in `kchess_domain::games::computer`. The page keeps the board, sounds,
  dialogs, voice, and when to save.
- There is no fallback switch. The rules and the saved session did not change, so going back is
  reverting the change, and the earlier path has the fault above.

## Consequences
- A hundred seeded runs with late answers check that the computer never moves in a game that
  has gone on, and never owes a move once every answer has come.
