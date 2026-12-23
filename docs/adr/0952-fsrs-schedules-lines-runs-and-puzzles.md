# 0952. FSRS schedules repertoire lines, endgame runs and puzzles

Status: Accepted, 2026-12-23. Replaces the schedule and the document version of 0425; its line names and bounds stand.

## Context
0425 scheduled repetition with SM-2, whose intervals follow a fixed ladder and one ease per card.
FSRS models how likely a card is to be remembered, and needs fewer reviews for the same recall on
the public benchmark of Anki reviews.

## Decision
- **FSRS-6 with its published default weights**, written in `training/fsrs.rs` and checked against
  values from the `fsrs` crate. The crate itself also trains weights and brings a machine-learning
  framework, which KChess does not need. A card is due when recall is expected to fall to 90%.
- **Two grades.** A drill is finished right ("good") or not ("again"), so there is no "hard" or "easy".
- **A wrong answer is due at once** and a right answer before a card is due leaves it unchanged, as before.
- **Version 2 of the document** keeps each card's stability, difficulty and last review. Version 1
  reads as before: its interval becomes the stability and its ease the difficulty, and its due time
  is kept, so nobody's schedule jumps on the update.
- **Mistake drills keep their own ladder** (each right answer in a row doubles the wait, to 30 days):
  they never used SM-2, and are retired rather than remembered for ever.

## Consequences
An older KChess reads a version 2 document as no schedule. The weights are the same for everyone;
fitting them to one person's reviews would need a log of reviews, which KChess does not keep.

## Where
- `crates/kchess-domain/src/training/fsrs.rs`, `crates/kchess-domain/src/training/repetition.rs`
