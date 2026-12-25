# 0961. The analysis board's move list makes only the moves in view

Status: Accepted. 2026-12-25.

## Context
The Analysis board's move list made, laid out and drew every move, comment and variation each time
its panel was drawn: every step, new move, letter of a comment and engine line. A frame took 98 ms
at 960 annotated moves and 235 ms at 2,988, so above about 1,300 moves the engine's lines alone
filled the main thread. Keeping the list as a cached view of its own does not help stepping, which
changes the list, and splitting the panel was slower
([the measurement](../benchmarks/2026-10-30-gpui-frame-cost.md)).

GPUI's `list` was not used: it has no height of its own where the panel lies under the board and
grows with its moves, and it draws nothing past its edge for Tab to go on to.

## Decision
- A tree of up to 200 moves (`SMALL_TREE`, long comments counting as moves) is drawn whole, as
  before. Nothing below touches an ordinary game.
- A bigger tree is read as rows: a row of moves, or a block of comment and variations (`Rows`). A
  block of more than 120 moves is more than one row, cut between two variations where it can be and
  inside one that is longer than that. Only such a variation looks different: it starts a new line
  at each cut.
- Every row's height is measured before the frame that needs it, once for what it says, and kept
  until its words, the list's width or the interface size change. So the list is exactly as tall as
  if it were drawn whole, and nothing is guessed, corrected or scrolled back. Until the width is
  known, on the first frame, the list is drawn whole.
- Only the rows reaching into the view and as much again above and below are made, with the reading
  [the Studies grid](0307-studies-grid-rows-in-view.md) uses (`view_span`, `rows_in_view`); empty
  space stands for the rest. A frame that would show empty space, or a block of another height than
  was kept, asks for the next frame and puts it right.
- The row of the shown move is made while it waits to be scrolled to, so `reveal`
  ([0407](0407-move-list-scrolls-the-shown-move-into-view.md)) works as in a whole list. So are the
  row of the move that has the keys and the rows beside it, so Tab goes on through the whole list.
- Beside the board, the list takes the height the panel has left and scrolls in it. Its moves used
  to set the panel's height, so a long game pushed the step buttons and notes out of the window and
  nothing could scroll the shown move into view. Under the board it still grows with its moves.

## Consequences
A frame costs the moves in view, not the tree, but for one walk over its nodes. Opening a big tree
or changing the list's width measures all of it once, less than each frame cost before. In a big tree a screen reader
finds the moves in view and around them, as in Studies; the arrows and Tab bring the others. A test
finds a move by its id only while its row is made. A change to how a block is drawn must keep
`Rows` and what `TreeView` draws in step: both read `steps`.

## Where
- `crates/kchess-page-analysis/src/move_rows.rs`: `Rows`, `Piece`, `steps`
- `crates/kchess-page-analysis/src/moves_in_view.rs`: `MovesInView`
- `crates/kchess-page-analysis/src/tree_view.rs`: `TreeView::sheet`
- `crates/kchess-domain/src/trainer/questions.rs`: `has_questions`, asked on every redraw, writes no
  paths
- `crates/kchess-ui/src/widgets/in_view.rs`: `view_span`, `rows_in_view`
