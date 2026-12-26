# 0673. The command line follows a core error's advice with its own way to the same fix

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
`kchess-cli` shares the app's profile and reaches the same core. A core error's message is written
for the app: its advice names the app's Settings (to reconnect the Lichess account or set an engine),
which do fix the profile the command line uses, but a person at a terminal may have no app open and
has a command for the same fix. The cause behind a message (`CoreError::detail`) is for the log.

## Decision
`told` keeps the core's message and, for `ErrorKind::Login` and `ErrorKind::NoEngine`, follows it
with the command line's own fix (`kchess-cli login`, `--engine <path>`). Any other error is told as
the core wrote it. When the error carries a detail, the whole error (`{:#}`) is logged as a warning
to stderr through `log`, beside the message.

## Consequences
A new `ErrorKind` with a command-line fix adds its sentence in `told`. The core's messages stay
written for the app; the command line never rewrites them.

## Where
- `apps/cli/src/core.rs`: `told`
- `crates/kchess-contracts/src/error.rs`: `CoreError`
