# 0916. The local page drives the local controller

Status: Accepted. 2026-12-13.

## Context
ADR 0913 added `LocalController`, and ADRs 0914 and 0915 gave it an owner and a simulator, but
no window used it. The plan's vertical slice asks for one real page driven by a controller,
with the old adapter still selectable between sessions while the new path proves itself.

The controller path shipped as the default in 2026.12.0 and 2026.12.1 (both 2026-12-16) and in
2026.12.2 (2026-12-19), and `LocalController` has needed no fix since. The legacy path and its
switch were removed on 2026-12-25.

## Decision
- The Over the board page drives a `LocalController`: each move carries the revision the page
  last drew, and the page performs the effects the controller issues (sounds, session save,
  history reset and save) in order.
- A resumed game gets a controller with a new session id (`driver::controlled`).
- Until 2026-12-25, setting `KCHESS_LOCAL_LEGACY` when KChess started selected the legacy path,
  which played on `LocalGame` directly and saved after every action.

## Consequences
A move from a board that has since changed is refused and logged, and an action that changes
nothing saves nothing. Setting `KCHESS_LOCAL_LEGACY` does nothing; going back means an earlier
release.

## Where
- `crates/kchess-page-local/src/driver.rs`
- `crates/kchess-page-local/src/lib.rs`
