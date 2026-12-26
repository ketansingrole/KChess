# 0065. Tests build a workspace binary once per test run, under a lock in Cargo's profile folder

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Tests run other workspace binaries: the scripted engine (`kchess-core`'s `kchess-fake-uci`) for
the app's and the command line's end-to-end tests, and the core service for the command line's.
A fresh `cargo build` is not free of effects: on macOS Cargo copies each binary out of `deps`
rather than linking it (rust-lang/cargo#10060) and deletes the old copy first, on every build.
When the end-to-end tests built in each of their processes, a thousand times a run, one test's
copy of the engine found it gone mid-build ("copy the scripted engine: NotFound", Stress
workflow on macOS, 2026-11-12 and 2026-11-18).

Cargo 1.100 moved test programs from `target/<profile>/deps` to
`target/<profile>/build/<package>/<hash>/out` (2026-11-20); tests that went two folders up from
their own program built the engine into `target/debug/build/kchess-cli` and looked for it where
it never was. `CACHEDIR.TAG` marks only a target folder Cargo made itself; a copied one has none.
Cargo keeps `.cargo-lock` in a profile folder in every version, and `.cargo-build-lock` and
`.cargo-artifact-lock` since 1.100.

A nested build that inherits the variables Cargo sets for the test's own package
(`CARGO_MANIFEST_DIR`, `OUT_DIR`, `CARGO_PKG_*`...) makes build scripts that watch one (ring's)
rebuild for it, and the next outer build rebuild them back (2026-11-10: about 7 s for every test
that built). `cargo llvm-cov` moves the target folder with a flag a nested build does not inherit.

xtask is itself started by `cargo run`, so whatever it builds inherited xtask's own package
variables. A build under xtask and a plain one (a CLI test's nested build of the scripted engine)
then rebuilt ring, kchess-core and its binaries back and forth: the scripted engine kchess-core's
tests were running changed on disk under them, and the warm engine restarted for the new
executable (2026-11-11, in a test of the warm engine since renamed, under `check-fast`).

A test build of the workspace already makes these binaries, with the test hooks (`test-support`)
its features turn on. The nested build of the service has other features, so it compiles
kchess-core, kchess-service and the KChess crates they use again while the tests run: in 18 of 19
green Windows and macOS `headless` logs (2026-12), a test waiting for it was the last to finish.

## Decision
`workspace_binary` builds once per run, under `.kchess-test-builds.lock` in the profile folder,
which every test process of the target folder shares; a stamp file records the run. The run is
nextest's `NEXTEST_RUN_ID` (nextest gives each test a process), else this process alone (`cargo
test` runs a package's tests in one), keyed with the time so a later process given the same ID
builds again. The profile folder is the nearest folder above the test program holding one of
Cargo's lock files (`LOCKS`), not one found by `CACHEDIR.TAG` or a fixed number of folders up.
The build removes the package variables (`is_package_variable`) and passes `--target-dir` for the
folder the test runs from. The returned `Built` holds the lock until dropped, and `copy_to`
copies whole under another name first, so a test starting at the same time never runs half a
copy, and only when the copy differs, as Windows refuses to replace a program that is running.

With `KCHESS_TESTS_USE_BUILT` set, `workspace_binary` starts no build: it uses the binary the test
build left in the profile folder, under the same lock, and a missing one is an error naming it,
never a reason to build. Only the nextest step of the `headless-tests` action (Windows and macOS)
sets it, since its one build of the workspace holds every binary the tests start. Linux `check`
leaves it unset and keeps the nested build, so the tests still start a service built as it ships,
without the test hooks: a service that only works with them fails there.

The command line's tests copy the scripted engine into a folder of each call's own (the process
ID and a counter), because the tests of one test binary run at once in one process, so no test
ever runs or replaces another's half-written copy.

xtask removes the package variables (`is_package_variable`) from its own environment before
anything else (`forget_package_variables`, first in `main`), so what it runs builds as a plain
`cargo` does; `CARGO`, the Cargo that ran xtask, stays.

## Consequences
Callers copy the binary before dropping `Built`. A change to how the profile folder is found must
hold for both Cargo layouts and a copied target folder.

On Windows and macOS no test starts a service without the test hooks; only packaging compiles that
program there. A run that sets the variable must build the packages whose binaries its tests start
(`--workspace`, or `-p` for each), as a leftover binary from an earlier build would pass unseen.

## Where
- `crates/kchess-testkit/src/build.rs`: module docs
- `crates/kchess-testkit/src/build.rs`: `workspace_binary`
- `crates/kchess-testkit/src/build.rs`: `USE_BUILT`
- `crates/kchess-testkit/src/build.rs`: `Built::copy_to`
- `crates/kchess-testkit/src/build.rs`: `run_key`
- `crates/kchess-testkit/src/build.rs`: `LOCKS`
- `crates/kchess-testkit/src/build.rs`: `build_command`
- `crates/kchess-testkit/src/build.rs`: `is_package_variable`
- `apps/gpui/src/e2e/mod.rs`: `engine`
- `apps/cli/tests/cli.rs`: `scripted_engine_in`
- `tooling/xtask/src/main.rs`: `forget_package_variables`
- `.github/actions/headless-tests/action.yml`: the nextest step
- `tooling/xtask/src/workflows.rs`: `only_the_headless_tests_use_the_binaries_their_build_made`
