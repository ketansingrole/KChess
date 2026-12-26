# 0384. Guess the move scores a guess against the engine, not only against the move played

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Guess the move plays through a game and the player guesses one side's moves. Scoring only a match
with the move played punishes a player for not repeating a mistake, and rewards nothing for a
guess almost as good as the engine's best. The engine's search is not exact either: separate
searches of the same position differ by about an inaccuracy's worth of winning chances, and a
shallower search can find a move better than its own best.

## Decision
- The move played scores `FULL_POINTS` (`Grade::Master`) when it holds up by today's engines: an
  inaccuracy at worst. Only a mistake or a blunder (`WENT_WRONG`, `Flaw::went_wrong`) costs it its
  full points (`Grade::Played`, scored by its centipawn loss) and lets a guess as good as the
  engine's best score in full instead (`Grade::Better`).
- Any other guess scores by `BANDS`, the centipawns it loses against the engine's best, so a guess
  about as good as the best still scores. A loss below zero (a move the engine finds better than its
  own best) counts as nothing lost. Without the engine only the move played scores.
- Flaws are measured in winning chances, from -1 to 1, on Lichess's curve, with Lichess analysis's
  thresholds (`FLAWS`: 0.3 a blunder, 0.2 a mistake, 0.1 an inaccuracy).
- Centipawn losses are taken after clamping to `CLAMP_CP`: in a won position any move that keeps it
  won is fine. A mate counts as `MATE_CP` less the moves it takes before clamping.
- `Eval` is from the point of view of the side to move: `Mate(n)` is positive when that side mates,
  negative when it is mated, and `Mate(0)` is that side already mated. The engine's lines are from
  White's side and `Eval::for_side` turns them to the guessing side's; every `Evals` field is from
  the guessing side's point of view.
- `judge` compares the guess and the move played as text, both written by
  `position::canonical_uci` in the position they are played from. Comparing the squares alone took a
  rook's move from e1 to h1 for castling short.

## Consequences
Callers of `judge` must pass canonical UCI and evaluations turned to the guessing side. Lowering
`WENT_WRONG` to an inaccuracy would let search noise take the move played's points away. A change to
the curve or the flaw thresholds must keep them Lichess's, so a game's flaws read as Lichess marks
them; the `a_rook_move_is_not_castling` test holds the canonical comparison.

## Where
- `crates/kchess-domain/src/training/guess.rs`: `judge`, `loss`, `flaw`, `WENT_WRONG`, `FLAWS`,
  `CLAMP_CP`, `MATE_CP`, `Eval`, `Eval::for_side`, `Eval::chances`, `Evals`
- `crates/kchess-domain/src/position.rs`: `canonical_uci`
- `crates/kchess-page-practice/src/guess.rs`: `eval_of`
