# 0248. Analysis by an engine registered on Lichess reads as this computer's engine's lines

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
An analysis can run on an engine registered on Lichess in place of this computer's. Lichess's
analysis requests need a limit, so an infinite analysis cannot be asked for as such, and the
engine's reports give scores from White's side, where a UCI `info` line from an engine here
gives them from the side to move.

## Decision
- An infinite analysis asks the registered engine for depth `REMOTE_INFINITE_DEPTH` (99); a
  bounded one for `DEPTH_LIMIT`.
- Each report's lines are written back as the UCI `info` line an engine here would write
  (`info_line`), the score turned back to the side to move, and go through the same
  `Session::on_info` that `parse_info` reads, so a window sees the same updates whichever
  engine runs.

## Consequences
A change to how `parse_info` reads scores, or to what Lichess reports, must change `info_line`
with it; the test `a_registered_engines_report_reads_as_lines` holds the round trip.

## Where
- `crates/kchess-core-engine/src/engine/analysis.rs`: `Asked::remotely`, `info_line`,
  `REMOTE_INFINITE_DEPTH`
- `crates/kchess-domain/src/training/uci_info.rs`: `parse_info`
