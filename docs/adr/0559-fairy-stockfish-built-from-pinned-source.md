# 0559. Fairy-Stockfish is built from its pinned source, for the app's macOS minimum, with Git's Bash and MinGW on Windows

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Fairy-Stockfish is the engine that analyses Lichess's variants (Crazyhouse, Atomic, Antichess,
Horde, King of the Hill, Racing Kings, Three-check). Its last binary release (2021) has x86-64
builds only and none for macOS, so a release cannot be downloaded for every machine KChess runs on.

Its Makefile compiles for macOS 10.14, which the SDK's libc++ no longer supports: it warns on every
file. A later commit could set the macOS target some other way, and the build would silently go
back to the old target.

On Windows the Makefile calls `uname` and POSIX shell commands. A plain `bash` on a Windows PATH
may be `System32\bash.exe`, which starts WSL rather than a shell on the Windows side. `make -C`
cannot open the verbatim path (`\\?\D:\…`) that `canonicalize` gives.

## Decision
`cargo xtask fairy-stockfish` (and the app and engines commands, which call it) builds the commit
pinned in `tooling/xtask/src/pinned.rs`: GitHub's archive of it is checked against its SHA-256,
cached in `target/fairy-stockfish`, built with `make` and staged in `target/fairy-stockfish/bin`,
where a development build of the app finds it, with its license beside it.

- It is built without a neural network (`nnue=no`, the Makefile's default), so the build downloads
  nothing else.
- `ARCH` is `apple-silicon` on Apple Silicon and `x86-64-modern` (64-bit x86 with SSE4.1 and POPCNT)
  on any x86-64; other machines get an error.
- Every `-mmacosx-version-min=` in the Makefile is rewritten to the app's own minimum
  (`MACOS_MINIMUM` in `tooling/xtask/src/package/mod.rs`); a Makefile that names none is an error.
- The stamp beside the program records the commit and that macOS minimum, so changing either
  rebuilds.
- On Windows, `mingw32-make ... COMP=mingw` runs in Git's Bash, found from `git --exec-path`
  (`<Git>/mingw64/libexec/git-core`, so Bash is `<Git>/bin/bash.exe`), falling back to `bash`.
  MinGW's g++ and make on the Windows runners' PATH build a program that needs no MinGW DLLs. The
  source path is passed without its `\\?\` prefix and with forward slashes.
- `make` is given the source folder with `-C`, since `run_with` runs in the repository.

## Consequences
A new pinned commit must still name `-mmacosx-version-min=` in its Makefile, or the rewrite must
change. Building needs a C++ toolchain on every developer machine and CI runner, and Git for
Windows on Windows. Changing the macOS minimum or the commit costs a full rebuild.

## Where
- `tooling/xtask/src/fairy.rs`: `build`, `arch`, `target_macos`, `stamp`, `git_bash`
- `tooling/xtask/src/pinned.rs`: `FAIRY_STOCKFISH`
