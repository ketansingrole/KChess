# 0941. Main saves the packaging caches on the push that leaves them nothing to restore

Status: Accepted, 2026-12-16.

## Context
Only main saves a Rust cache (ADR 0152), and a push to main does not package: its pull request
did. So the `package-fast` caches, which `ci.yml`'s `package` jobs and `windows-upgrade.yml`'s
`build` job read, were saved only by main's nightly run.

rust-cache's key is `v0-rust-<shared-key>-<system>-<processor>-<environment>-<lockfiles>`, and
it restores by the key without its last part. The environment part hashes the compiler's version
and every variable whose name starts with `CARGO`, `CC`, `CFLAGS`, `CXX`, `CMAKE`, `RUST` or a
name in `env-vars`, which here are `KCHESS_VENDORED_GPUI`, the hash of `vendor/**`, and
`KCHESS_PACKAGE_CACHE` (`src/config.ts` at the pinned commit). The lockfiles part hashes
Cargo.lock, the manifests, `rust-toolchain.toml` and `.cargo/config.toml`.

In 110 green CI runs from 2026-12-11 to 12-16, a packaging job that restored a cache compiled 53
to 88 crates, and no differently when only the lockfiles part was new (57 to 88). On 2026-12-15
#1242 changed 325 files under `vendor/`: ten packaging jobs that day found no cache and compiled
588 crates on Windows and 614 on macOS, five builds on each, until the nightly run saved the new
cache at 21:40 UTC. They took 19 to 28 minutes on Windows for 8 to 17, and 8 to 22 on macOS for
4 to 17.

The key is made on each runner from its own compiler and variables, so a job on Linux cannot
name the key macOS or Windows will ask for, and cannot look it up in the repository's caches.
GitHub runs short of macOS runners (ADR 0938), and the repository's caches share 10 GB.

## Decision
`cargo xtask scope` reports `cold-caches=true` when the commits since its base change what the
environment part is made of in this repository: any file under `vendor/` or
`.github/actions/rust-cache/`, the `channel` of `rust-toolchain.toml`, or a line of a workflow
or action that sets a variable rust-cache hashes by its name.

On a push to main the `changes` job asks it of the push's commits, and `package-cache`, the job
the nightly run already uses, then builds and saves the `package-fast` and `vendor-package-fast`
caches on macOS, Ubuntu 24.04 and Windows. A push that cannot be read counts as a change: the job
builds only when a cache is not found whole, so it then costs three restores.

A new Cargo.lock or manifest starts nothing: the cache before it is restored, the build compiles
no more than with the same lockfile, and a save on each of those pushes (26 in ten days of
2026-11) would take three runners, one of them macOS, to replace a cache as good. The nightly run
saves it.

`check`, `gpui` and `headless` need nothing: the same push runs them, and each saves its cache
when its key is new.

## Consequences
A change of the key costs one build from nothing on each system on main, 8 to 28 minutes of a
runner, where the nightly run paid it before; any other push starts no runner for this. Packaging
runs that start after it has saved restore the cache: of #1242's five builds from nothing on each
system, the three after its merge.

Of the two before the merge, the pull request's own run still builds from nothing, as no cache
is saved off main; its run in the merge queue no longer packages (ADR 0939). A packaging run
that starts within the half hour the save takes still builds from nothing.

What the runner's image changes, a variable of its own or its C compiler, is not in the
repository: the nightly run still saves after it.

## Where
- `.github/workflows/ci.yml`
- `tooling/xtask/src/check.rs`: `empties_rust_caches`
- `tooling/xtask/src/check.rs`: `cache_key_variables`
- `tooling/xtask/src/check.rs`: `scope_report`
- `tooling/xtask/src/workflows.rs`: `main_saves_the_packaging_caches_a_push_leaves_cold`
- `tooling/xtask/src/workflows.rs`: `a_push_that_cannot_be_read_leaves_the_caches_cold`
- `tooling/xtask/src/release.rs`: `NOT_ON_EVERY_PUSH`
