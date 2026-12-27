# 0307. The Studies page makes, lays out and draws only the rows of cards in view

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Making, laying out and drawing all fifty study cards (the library's limit, `MAX_STUDIES`) was
most of the time spent opening the Studies page.

## Decision
The page tracks its scrolling (`StudiesPage::scroll`) and where the cards' grid lies in it
(`StudiesPage::grid`), and makes only the rows of cards in view and a margin around it. The
rows' heights as last laid out, and the card width then, are kept in `RowHeights`; a row not yet
made is taken to be as tall as the first measured one.

The page makes the rows reaching into what its viewport shows of the grid, and as much again (at
least 200 px) above and below, so a scroll finds its cards already made; before the first layout,
it makes what the window's height would show from the top (`view_span`). A row of cards is first
estimated as its square picture and 150 px of text under it (`estimated_row`); once any row is
measured, rows not yet laid out take the first measured row's height (`resolved_heights`). Each
made row carries a probe that records its height as laid out, and asks for another frame when
that height is new (`RowHeights::record`), so the spacing that stands for it while it is out of
view is its real height. A change of card width lets every measurement go (`RowHeights::fit`): at
another width a card's text wraps otherwise, so a row measured before no longer stands for its
height.

## Consequences
Opening the page costs the visible rows, not the library. Rows out of view are space, so their
heights are estimates until made; a change must keep measured heights in step with the card
width.

## Where
- `crates/kchess-page-studies/src/lib.rs`: `StudiesPage`
- `crates/kchess-page-studies/src/grid.rs`: `RowHeights`, `resolved_heights`, `estimated_row`,
  `StudiesPage::render_cards`
- `crates/kchess-ui/src/widgets/in_view.rs`: `rows_in_view`, `view_span`, shared with the analysis
  board's move list ([0961](0961-the-analysis-move-list-makes-only-the-moves-in-view.md)) and with
  `LongRows` (`long_rows.rs`), which does the same for a long list of rows on a scrolling page and
  keeps made the row with keyboard focus and the ones beside it, and the first and last rows, so
  that Tab and Shift+Tab enter the list where they would if every row were made
