# 0027. Private files are written to a temporary file beside them and renamed over

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A private file must be readable by its owner alone (0600 on Unix), and a crash must not leave part of it.

## Decision
`write_private` goes through `replace_file`, which writes to a randomly named temporary file in the same folder, so no leftover or other writer lends it a mode, syncs it, and renames it over the target, so a crash leaves the old file or the new one.

## Consequences
The temporary file must stay in the target's folder for the rename to be atomic.

## Where
- `crates/kchess-host/src/disk.rs`: `write_private`, `replace_file`
