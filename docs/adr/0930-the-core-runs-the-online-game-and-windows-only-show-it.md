# 0930. The core runs the online game and windows only show it

Status: Accepted. 2026-12-14.

## Context
The core numbered the online game's facts (ADR 0927), but every window still ran its own copy
of the online model beside them, and that copy decided what the window showed. What one window
did (seek, offer a draw, lose the answer to a move) changed only its own copy. Two windows
could disagree, and the online page could write a phase the core did not hold.

## Decision
- `online_game::shared::Shared` in the domain is the one writer of the online game. The Lichess
  session steps it on every game event and connection report, and on what clients ask for: a
  check, a game found or opened, a seek, a challenge sent, leaving, an offer, and a move whose
  answer was lost. Network calls and stream parsing stay in the Lichess session.
- `GameFacts` carries everything about the game that does not depend on the window: also the
  check, the status and connection error, ratings, clocks, the claim and first-move deadlines,
  the rematch and the last game. Each change is one whole snapshot with the next revision.
- A window holds `facts::Watched`, which can only be told a snapshot or that its own check
  began, was answered or was cut off. Sounds, alerts and reading the chat follow from the
  difference between two snapshots.
- Time crosses as what is left when the snapshot is sent, with a sample number. A window sets
  its clock only when the sample changes, so a snapshot about something else never moves it.
- Each window keeps the forms, the ply it looks at, the flipped board, the premove, the painted
  clock, and what it alone measures or is allowed to see: latency, presence polling and chat.
  Challenges keep their own list, which is already sent whole.
- A seek remembers what was on the board. One that is refused gives the finished or
  correspondence game back, and one that ends late does not end the seek that replaced it.
- A window's first snapshot raises no alert and opens no page: that game was already under way.
- A check that finds no game leaves a seek, or a finished game on the board, as it was.
- After a move whose answer was lost, the game is disconnected for every window, and the next
  `resumeOnline` asks Lichess instead of answering from memory (an exception to ADR 0928).
- `KCHESS_ONLINE_GAME_LEGACY` made a window run its own model on the events as before. It was kept
  for one release. It shipped in 2026.12.0 (16 December 2026), 2026.12.1 (16 December) and
  2026.12.2 (19 December), and was removed on 25 December 2026 with the window's own model.

## Consequences
- Old events that arrive late cannot replace a newer game: a snapshot with a lower revision is
  dropped, and the session's epoch still refuses reports from an ended session.
- Checking, disconnected and "the answer to your move was lost" stay separate states, and are
  the same in every window.
- A seek or an offer made in one window shows in the others, which can cancel the seek.
- A window that reconnects to a restarted core keeps the board it showed, paused, until the new
  core has looked for the game.
