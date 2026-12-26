# 0152. A job restores its Rust cache itself through the repository's action, keyed by the build, and only main saves one

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
- The repository's caches share 10 GB, and main's alone take about 9 (2026-11-20). The Fuzz
  workflow saved six caches of 200 MB from every pull request that ran it, the total reached
  10.7 GB, and GitHub evicted main's: CI's check found no cache and rebuilt everything.
- The release commit's packages saved 3.5 GB of release-profile caches, which pushed main's past
  the limit: GitHub evicted the macOS and Windows `package-fast` caches, and the next packaging pull
  request took 24 to 29 minutes, not 19 (2026-11-30). No run read them: four release commits found
  none, and the tag reuses CI's executables.
- 2026-11-20: rust-cache's environment hash takes every toolchain `rustup toolchain list` shows,
  and GitHub's runner images came with and without a Rust 1.99.1 of their own beside the pinned
  1.100.0: each gave its own key, so a run on the other image restored nothing. #301 turned that
  hash off, which turned the lockfile's off too: one key per job, found whole on every run, so
  never saved again, and a cache that only grew staler. A `key` beside a `shared-key` is ignored
  by rust-cache.
- 2026-12-01: the xtask action restored the check cache with `save-if: false` from inside it,
  which put rust-cache two composite actions deep, where GitHub gives a post step none of its
  inputs: rust-cache read `save-if` as its default `true`. The `changes` job saved the xtask build
  alone as main's check cache (338 MB for 1,067) under check's own key; check found it whole, never
  saved its own, and compiled every dependency twice a run, 12 minutes for 5.5.
- 2026-11-20: the vendored GPUI's build sits between crates of the job's Rust cache, under it
  (`gpui_util`) and over it (`gpui-base`), and Cargo rebuilds a crate when one it depends on
  was built after it. Its cache was keyed by its sources alone, so it outlived the Rust caches that
  new manifests and keys replaced (#301, #307, #309): two hours older than them, it made every job
  rebuild GPUI with both caches found, 2 minutes on each of CI's two longest jobs. rust-cache cleans
  the target folder on a partial match, and a cache's key is never replaced.
- Without one vendor cache shared by nightly cache warming and the installer jobs, Cargo rebuilt
  GPUI and the registry crates that depend on it despite a warm Rust cache.
- 2026-12-26: two runs on main overlapped (51877210178 and 51877212582). The second saved the Rust
  cache, so the first could not; the first had dropped the second's vendored build and saved its
  own. The two found together came from two builds of the same sources, and every job of the app
  failed with "can't find crate for `gpui_kit`", on main and on each pull request.

## Decision
- Every Rust cache goes through `.github/actions/rust-cache`, which removes every toolchain but the
  pinned one before rust-cache hashes them, keeps the environment and lockfile hashes on, and
  takes no `key` beside its `shared-key`.
- A job restores the Rust cache itself; no other action of the repository nests it.
- Only main saves a Rust cache: `save-if` is false or names `refs/heads/main`; the action passes
  its own `save-if` on.
- The release profile's build (`shared-key` of `package`) keeps no cache.
- The vendored GPUI's build has no cache of its own. At the end of a job on main
  `.github/actions/vendor-gpui` moves it to `.vendored-gpui`, which the job's Rust cache keeps
  (`vendored-gpui: true`), and at the start of the next it moves it back when that cache was found
  whole. One archive holds both, so they come from one build whichever run saves it. The Rust
  cache's key holds the vendored sources' hash. Nightly cache warming (`package-cache`) and the
  installer jobs (`package`, `windows-upgrade.yml`'s `build`) share the `package-fast` cache.
- Cache warming (`package-cache`) runs on main's nightly run and on a push to main whose change
  `xtask scope` reports as `rust-caches=true` (what the Rust caches are restored by, ADR 0942), so
  packaging pull requests find a package cache for the new keys the same day.

## Consequences
A new job that builds Rust uses the repository's action with a `save-if` that names main, from the
job itself. A pull request's run never saves, so it builds from main's caches. A release-profile
build always starts cold.

## Where
- `.github/actions/rust-cache/action.yml`
- `.github/actions/vendor-gpui/action.yml`
- `tooling/xtask/src/check.rs`: `empties_rust_caches`
- `tooling/xtask/src/workflows.rs`: `RUST_CACHE_ACTION`
- `tooling/xtask/src/workflows.rs`: `caches_saved_from_any_branch`
- `tooling/xtask/src/workflows.rs`: `caches_not_keyed_by_the_build`
- `tooling/xtask/src/workflows.rs`: `rust_caches_nested_in_action`
- `tooling/xtask/src/workflows.rs`: `no_action_nests_the_rust_cache`
- `tooling/xtask/src/workflows.rs`: `only_main_saves_a_rust_cache`
- `tooling/xtask/src/workflows.rs`: `rust_caches_are_keyed_by_the_build`
- `tooling/xtask/src/workflows.rs`: `the_release_profile_keeps_no_rust_cache`
- `tooling/xtask/src/workflows.rs`: `vendor_builds_apart_from_their_rust_cache`
- `tooling/xtask/src/workflows.rs`: `vendored_gpui_is_kept_in_its_jobs_rust_cache`
- `tooling/xtask/src/workflows.rs`: `the_vendored_build_goes_into_the_rust_cache_and_back_with_its_dates`
- `tooling/xtask/src/workflows.rs`: `fast_packaging_reuses_the_warmed_vendor_build`
