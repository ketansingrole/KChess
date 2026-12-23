# 0944. Linux packages build on Ubuntu 22.04, and the Snap packs from the same executables on 24.04

Status: Accepted, 2026-12-16. Changes where 0646's Snap gets its executables.
0956 lowers the glibc the AppImage needs to 2.34.

## Context
A Linux program needs at least the glibc of the system it was linked on. The packages were built
on Ubuntu 24.04, so KChess, its core service and command line needed glibc 2.39 and did not start
on Ubuntu 22.04, Debian 12, RHEL 9 or anything else older. The AppImage catalog tests on Ubuntu
22.04 for that reason (AppImage/appimage.github.io#13353). The Snap's base is core24, so snapcraft
packs it on a 24.04 runner (0646). The pinned Stockfish release needs glibc 2.35 itself.

## Decision
The Linux package jobs of CI and the Release workflow run on `ubuntu-22.04`, the oldest Ubuntu
GitHub offers, whose glibc 2.35 Stockfish also needs. The Snap packs in a job of its own on
`ubuntu-24.04`, from the executables the package job linked (`snap-executables`), so the Snap,
AppImage and .deb carry the same programs.

## Consequences
The AppImage and .deb run on every Linux with glibc 2.35 or newer: Ubuntu 22.04 and later, Debian
12 and later, Fedora 36 and later, RHEL 10. Older systems would need an older build host, and a
Stockfish built from source rather than the release's own. When GitHub retires `ubuntu-22.04`,
the packages move to the next oldest runner and their glibc rises with it.

## Where
- `.github/workflows/ci.yml`: `package`, `snap`, `package-cache`
- `.github/workflows/release.yml`: `package`, `snap`
- `.github/actions/snap-executables/action.yml`, `.github/actions/snap/action.yml`
