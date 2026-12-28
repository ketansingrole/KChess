# 0093. Tests run under cargo-nextest, but the app's under `cargo test`, and no doctests run

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
cargo-nextest runs every test in its own process and every test binary at once, where
`cargo test` runs one binary at a time: on 2026-11-06 the core's tests took 7 s under nextest
against 19 s. The app's tests are one binary, so nextest gains no parallelism there, and each test
in its own process starts GPUI afresh: its 546 tests took 60 s under `cargo test` and 74 s under
nextest. The workspace has no doctests (`boundaries` refuses a doc-comment code block), and
`cargo test --doc` compiled every library again to run nothing, 34 s of CI's check job (measured
2026-11-10).

## Decision
Tests run under nextest (`.config/nextest.toml` holds its profiles): the one installed, as CI does,
else on Linux and macOS a pinned release that `check` and `check-fast` download into
`target/nextest` (2026-12-25: fresh cloud containers never had it). Only without either do they run
under `cargo test`. The app's always run under `cargo test`. Doctests are not run.

## Consequences
A change that makes the app's tests several binaries, or GPUI cheap to start, should measure
nextest for the app again. A doctest would never run, so an example is written as a `#[test]`
instead.

## Where
- `tooling/xtask/src/nextest.rs`: `program`
- `tooling/xtask/src/check.rs`: `nextest`
- `tooling/xtask/src/check.rs`: `test_commands`
- `tooling/xtask/src/check.rs`: `tests`
- `tooling/xtask/src/boundaries/doctests.rs`: `no_doc_comment_holds_a_doctest`
