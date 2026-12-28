# 0382. The analysis board keeps a search running until its request changes, and releases the engine only when analysis is turned off

Status: Accepted. Recorded from code comments, 2026-12-11; changed 2026-12-25 to keep the running search.

## Context
The analysis board's search runs through `PositionEngine`. The board asks after every edit of the
game, because an edit may have changed the position. Until 2026-12-25 every ask searched from the
start, so a note, an arrow or a `!?` threw away the search of the position it was about: 21 typed
characters started 21 searches. Between searches the engine may be stopped for many
reasons: the game is over, engine help is paused, a review or a computer game is under way, or
the person turned analysis off. Starting an engine process costs more than a search.

## Decision
- `AnalysisPage::analyse` calls `PositionEngine::search_unless_running`: a request equal to the one
  running changes nothing; one that failed or was interrupted is searched again. While the first
  engine searches, or has answered and the second still searches, the search counts as running.
- `PositionEngine::restart` is private, so no page can restart an equal, running search by
  accident. The ways to do it on purpose are `retry` and `disown` before the next ask.
- `AnalysisPage` disowns its search where the request can look the same but the search behind it may
  be gone or stale: settings changed (the engine's path is not in the request), the core
  reconnected, the live-game pause changed, another game was loaded. The core may already have
  stopped the search in the first three, and its interrupted report can arrive after the ask.
- `PositionEngine::search`, which Books, Broadcasts and guess-the-move use, is stricter: the same
  request is never searched again, even after a failure, because those pages offer a retry.
- When it cannot search, `AnalysisPage::analyse` stops with `release` only when analysis is
  turned off (`!engine_on`); every other pause, and a finished search already known
  (`Evaluations::settled`), stops the search but keeps the engine warm.
- Leaving the page (`AnalysisPage::detach`) is such a pause: the search stops, and the engine waits
  without searching until the core closes it after its 120 s idle. Leaving once released it, so
  a return within that time paid an engine start.

## Consequences
`AnalysisPage::analyse` may be called after any change. A new event that can stop or outdate a search
without changing its request must call `analyse_afresh`, or the board can be left on an
interrupted search. A second engine that failed is not tried again while the first still searches.
A change that releases the engine on a pause pays an engine start each time the pause ends. An
engine kept holds its memory (its network and 128 MB of hash) for those 120 s, beside an opponent's
or a review's engine if one runs.

## Where
- `crates/kchess-page-analysis/src/engine.rs`: `AnalysisPage::analyse`, `AnalysisPage::detach`
- `crates/kchess-ui-board/src/position_engine.rs`: `PositionEngine::search_unless_running`,
  `PositionEngine::disown`, `PositionEngine::retry`, `PositionEngine::stop`
- `crates/kchess-page-analysis/src/follow.rs`: `AnalysisPage::follow_app` (the engine pauses
  while this game is reviewed and `analyse` runs only when `paused_for_review` flips)
