# 0112. The puzzle session decides in the domain, and a host reply counts only while its token is current

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Puzzle training waits on host calls (downloaded puzzles, `puzzleNext`, `puzzleSolve`,
`puzzleReplay`, `puzzleById`) whose replies can arrive after the player has moved on: another
puzzle shown, the selection changed, the tally reset or a replay ended. A late reply that is
applied shows the wrong puzzle or counts a result twice.

## Decision
`PuzzleSession` is a state machine in `kchess-domain`. Each step returns a `Step` whose `Call`
the host runs, and the host hands the settled reply back with the call's `Resume` token. The
token carries the load generation, the session version, the attempt key and the selection; a
reply counts only while the generation, attempt and selection are still current. A reset bumps
the session version: the result of the puzzle still shown is then told under it and moves the
rating, but stays out of the new tally. The host passes its calendar day so an attempt ending in
the step is logged with it.

## Consequences
Every frontend gets the same rules by holding the session. Anything that makes earlier replies
obsolete must bump the load generation; what only empties the tally bumps the session version.

## Where
- `crates/kchess-domain/src/trainer/puzzle_session.rs`: `PuzzleSession`, `Resume`, `Session::load_settled`, `Session::report_settled`
