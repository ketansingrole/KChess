# 0690. The analysis board's Undo records the tree as it settles after each change

Status: Accepted. Recorded from code comments, 2026-12-12. Steps became changes instead of whole
copies of the tree, 2026-12-25.

## Context
Undo and Redo on the analysis board (⌘Z, ⇧⌘Z; Ctrl+Z, Ctrl+Y) must cover every change to the
tree of moves: a move played, a line deleted or promoted, an annotation, a comment. Those edits
are made from many places (the board, the move list's menu, the notes field, voice, imports), and
an undo step each of them had to remember to save would be missed by the next edit added. Typing
a comment changes the tree at every keystroke, yet a player expects one comment to undo as one
step.

## Decision
- Every change to the tree ends in `AnalysisPage::changed`, which hands the tree and the move
  shown to `Edits::track`. `track` makes a new step only when the tree differs from the one last
  recorded; a move to another position only moves the board.
- `write_comment` names the move whose comment is being typed (`typing_comment`). While further
  changes name the same move, they join the last step instead of making a new one; any other
  change, Undo or Redo ends the joining.
- A new document on the board (an import, a study, New analysis) starts a new history
  (`Edits::reset`, `Edits::new`).
- `Edits` keeps one copy of the tree, as last recorded. A step holds only what turns that copy into
  the tree before it (or, for Redo, after it), and the move the board showed. `changes_between`
  finds this by comparing the two trees, so no edit describes itself: at each move that differs it
  records the move's own fields, or its list of next moves, where a move found in both lists is
  named by its place and only one found in a single list is held whole. `apply` makes the changes
  and returns the ones that take them back, so Undo and Redo are the same operation.
- A joined step goes back to the tree before the step and compares from there, so typing a long
  comment holds one change.
- The undo history is a `VecDeque`: once it holds more than `UNDO_STEPS_KEPT` (200) steps, the
  oldest is dropped (`pop_front`).

## Consequences
An edit added later is undoable as long as it goes through `changed`; one that changes the tree
and skips it is lost to Undo and makes the next step swallow it. Each change still
compares the whole tree once (twice while typing), but a step's memory is in proportion to what
changed. Replacing the whole tree through `changed` would hold the old one whole; a new document
starts a new history instead. Every step depends on the steps after it, so a wrong change would
spoil the older ones: a randomised test holds every kind of edit to a history of whole copies.

## Where
- `crates/kchess-page-analysis/src/edits.rs`: `Edits`, `Edits::track`, `Edits::reset`, `changes_between`, `apply`, `Snapshot`, `UNDO_STEPS_KEPT`
- `crates/kchess-page-analysis/src/session.rs`: `AnalysisPage::changed`
- `crates/kchess-page-analysis/src/notes.rs`: `AnalysisPage::write_comment`
- `crates/kchess-page-analysis/src/document.rs`: `AnalysisPage::undo`, `AnalysisPage::redo`
