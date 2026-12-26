# 0382. The analysis board searches afresh each time it asks, and releases the engine only when analysis is turned off

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The analysis board's search runs through `PositionEngine`, which offers `search` (the same request
again changes nothing) and `restart` (search from the start even when it is the search running).
The board asks for a search only when what it shows changed (another position, engine, number of
lines, infinite analysis) or to retry. Between searches the engine may be stopped for many
reasons: the game is over, engine help is paused, a review or a computer game is under way, or
the person turned analysis off. Starting an engine process costs more than a search.

## Decision
- `AnalysisPage::analyse` calls `PositionEngine::restart`, never `search`: every ask searches
  again, since it is made only when something shown changed or a retry is wanted.
- When it cannot search, `AnalysisPage::analyse` stops with `release` only when analysis is
  turned off (`!engine_on`); every other pause, and a finished search already known
  (`Evaluations::settled`), stops the search but keeps the engine warm.
- Leaving the page (`AnalysisPage::detach`) is such a pause: the search stops, and the engine waits
  without searching until the core closes it after its 120 s idle. Leaving once released it, so
  a return within that time paid an engine start.

## Consequences
A new caller of `AnalysisPage::analyse` must call it only when the board's request changed or a
retry is meant, or it restarts a search that was running fine. A change that releases the engine
on a pause pays an engine start each time the pause ends. An engine kept holds its memory (its
network and 128 MB of hash) for those 120 s, beside an opponent's or a review's engine if one runs.

## Where
- `crates/kchess-page-analysis/src/engine.rs`: `AnalysisPage::analyse`, `AnalysisPage::detach`
- `crates/kchess-ui-board/src/position_engine.rs`: `PositionEngine::restart`, `PositionEngine::stop`
- `crates/kchess-page-analysis/src/follow.rs`: `AnalysisPage::follow_app` (the engine pauses
  while this game is reviewed and `analyse` runs only when `paused_for_review` flips)
