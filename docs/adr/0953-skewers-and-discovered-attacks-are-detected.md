# 0953. Skewers and discovered attacks are detected, named and counted

Status: Accepted, 2026-12-23. Adds two tactics to those 0428 detects; its other rules stand.

## Context
Reviews, puzzle clues and Insights named forks, pins and hanging pieces only. A move that lost a
queen to a skewer or a discovered attack was explained by the material alone.

## Decision
- **A skewer** is a bishop, rook or queen attacking a piece that must move or be lost, with another
  worth taking behind it on the same line. **A discovered attack** is a move that opens the line of
  another piece onto one worth taking. Both are named only when the line played out shows them.
- **One tactic is named for a move**, the first of fork, discovered attack, skewer and pin.
- **The language model may say them only where they were found.** Deflections, decoys and in-between
  moves are still never detected, so still always refused.
- **Mistakes keep their kind.** Allowed and missed skewers and discovered attacks are kinds of their
  own in Insights and mistake practice. Mistakes saved earlier keep the kind they were saved with.

## Consequences
A mistake reviewed before this change is not counted under the new kinds until it is reviewed again.

## Where
- `crates/kchess-domain/src/tactics.rs`, `crates/kchess-domain/src/coach.rs`
