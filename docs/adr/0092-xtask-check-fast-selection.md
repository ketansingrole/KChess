# 0092. `check-fast` tests every package a changed file can reach

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
`check-fast` runs only the tests of what changed since main (committed or not), and each time it
chose too little a red CI run followed. 2026-11-07: committing the release key
(`apps/gpui/update-key.pub`, read by `include_str!`) ran no tests, and CI found four the key
broke; dropping kchess-electron-legacy took the notices' only `windows-sys` row while the app
still shipped it, `check-fast` passed and CI's notices check failed. 2026-11-10: a change to
`.cargo/config.toml`, `rust-toolchain.toml` or `.config/nextest.toml` alone ran nothing, and one to
`vendor/gpui` tested the vendored crate instead of the app that builds it. 2026-11-11: an edit
to `.github/dependabot.yml` or `.config/hakari.toml`, both read by the workspace hack's check,
reported that no change reached the build.

A clone without `origin/main` made `check-fast` diff only the uncommitted changes, say "No Rust
changes since main." and pass without a test.

## Decision
Any file inside a package counts as a change to that package (`include_str!`, `build.rs` or a test
may read it), found by its nearest `Cargo.toml`. A changed package runs its tests and those of
every workspace member that depends on it, directly or not; a vendored crate runs its dependents',
and a crate outside the workspace (`fuzz/`) none. The workspace's manifest and lock, the
toolchain, nextest's profiles, anything under `.cargo/` and Cargo's macOS runner
(`tooling/macos-dev-runner.sh`, which starts every test binary) run every test; rustfmt's and
clippy's settings run only the lints. xtask's tests run for a change to any workflow or action
(`every_workflow_step_parses_in_bash`) and to any Rust source under `apps/`, `crates/` or
`tooling/`, which they read. Each other step runs when a file it reads changed. `check-fast` never
replaces `check` before a push to main.

What changed is measured from where HEAD left `origin/main` (`merge_base`); without `origin/main`
there is no telling, which is refused (asking for `git fetch origin main`) rather than taken as
"nothing changed".

## Consequences
A new file every build reads joins `EVERYTHING`; a check that reads files outside a package says
which (`reads`) so `check-fast` runs it.

## Where
- `tooling/xtask/src/check.rs`: `EVERYTHING`
- `tooling/xtask/src/check.rs`: `READ_BY_XTASK`
- `tooling/xtask/src/check.rs`: `scope_of`
- `tooling/xtask/src/check.rs`: `select`
- `tooling/xtask/src/check.rs`: `fast`
- `tooling/xtask/src/check.rs`: `a_change_runs_each_step_that_reads_it`
- `tooling/xtask/src/check.rs`: `each_change_tests_what_reads_it`
- `tooling/xtask/src/util.rs`: `merge_base`
- `tooling/xtask/src/util.rs`: `changes_are_measured_from_origin_main_or_refused`
