# 0020. Tests set KCHESS_* switches as in-memory overrides, never in the process environment

Status: Superseded by [0157](0157-tests-pass-their-switches-in.md). Recorded from code comments, 2026-12-09.

## Context
Since edition 2024 `std::env::set_var` is `unsafe`, because another thread may be reading the environment.

## Decision
`kchess_host::env` keeps overrides in memory, read before the process environment by every read of a switch in the core, the service and the apps; a service process started from this one inherits them through its command (`forward`).

## Consequences
Switches are read only through `kchess_host::env`, and child processes are started with `forward`.

## Where
- `crates/kchess-host/src/env.rs`: `module`
