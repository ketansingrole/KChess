# 0933. A page draws a session; what the session does lives in kchess-games

Status: Accepted. 2026-12-14.

## Context
Local games had a headless controller (see `kchess_games::controller`). Puzzle rushes, timed
practice, watched games and the analysis engine kept their rules in GPUI pages, where only a drawn
page could exercise them. Three faults had survived there: a practice answer just after time ran
out still scored, a run saved late marked the next run as a personal best, and a position with
fewer legal moves than engine lines was searched again on every visit.

## Decision
- Anything that has an order of events to get wrong becomes a `Controller`: the local game, the
  computer game (0932) and the puzzle rush. It takes inputs with the time and returns effects.
- Anything that only answers questions about its state is a plain type that takes the time as an
  argument: `drill::TimedRun`, `watch::WatchedGame`, `watch::Feed`, `analysis::AnalysisEngine`
  and `analysis::CloudLookup`. Wrapping these in effects would add names and no guarantees.
- Puzzle training and races are left as they were. `PuzzleSession` in `kchess-domain` already
  decides training and ignores late answers, and the race page only shows one answer of Lichess.
- Boards, sounds, timers and dialogs stay in the page.

## Consequences
- These rules are tested without a window, the order-sensitive ones over a hundred seeded runs.
- There is no fallback switch for them, as in 0932.
