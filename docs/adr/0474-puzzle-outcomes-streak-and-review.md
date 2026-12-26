# 0474. Puzzle attempts are scored per move locally, counted into a day streak, and missed puzzles return the next day

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A result sent to Lichess is binary: solved or not. Players want more than that from their own
log: whether a hint was needed, whether some moves were found, whether the solution was shown.
The puzzle session keeps a tally while the attempt runs, and the puzzle service stores the attempt
in the log afterwards; if the two judged an attempt differently, the log and the session would
disagree. A puzzle can be solved by a mate other than the scripted one (ADR 0392), which ends it
before every solution move is played. A player's clock can be moved back, leaving logged days
after today. Spaced repetition makes a wrong answer due at once, which would bring a missed puzzle
straight back in the same sitting.

## Decision
- The five outcomes (`PuzzleAttemptOutcome`) are local only; rated Lichess results stay binary.
  Both the session (`puzzle_session`) and the puzzle service classify through the same
  `classify`, so the log and the session agree.
- Each player move is scored by the first try at it, and a mistake does not end the scoring: wrong,
  right, wrong on a 3-move puzzle is 1 found, 2 wrong. A move wrong at the first try counts once,
  however many tries follow. A win is solved or hinted; otherwise a reveal before any wrong move
  is revealed, and an attempt with a wrong move is partial when some move was found, else missed.
- `moves` counts a solve as finding every move of the solution, even when an alternative mate
  ended it early; moves never tried (shown, or left) count as neither found nor tried.
- The day streak counts consecutive calendar days with a solve (solved or hinted). The current run
  ends today, or yesterday while today has no solve yet, and is 0 once a whole day was missed;
  unreadable days are ignored, and days after today count toward the best run but end no current
  run.
- `review_card` replays a puzzle's attempts through the repertoire's SM-2 review (ADR 0425), a
  solve answered right and anything else wrong; a puzzle never missed has no card. When the last
  answer was wrong, the card is due one day later rather than at once; solved then, it comes back
  a day later, then six, then further apart.

Choosing a new puzzle on the Train tab (`PuzzlesPage::load_next`) drops the queue of missed
puzzles being reviewed; they stay due, and Home offers them again (`Link::ReviewPuzzles`,
`PuzzlesPage::review`).

## Consequences
Changing `classify` changes both the session tally and what the log stores, and must keep the two
on the one function. Dropping the extra day after a miss brings missed puzzles straight back in
the same sitting. Counting days after today in the current run would let a clock moved back
extend a streak.

## Where
- `crates/kchess-domain/src/trainer/puzzle_progress.rs`: `PuzzleAttemptOutcome`, `Verdict`, `classify`, `moves`, `DayStreak`, `day_streak`, `review_card`
- `crates/kchess-domain/src/trainer/puzzle_session.rs`
- `crates/kchess-core/src/puzzles/attempts.rs`
- `crates/kchess-page-puzzles/src/train.rs`: `PuzzlesPage::review`, `PuzzlesPage::load_next`
