# 0555. Every file the build downloads is pinned by version and SHA-256 in one list that a weekly check compares with upstream

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The builders download tools and libraries from GitHub: appimagetool and the AppImage runtime,
Fairy-Stockfish's source, libvosk for each platform, asc for the App Store workflows, and the
Stockfish KChess ships. Left to itself, appimagetool fetches the moving `continuous` release of
the runtime it puts at the front of every AppImage (the launcher that mounts the app and starts
it) on every build, unverified, unless `--runtime-file` names one. Upstream releases move on their
own schedule: the newest official prebuilt libvosk is 0.3.45 for Linux and Windows (Dec 2022) but
0.3.42 for macOS (May 2022). Stockfish's macOS release serves one universal build for both Apple
silicon and Intel, so the shipped release names the same asset twice.

A release asset changed upstream after it was checked would otherwise be signed into a KChess
package unseen. The shipped Stockfish release was checked on 2026-11-06 against the files GitHub
served.

## Decision
`tooling/xtask/src/pinned.rs` holds a `Pin` (repository, version, file, SHA-256, and whether it is
a release asset or a commit archive) for every such download, and `all` lists each with the file
that keeps it: asc's pins are also written in `.github/actions/install-asc/action.yml`, and the
shipped Stockfish's in `crates/kchess-upstream/src/stockfish.rs`, which the core installs at run
time; `stockfish` makes one pin per distinct asset. The builders fetch only through
`util::pinned`, which refuses any other bytes. The AppImage is built with `--runtime-file` set to
the pinned runtime, and `appimagetool` runs the pinned tool with `--runtime-file` so it downloads
nothing, and with `APPIMAGE_EXTRACT_AND_RUN=1` because CI runners have no FUSE: the tool runs from
its own extracted files. asc is pinned here, though xtask never downloads it, so the check covers it.
`cargo xtask pins --check`, run weekly by the Pins workflow and never in CI, asks upstream whether
a newer release is out and opens one issue when a pin is behind. CI keys its engine cache on
`pinned.rs` and on the shipped Stockfish's pin.

The shipped Stockfish's pin (`SHIPPED`, a `PinnedRelease`) holds the release tag and, per platform
and architecture, the asset name and its SHA-256, as plain data that `cargo xtask pins --check`
reads too; a download that does not match is refused instead of being packaged.

## Consequences
A pin moves only in a reviewed pull request, which CI packages and tests, and moving one renews
the engine cache. Each libvosk pin follows its platform's newest release, so macOS stays on 0.3.42
until upstream publishes a newer one. A download added to the build without a pin here escapes
both the digest check and the weekly check.

The Pins workflow runs `cargo xtask pins --check` and `.github/workflows/ci.yml` never does, so an
upstream release cannot turn a pull request red.

Moving the shipped Stockfish to a newer release means updating the tag and every digest together.

## Where
- `tooling/xtask/src/pinned.rs`: `Pin`, `Source`, `APPIMAGE_RUNTIME`, `VOSK_MACOS`, `stockfish`, `all`
- `tooling/xtask/src/package/linux.rs`: `appimage`, `appimage_with`, `appimagetool`
- `tooling/xtask/src/pins.rs`
- `tooling/xtask/src/util.rs`: `pinned`
- `.github/workflows/pins.yml`
- `.github/actions/engines/action.yml`
- `tooling/xtask/src/voice.rs`: `stage` (libvosk fetched through `util::pinned` and cached in
  `target/vosk`; a digest mismatch stops the build)
- `crates/kchess-upstream/src/stockfish.rs`: `PinnedRelease`, `SHIPPED`
