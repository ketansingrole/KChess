# 0577. A UCI `info` line is read without panicking, and only an exact score with a PV is taken

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Engine output is outside input: whatever engine a player installs writes `info` lines, and
KChess must not crash on one it cannot read. Most `info` lines are progress (`currmove`,
`hashfull`, `string`), so the reader sees many lines it throws away. A score marked `lowerbound`
or `upperbound` is provisional: the engine sends it on a fail-high or fail-low, before the
search has settled the score. In Antichess a pawn may promote to a king, written with a `k`
suffix, and Crazyhouse PVs hold drops such as `P@e4`.

## Decision
- The module denies `clippy::indexing_slicing` outside tests; tokens are read through `get`
  and slice patterns.
- `parse_info` rejects a line at once when it neither starts with `info` nor with white space,
  before splitting it into tokens.
- A bound score makes the whole line `None`, as do `string` and a line without a finite depth,
  a score and a PV.
- A score is turned to White's point of view: a mate is positive when White mates.
- A PV keeps standard moves, drops, and four-square moves ending in `k`; other tokens are dropped.

## Consequences
New code in the module must not index. A change that accepts bound scores would show a
provisional score as the evaluation. Callers get scores from White's side whichever side moves.

## Where
- `crates/kchess-domain/src/training/uci_info.rs`: `parse_info`, `cannot_start_with_info`
- `crates/kchess-domain/src/rules.rs`: `is_uci_move`
