# 0656. The app's log never fails the app, and a failure nobody returns is logged with its cause and caller

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The app writes its log to stderr and to the profile's `logs/kchess.log`, which Settings exports as
diagnostics. Writing can fail: the disk is full, the folder is gone, stderr is closed (a terminal
closed under a running app, where `eprintln!` panics). A failure while logging that was itself
logged would recurse into the log.

Elsewhere many results are dropped on purpose with `let _ =`, losing why something failed. Zed
keeps these through `log_err`. A `CoreError` writes its cause (`CoreError::detail`) only in its
alternate form (`{:#}`), as does an error chain.

## Decision
- `write` writes to stderr with `writeln!`, ignoring a failure, never with `eprintln!`, and ignores
  a failure to append to the file: it neither stops the app nor logs it.
- `ResultExt` turns a result nobody returns into an `Option`, logging the error with the file and
  line of the caller (`#[track_caller]`): `log_err` as an error, for a failure that needs
  attention; `warn_on_err` as a warning, for one the app recovers from (a leftover file, a cache
  it rebuilds).
- `dropped` writes the error with `{:#}`, so its cause stands beside its message.
- `kchess-updater` has its own `ResultExt::warn_on_err`, which logs with the caller's file and
  line as the app's does, since the updater cannot depend on the app crate; it uses it for
  failures it recovers from (a leftover file or folder).
- `IoResultExt::ok_if_missing` treats a removal whose target is already gone as success. It is in
  `kchess-host`, so the app, the updater and the core's crates read it by one rule.

## Consequences
A failure of the log itself is invisible. Code that drops a result should go through `ResultExt`
rather than `let _ =`, choosing the level by whether the app recovers. An error type whose
`Display` hides its cause outside the alternate form still shows it in the log.

## Where
- `crates/kchess-ui-app/src/log.rs`: `write`, `ResultExt`, `dropped`
- `crates/kchess-contracts/src/error.rs`: `CoreError`
- `crates/kchess-updater/src/log.rs`: `ResultExt`
- `crates/kchess-host/src/disk.rs`: `IoResultExt`
