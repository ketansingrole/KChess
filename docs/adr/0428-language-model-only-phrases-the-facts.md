# 0428. A language model only phrases the facts it is given, and a reply that names anything else is refused

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
KChess gives a free one-line reason for a reviewed move and a free clue for a puzzle, worded from
the facts `tactics.rs` reads from engine lines. When someone asks for more, a language model
writes it. A model left to itself calculates its own variations and names moves, squares and
tactics that the lines never showed. A puzzle hint that names the move, or its squares, gives the
puzzle away. `tactics.rs` detects forks, pins and hanging pieces only: skewers, discovered
attacks, deflections, decoys and in-between moves are never among its facts.

## Decision
- The model only phrases. Each request (`Brief`) carries the instructions, an input built from
  the facts, and what the model may say (`Allowed`): the moves and pieces (`Nf3`, `exd5`, `Ke8`,
  without check marks) and squares of the positions and lines it was given, which of fork, pin
  and mate the facts hold, and the secret squares and moves that must stay unsaid.
- `check_reply` refuses a reply that names a move, piece or square outside them, a secret, or a
  word for a tactic the facts do not hold. A move written from square to square (`e2-e4`, `e2e4`)
  is never as the facts write it, so it is refused; two joined squares that are not on one file
  (the `a2-g8` diagonal) are read as squares. Words for skewers, discovered attacks, deflections,
  decoys and in-between moves are always refused, because they are never detected. The core asks
  once more with a reminder, then refuses with `Unverified`.
- A hint (`nudge_brief`) gives the model the idea alone, never the moves; the first move of the
  solution, its from and to squares, are secret. A puzzle's clue names the idea without the moves.
- Why a wrong puzzle move fails (`wrong_brief`) leaves the better line out of the input, so the
  model is never handed the answer it may not say, and its first move is secret. A reply line
  that wins nothing (no material, no tactic, no mate) is left out too: it is no reason, and the
  model would have to invent one.
- `named_moves` finds the moves an answer names, for showing the position each reaches. A move
  written in more than one line is read as the next move of the line the move before it came
  from; else the earliest of that line still to come; else the earliest in the first line that
  has it. Words that name no move of the lines are left alone.
- `MoveRequest` leaves out a mate score that is absent rather than writing null: the request's
  contract has no null.

The app hands `named_moves` the lines an explanation was given in the order best line, then the
position's moves, then the played move with its refutation (`given_lines`): a move a reply names
on its own is most often the one it recommends, so the better line is read first. `said` lays the
answer out word by word, each word its own element, so a named move can carry its own position
preview and the text still wraps.

## Consequences
An explanation can never be richer than the facts: a real skewer goes unnamed, and a reply that
mentions one is refused even when true. Detecting a new tactic in `tactics.rs` means crediting it
in `Allowed` and lifting its words from the refused list. Any new brief must keep its secrets out
of its own input.

## Where
- `crates/kchess-domain/src/coach.rs`: `Allowed`, `Brief`, `check_reply`, `named_moves`,
  `nudge_brief`, `wrong_brief`, `clue`, `MoveRequest`
- `crates/kchess-core/src/facade/ai.rs`
- `crates/kchess-ui-board/src/ai.rs`: `said`
- `crates/kchess-ui-board/src/ai.rs`: `given_lines`, `said`
