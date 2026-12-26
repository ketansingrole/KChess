# 0745. The release executables archive is unpacked aside and checked whole before any executable is replaced

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Release CI hands the packagers one tar of the Cargo executables and the pinned Stockfish
(`release-binaries-*`, [0374](0374-release-verify-requires-the-commits-push-ci.md)). The tar is
used because it preserves executable bits through GitHub's artifact service, which would reset the
permissions of individual files. An archive always comes from a CI run of the commit being packaged,
so `export` and `restore` agree on what it holds.

## Decision
`restore` unpacks the archive into a staging directory and checks that every expected executable
and both Stockfish files are there before any is moved into `target`.

## Consequences
A failed or partial archive never leaves `target/release` half replaced. A new executable or engine
file must be added to the lists the check reads (`names`, `stockfish_files`).

## Where
- `tooling/xtask/src/package/binaries.rs`: `restore`, `names`, `stockfish_files`
- `.github/actions/restore-release-binaries/action.yml`: the step that runs `restore`
