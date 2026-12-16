# 0942. A push to main warms the package caches only when it leaves them nothing to restore

Status: Accepted, 2026-12-16.

## Context
Main warms the `package-fast` caches on a push that changes them, not only nightly (ADR 0152,
#1274). That push was any that changed a file the caches are keyed by: Cargo.lock, a manifest,
`.cargo/`, the toolchain, the vendored GPUI or the cache actions. Of the 50 pushes to main before
2026-12-16, 11 did, and each would start a macOS, a Linux and a Windows runner; only one of them,
#1242, changed more than a lockfile or a manifest. GitHub runs short of macOS runners
(ADR 0938), and the repository's caches share 10 GB.

rust-cache's key is `v0-rust-<shared-key>-<system>-<processor>-<environment>-<lockfiles>`, and
it restores by the key without its last part (`src/config.ts` at the pinned commit). The
lockfiles part hashes Cargo.lock, the manifests, `rust-toolchain.toml` and `.cargo/config.toml`.
The environment part hashes the compiler's version and every variable whose name starts with
`CARGO`, `CC`, `CFLAGS`, `CXX`, `CMAKE`, `RUST` or a name in `env-vars`, which here are
`KCHESS_VENDORED_GPUI`, the hash of `vendor/**`, and `KCHESS_PACKAGE_CACHE`.

In 110 green CI runs from 2026-12-11 to 12-16, a packaging job that restored a cache compiled 53
to 88 crates, and no differently when only the lockfiles part was new (57 to 88). On 2026-12-15
#1242 changed 325 files under `vendor/`: the packaging jobs found no cache and compiled 588
crates on Windows and 614 on macOS, 19 to 28 minutes for 8 to 17 and 8 to 22 for 4 to 17, until
the nightly run saved the new cache.

The key is made on each runner from its own compiler and variables, so a job on Linux cannot
name the key macOS or Windows will ask for, and cannot look it up in the repository's caches.

## Decision
`cargo xtask scope` reports `rust-caches=true` only for a change to what a Rust cache is restored
by: any file under `vendor/`, `.github/actions/rust-cache/` or `.github/actions/vendor-gpui/`,
the `channel` of `rust-toolchain.toml`, or a line of a workflow or action that sets a variable
rust-cache hashes by its name.

A new Cargo.lock, manifest or `.cargo/config.toml` reports false: the cache before it is
restored, the build compiles no more than with the same lockfile, and the nightly run saves the
new one.

## Consequences
A push that changes only the lockfile or a manifest starts no runner for the caches. A change of
the key before its last part costs one build from nothing on each system on main, 8 to 28 minutes
of a runner, and the packaging runs that start after it has saved restore the cache.

A change to a workflow's `CARGO_PROFILE_RELEASE_…` variables now warms the caches, which the
file names alone did not show.

What the runner's image changes, a variable of its own or its C compiler, is not in the
repository: the nightly run still saves after it.

## Where
- `.github/workflows/ci.yml`
- `tooling/xtask/src/check.rs`: `empties_rust_caches`
- `tooling/xtask/src/check.rs`: `rust_cache_key_variables`
- `tooling/xtask/src/check.rs`: `scope_report`
- `tooling/xtask/src/workflows.rs`: `main_saves_the_packaging_caches_a_push_leaves_nothing_to_restore`
