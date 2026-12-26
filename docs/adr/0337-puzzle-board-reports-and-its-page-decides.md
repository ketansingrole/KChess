# 0337. The puzzle board plays one puzzle and reports it; its page keeps score

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
One puzzle board serves Puzzles' Train tab and Practice's mistakes. Scores, Lichess and the next
puzzle differ between those pages, while finding the moves, playing the opponent's replies and
showing the solution do not. The speech model behind spoken moves is costly to load, and a board
outlives each puzzle it shows. Voice can mishear: a "next" taken mid-puzzle would throw the puzzle
away. Showing the solution can begin while the opponent's reply to the player's last move is still
on its timer.

## Decision
- `PuzzleBoard` reports every attempted move, the first verdict (once), the end of the puzzle and
  a spoken "next" as `PuzzleBoardEvent`s, and leaves scoring and choosing the next puzzle to its
  page.
- A solve counts only without mistakes, without the solution shown and without a coach asked: a
  wrong move or the solution shown decides the puzzle as failed at once, and the first verdict
  stands (`PuzzleBoard::decide`). A hint still counts, a coach's nudge (`PuzzleBoard::nudged`)
  does not.
- The board holds its `VoiceMoves` for its whole life, so the speech model is not reloaded for
  every puzzle.
- On a page that takes "next" (`PuzzleBoard::take_next`), voice offers "next" only once the
  puzzle is over, and "hint" only while it is played (`PuzzleBoard::voice_offers`); mid-puzzle the
  page's button skips.
- `PuzzleBoard::show_solution` waits a step while an opponent reply is still pending, and goes on
  from the position that reply leads to.
- The repertoire trainer offers voice only its Show move ("show move", "hint") and Restart line
  ("restart line", "retry", "try again") buttons. It offers no "next", since a finished line goes
  on to the next by itself; Forget mistakes and Save as study stay buttons.
- A rated attempt offers no coach (nudge, why a wrong move fails, why the solution works) until it
  is over (`coach_allowed`): outside help on a puzzle that counts for a rating is cheating. While
  solving, the coach is asked from the position on the board and the solution moves still to
  play, since a long puzzle may be several moves in.

A coach's nudge is counted (`PuzzleBoard::nudged`) only when its answer is shown: the explainer
runs its `OnAnswer` on a told answer alone, so a refused or failed request costs the player
nothing.

## Consequences
A page that needs another scoring rule changes the page, not the board. Making `VoiceMoves` per
puzzle reloads the speech model on every puzzle. Offering "next" mid-puzzle lets a misheard word
skip a puzzle.

## Where
- `crates/kchess-ui-board/src/puzzle_board.rs`: `PuzzleBoard`, `PuzzleBoardEvent`, `PuzzleBoard::decide`, `PuzzleBoard::voice_offers`, `PuzzleBoard::show_solution`
- `crates/kchess-ui-board/src/ai.rs`: `OnAnswer`, `Explainer::ask`
- `crates/kchess-page-puzzles/src/panel.rs`
- `crates/kchess-page-practice/src/repertoire/drill.rs`: `Repertoire::voice_offers`
- `crates/kchess-page-puzzles/src/panel.rs`: `coach_allowed`, `coach_block`
