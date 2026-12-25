# 0961. A cloud container starts from main's build

Status: Accepted, 2026-12-25

## Context
Every cloud agent session is a fresh clone with an empty `target/`. Its first `cargo xtask` compiled
xtask and its dependencies (3 minutes on 4 cores, twice only to print the help), and its first
`check-fast` compiled every dependency again for Clippy and again for the tests. GitHub's Actions
caches, which hold the same builds, can only be read from inside a workflow.

## Decision
The Cloud build workflow builds what `check-fast` builds, every night and when the dependencies'
inputs change on main, and keeps `target/` as an artifact for a week. `tooling/cloud-build.sh`
unpacks the newest. Cargo tells a stale crate by its path and its files' times, so:

- the workflow builds in `/home/user/KChess` with Cargo and the toolchain under `/root`, where the
  containers have them;
- it builds from files dated 2000, and the script dates so every file that is as it was in the built
  commit and every other to now, so exactly the crates that changed since are built again;
- KChess's own programs are left out: two thirds of the size, and Cargo links again those a run needs.

Only runs on main by this repository are read: a pull request, a fork's too, can upload an artifact
of the same name.

It is a command an agent runs before its first build, not a session hook: a hook would hold every
session's start for it, the ones that build nothing too.

## Consequences
The containers' checkout path, home and Ubuntu release are written into the workflow; if one moves,
the build is still correct but nothing is reused.

## Where
- `tooling/cloud-build.sh`
- `.github/workflows/cloud-build.yml`
