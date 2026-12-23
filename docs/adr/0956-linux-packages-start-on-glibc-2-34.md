# 0956. The Linux packages start on glibc 2.34, so on RHEL 9 and its rebuilds

Status: Accepted, 2026-12-23. Extends 0944, whose build host stays.

## Context
Issue #1328 asks for an AppImage that runs on any Linux. Packages built on Ubuntu 22.04 needed
glibc 2.35 (0944), and RHEL 9, AlmaLinux 9 and Rocky 9, supported until 2032, have 2.34. Of
everything the programs call, only `hypot` and `hypotf` were from 2.35, whose new versions differ
from the first ones in how they report an error to C code, which Rust never reads.
Fairy-Stockfish also needed a newer libstdc++ than RHEL 9's. The Stockfish release asks for one
function of 2.35, which Red Hat added to its 2.34.

## Decision
- **Packaging binds `hypot` and `hypotf` to their first version** in the packages' copies of
  KChess's own programs, by rewriting the version the ELF file asks for (`elf::use_first_versions`).
  Another function of the same version keeps it: only a version whose every function is known to
  be unchanged is rewritten.
- **Packaging fails when a program needs more than 2.34**, so a later dependency cannot raise it
  unseen. Stockfish is left out of both: it ships as its authors released it.
- **Fairy-Stockfish carries its C++ library**, linked in.
- **No bundled glibc.** An AppImage that runs on musl or much older systems must carry its own
  glibc and graphics drivers, or bridge to the host's. KChess uses the system's GPU drivers, and
  that change would risk machines that work today. It stays open in #1328.

## Consequences
The AppImage starts on glibc 2.34. Alpine and other musl systems, Ubuntu 20.04 and Debian 11 still
cannot run it. The .deb still asks for the 2.35 that Stockfish names, as dpkg reads it.

## Where
- `tooling/xtask/src/package/elf.rs`, `tooling/xtask/src/package/linux.rs`: `reach_older_systems`
- `tooling/xtask/src/fairy.rs`: `OWN_CPP_LIBRARY`
