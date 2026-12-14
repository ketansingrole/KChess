# 0912. Choosing the engine changes only the engine path, under the settings writer

Status: Accepted. 2026-12-13.

## Context
`kchess --engine <path>` read the core settings, set the engine path and saved the whole core
block back with `saveSettings`. The read was outside the settings writer, so a desktop change to
a core setting (cloud evaluation, chat, challenges, reviews) saved between the read and the save
was overwritten with the value the command line had read.

## Decision
- `saveEnginePath` changes the engine path alone. It reads, changes and saves under the same
  writer lock as `saveSettings` and `saveDesktopSettings`, so every other setting keeps its
  latest saved value.
- The path is checked as the core settings check it (at most 4,096 characters), and a path the
  engine trust list does not hold is refused exactly as `saveSettings` refuses it.
- The command line chooses its engine through `saveEnginePath`, never by read-modify-write.

## Consequences
A client that changes one core setting should use a call that changes only that setting;
`saveSettings` remains for a frontend that edits the whole block it last read.

## Where
- `crates/kchess-contracts/src/core_api.rs`: `SaveEnginePath`
- `crates/kchess-contracts/src/check/accounts.rs`: `EnginePath`
- `crates/kchess-core/src/facade/settings.rs`: `save_engine_path`
- `apps/cli/src/main.rs`: `with_core`
- `crates/kchess-core/tests/core/settings_backup.rs`
