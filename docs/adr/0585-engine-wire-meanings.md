# 0585. Engine lines are scored from White's side, an analysis sends its history, and the engine status's empty fields have a meaning

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The engine area's wire types cross the core's socket to every frontend, and the wire schema
holds their shapes only (ADR 0558), so a frontend cannot tell from it whose side a score is
from, what an empty field means, or which fields must agree with each other. The engine counts
repetitions only from the moves that led to a position, and Lichess describes a registered
engine in its own units and keys.

## Decision
- `EngineLine::cp` and `EngineLine::mate` are from White's side, as Lichess shows them: `mate`
  is positive when White mates and negative when Black does; `cp` is present only when there is
  no forced mate. `rank` is 1 for the best line. `BestLine::score`, by contrast, is for the side
  to move (ADR 0105).
- `AnalysisRequestFields::root_fen` with `moves` gives the history: the moves played from the
  root must reach `fen`, so the engine counts repetitions.
- `AnalysisRequestFields::beside` asks the second engine the settings name
  (`CoreSettingsFields::second_engine_path`) to search the position too. Its reports carry
  `AnalysisUpdate::beside` and the request's client, and each engine says for itself when it is
  done or has failed. Without a second engine, for a variant or for a Lichess engine, the request
  is an ordinary one.
- `EngineStatus::path` is empty when the bundled engine is the one in use (`bundled`), and
  `identity` (which changes when the executable's file changes) is set only on a ready engine.
  `EngineManaged::version` is the release tag recorded at download (such as `sf_17.1`), and
  `bytes` is 0, and left out, when nothing is downloaded.
- `LichessEngine` carries no secret: the provider secret stays in the core. `max_hash` is in
  MiB, and `variants` holds Lichess's variant keys, where `chess` stands for both standard chess
  and Chess960. `here` means this profile serves it.

## Consequences
A frontend that shows a score from `EngineLine` must turn it to the side it shows; one from
`BestLine` already is. A request that sends `moves` must send the `fen` they reach. A change to
any of these meanings changes every frontend without changing the wire schema.

## Where
- `crates/kchess-contracts/src/types/engine.rs`: `EngineLine`, `BestLine`, `AnalysisRequestFields`, `AnalysisUpdate`, `EngineStatus`, `EngineManaged`, `LichessEngine`
- `crates/kchess-core-engine/src/engine/status.rs`
- `crates/kchess-core/src/facade/engine.rs`
