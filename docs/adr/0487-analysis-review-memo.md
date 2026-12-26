# 0487. The analysis page works out a review's analysis and marks once per review and main line, keyed by the review's identity

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The move list, the board and the review panel each need the review's analysis, its
classifications, each main-line move's mark and the main line's paths. Each engine update redraws
them, about eight times a second while the engine runs (`EMIT_EVERY`). Working these out on every
redraw copied the review (every move's evaluation and line) several times a frame and joined
every main-line path, a cost that grows with the square of the game's length.

## Decision
`ReviewState` keeps a `ReviewMemo`: the analysis with the review it was worked out from, the marks
with the analysis and main line they came from, and the main line's paths with the main line.
Each is reused while its inputs are unchanged. A review is shared by the review store, and a
changed review is a new `Rc` (`ReviewCache`), so the memo compares reviews by identity
(`Rc::ptr_eq`). A review's update time is not used: two updates can share a millisecond.

## Consequences
The review store must keep handing out a new `Rc` whenever a review changes, or the page shows a
stale analysis. Anything else derived from the review on each redraw belongs in the memo, keyed
the same way.

## Where
- `crates/kchess-page-analysis/src/review/mod.rs`: `ReviewState`, `ReviewMemo`
- `crates/kchess-page-analysis/src/review/data.rs`: `game_analysis`, `review_marks`,
  `mainline_paths`
- `crates/kchess-ui-app/src/reviews.rs`: `ReviewCache`
- `crates/kchess-core-engine/src/engine/analysis.rs`: `EMIT_EVERY`
