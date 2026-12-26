# 0702. `cargo xtask engines` fetches Stockfish through the core's installer, and answers a folder that holds the pinned release without building it

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Development (`cargo xtask app`), CI's tests and packaging all need the Stockfish KChess ships, and
CI's tests need Fairy-Stockfish too. KChess already has an installer for Stockfish in the core
(managed Stockfish), which records the release it installed in the folder's `VERSION` file;
`kchess-core`'s `fetch_stockfish` example runs it. Fetching through it means building that
example, which costs a build of `kchess-core`. CI keeps the engines between runs, keyed by their
pins.

## Decision
- Stockfish is fetched by the core's own installer (`cargo run -p kchess-core --example
  fetch_stockfish`), never by a second downloader in xtask, and Fairy-Stockfish is built from its
  pinned source (0559).
- A folder whose program exists and whose `VERSION` names the pinned tag
  (`pinned::stockfish_tag`) is answered as it is, without building the fetcher, so CI's kept
  engines stay cheap.
- Packaging asks for a `release` fetch: the fetcher is built with `--release`, as packaging builds
  everything else, so it reuses that build rather than adding a debug one.
- `cargo xtask engines [--github-env] <folder>` prints `KCHESS_ENGINE_PATH` and
  `KCHESS_VARIANT_ENGINE_PATH`, or with `--github-env` appends them to the file `GITHUB_ENV`
  names, so the job's later steps have them.

## Consequences
The core's installer must keep writing the release tag to `VERSION`, or every run fetches again.
A change to the Stockfish pin changes the tag and the CI cache key, so a kept folder is fetched
anew. A debug and a release fetch build the fetcher separately.

## Where
- `tooling/xtask/src/engines.rs`: `pinned_release_in`, `stockfish`, `run`
- `tooling/xtask/src/app.rs`
- `tooling/xtask/src/package/mod.rs`
- `crates/kchess-core/examples/fetch_stockfish.rs`
- `crates/kchess-core-engine/src/engine/managed.rs`: `VERSION_FILE`
- `.github/actions/engines/action.yml`
