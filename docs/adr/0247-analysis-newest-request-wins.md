# 0247. An analysis ends with one final update, the newest request wins, and a late start or stop changes nothing

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A window asks for analysis with `startAnalysis` and ends it with `stopAnalysis`, and the core
runs a connection's calls in any order: a stop sent before a start can land after it. Several
connections (windows) can analyse at once, but the scheduler gives the whole thread budget to one
lease at a time (`EngineContext::lease`). Two connections starting at the same moment would each
find nothing to interrupt and both keep a request, the later one then waiting for the engine
forever behind an infinite analysis.

## Decision
- A request streams `engine:analysis` updates while its lines change, at most every
  `EMIT_EVERY`. A line that comes sooner is held back and sent, with the newest of the others,
  when that time is up, whether or not the engine prints again: Stockfish prints a depth's lines
  together and then nothing for seconds. The task that awaits the search sends every update
  (`Session::streamed`), so none follows the last one.
- A request ends with exactly one final update: `completed` when the search finished,
  `interrupted` when it was superseded or stopped (never completed), or `failed` with the error.
  `start_analysis` returns the request's id at once; the analysis runs on its own task.
- A client numbers its requests (`clientId`, rising). `State::newest_client` holds the newest one
  a start or a stop named; a start naming it or an older one comes too late and is refused as
  aborted, leaving what runs alone. A stop naming a client is remembered even before the
  connection's first start, since that start may be the one it was sent after; a stop naming an
  older client than the search running leaves that search, engine and all, running.
- One `AnalysisEngine` per connection. The newest request wins across connections: starting one
  interrupts every other connection's analysis, whose window starts it again when the person
  returns to it. `Analysis::admit` holds the `admission` lock from reserving the new request to
  interrupting the others, so the two are one step, and a refused request interrupts nothing.
- Variants other than Chess960 go to the bundled Fairy-Stockfish, whatever engine is chosen.
- In `AnalysisEngine::start_pending`, the request's `Finish` is declared after its `Place`, so it
  drops first: the analysis stops being current and its engine's idle countdown starts before
  the next analysis in line may begin.
- `Session::emit` calls the sink after the progress lock is released.
- On the client side, every board that follows one position with the engine, the analysis
  board's included, searches through `PositionEngine`. A new request replaces the search running
  (the core cancels it when the next starts), and only updates for the request asked last are
  kept: `PositionEngine::receive` keeps an `engine:analysis` update only when its `clientId`,
  FEN and context (`context_of`, from the root FEN and moves) match the request and its id is no
  older than the latest kept. A new request resets that latest id, since the core numbers a
  request's updates from 1 again after it restarts.
- Client ids come from `next_client`, one counter (`NEXT_CLIENT`) for every engine search in the
  app, the analysis board's included, so they rise across every view of a window; it starts from
  the wall clock in milliseconds. Every search and every stop names its client id
  (`docs/shared-core.md`, Analysis).
- `stop_analysis` stops only the client named, the last search the view started (none started:
  nothing is sent); a newer search of the window, from this view or another, carries on. With
  `release` the engine goes too; a pause keeps it warm. A failed stop is only logged. Views
  detach the stop's task, since the core tells a late stop from one in time by its client id.
- `PositionEngine::stop` drops the start not yet sent, and its stop reaches the core's search,
  not only its answers. A start dropped because a newer request replaced it is never sent.
- `start_error` shows nothing for a start refused as aborted (another window took the engine, or
  this view asked for something since); any other failure is shown and logged.

## Consequences
A change to starting or stopping must keep a late stop from ending a newer search, a late start
from running, and two simultaneous starts from both holding a request. Reordering the locals in
`start_pending`'s task lets the next analysis start while the previous one is still current.
Whichever window asked last takes the engine from every other window.

A view that keeps its own counter of client ids, or keeps an update without matching its client
id, context and update id, shows lines from a search it no longer asked for.

## Where
- `crates/kchess-core-engine/src/engine/analysis.rs`: `Analysis`, `Analysis::admit`,
  `Analysis::stop_mine`, `AnalysisEngine::reserve`, `AnalysisEngine::start_pending`,
  `AnalysisEngine::stop_client`, `State`, `Session::streamed`, `analyse_remote`
- `crates/kchess-core-engine/src/engine/job.rs`: `Line`, `Place`
- `crates/kchess-ui-board/src/position_engine.rs`: `next_client`, `NEXT_CLIENT`, `context_of`,
  `stop_analysis`, `start_error`, `PositionEngine::restart`, `PositionEngine::stop`,
  `PositionEngine::forget`, `PositionEngine::receive`
