# 0919. A live move names the position it was made from

Status: Accepted. 2026-12-13.

## Context
A live Lichess move was sent as a game and a move. If the board a player moved on was behind
the game (a second window, a slow stream, a takeback the page had not drawn yet), the core
posted the move anyway. Lichess either refused it as illegal or, worse, played it in a
position the player never saw.

## Decision
- `playOnline` takes an optional `after`: the number of plies the board showed when the move
  was made. The online page always sends it.
- The core keeps, for each live game, the plies its board stream last reported. When `after`
  is given and differs from them, the move is refused before anything is posted, with "The
  game has moved on. Open it to see where it stands." The refusal is not retried.
- When the stream has not reported the game yet, or `after` is missing (an older client), the
  move is sent as before.

## Consequences
- A move from a stale board never reaches Lichess; the player sees the current position
  instead of an illegal-move error or an unintended move.
- The check is only as fresh as the stream: a move Lichess has seen but not yet streamed is
  still caught by Lichess itself.
