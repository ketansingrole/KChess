# 0336. A saved engine path must have been picked by the person, downloaded by KChess or already saved

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The core runs whatever executable the settings name as the engine. A stray or confused settings
write (a bug in a frontend, a half-read file) could otherwise point the core at any executable.
A client holding the profile's `core.token` is this user and is trusted like them
(`docs/shared-core.md`), so no check can be a boundary against it.

## Decision
`persist_settings` refuses a new, non-empty `engine_path` unless `is_trusted_engine_path` accepts
it: a path the person chose in a file dialog (sent with `trustEnginePath`), or KChess's own
downloaded engine. A path already saved stays accepted.
The second engine's path (`second_engine_path`) is held to the same rule. The refusal asks the person to choose the
executable with the file picker.

## Consequences
A frontend that sets an engine path must send `trustEnginePath` first, from a file dialog. The
check guards against mistakes, not against a client with the token.

## Where
- `crates/kchess-core/src/facade.rs`: `Core::persist_settings`
- `crates/kchess-core-engine/src/engine/search.rs`: `is_trusted_engine_path`
- `crates/kchess-page-analysis/src/second_engine.rs`: `choose`
- `crates/kchess-page-settings/src/engine.rs`: `SettingsPage::choose_engine`
- `crates/kchess-core-engine/src/engine/status.rs`: `EngineTrust` (the managed engine, or a path
  the person picked in the native file dialog this session, or one already saved)
