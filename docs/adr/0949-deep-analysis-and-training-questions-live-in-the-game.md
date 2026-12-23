# 0949. Deep analysis and training questions are written into the game itself

Status: Accepted, 2026-12-23.

## Context
An unattended analysis and a "find the move" question both belong to a game or a study chapter,
which KChess keeps as PGN, shares with Lichess and exports to other programs. A store of their
own would be lost on every one of those ways.

## Decision
- **Deep analysis** searches one position at a time (`DeepSearch`) and adds each move worth
  following as a variation. The first position compares `Reach::width` moves and each later ply
  one fewer, down to one, so the tree stays readable and its size is known before it starts. A
  move that loses more than 0.15 of winning chances against the best is not followed. Each move
  gets `[%eval score,depth]`, and the last move of a line also gets the score in words. A mate is
  counted from the position after the move, as Lichess counts it, and without a depth; a move that
  mates gets no score.
- It runs on the page that started it, with a `PositionEngine` of its own in the place of the
  usual search. It pauses for a live game, a review, a practice and while the page is away,
  searches the interrupted position again when it may go on, and is undone in one step.
- **A training question** is ChessBase's `[%tqu]` command in the comment of the position asked
  about: language, question, two hints, then each answer's UCI move, what is said when it is found
  and its points. A move not among the answers is taken back. Each hint and each wrong move halve
  the points (`earned`). Quotation marks and brackets in the text are replaced by ones PGN can
  hold.
- While a question waits, the moves, the notes and the engine are hidden, since any of them would
  give the answer away.

## Consequences
Other programs show the variations and evaluations as usual, and those that do not know `[%tqu]`
show it as a command or hide it. Whatever edits a comment must keep the commands it does not know.

## Where
- `crates/kchess-domain/src/trainer/deep.rs`: `DeepSearch`, `Reach`, `NOT_WORTH_FOLLOWING`
- `crates/kchess-domain/src/trainer/questions.rs`: `Question`, `with_question`, `earned`
- `crates/kchess-page-analysis/src/deep_analysis.rs`: `Deep`
- `crates/kchess-page-analysis/src/questions.rs`: `Quiz`
