# 0362. A board's grid is found from edges that both rise and fall along their length, seven evenly spaced

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
To read a board picture ([0269](0269-kchess-recognise-reading-a-board-picture.md)) KChess must
first find where the squares lie, in screenshots that are scaled, compressed, cut at the edge, or
drawn with lines between the squares. A square's edge is a long straight step in brightness that
changes direction every square, since it passes light squares and dark ones in turn. Other steps
look alike:

- A piece's outline is a step too, but it has no flat stretch of colour on its inner side.
- The board's edge against the page only rises or only falls along its length.
- A piece's flat base standing a little off a square's edge may step more strongly than the edge
  beside it: pixel-art pieces at 640 pixels put the bottom rank 8 pixels off.
- A scaled or compressed picture blurs the pixel either side of an edge, and may blur an edge over
  two pixels.
- A screenshot cut a little into the board leaves its outer squares narrower than the rest.
- A picture may be stretched a little, so its squares are not exactly square.
- Lines drawn between squares are a colour of their own; a column that is one blend of the two
  squares' colours all down the board is only an edge between pixels in a scaled picture. A piece
  standing across an edge's whole length hides the line there.

## Decision
`grid::edges` scores each boundary between pixel columns: down it, every row where a flat stretch
of `SPAN` (3) pixels on its left meets a flat stretch on its right adds that step, rising or
falling, and the score is the smaller of the two sums; the pixel either side of the boundary is
left out. So a square's edge, rising past half its length and falling past the other half, scores
high, and neither a piece's outline nor the board's edge against the page does.

One reading scores edges dozens of times over the same picture, so `grid::flats` works out
each row's flat stretches once for the picture and once for it turned on its side
(`flats_both_ways`), and every `edges` call reads those. A stretch that is not flat, and the end
of a row where none fits, is NaN: a step to or from it passes neither comparison and adds nothing,
so `edges` adds every boundary without branching, which is most of the time saved.

`grid::search` takes each boundary's strength as the strongest within a pixel of it, square-rooted
so that seven fair edges beat three strong ones, and finds the seven evenly spaced inner edges
that score highest together, letting a board reach `CUT` (0.2) of a square past the picture's
edge. `grid::candidates` finds the columns this way, then the rows across the columns those span,
then the columns again across those rows (`follow`), and the same starting from the rows; it keeps
only grids whose squares are square within 8%.

`grid::refine` places each inner edge to a fraction of a pixel at the middle of its strongest
response near where the search put it, weighing nearer responses higher so a piece's base beside
an edge does not win, fits a weighted line through them, and drops an edge far off that line as a
piece's before fitting again.

`grid::gap` measures lines drawn between squares as the run of columns and rows across each edge
that are one colour all down the board, far from every blend of the squares' two colours, and
takes the median over the edges. `Grid` positions are in the picture's pixels, pixel `x` covering
`x` to `x + 1`; `Grid::gap` is the part of each square's width that is line, half at either side.

## Consequences
A change to these thresholds is measured with the picture sweep
([0070](0070-kchess-ui-reader-picture-reading-measured.md)); the test
`a_stronger_step_beside_an_edge_does_not_move_the_lines` holds the pixel-art case. Code reading
squares from a `Grid` must treat its coordinates as pixel edges and its `gap` as split evenly
either side of each edge. A board cut by more than a fifth of a square, or stretched by more than
8%, is not found.

## Where
- `crates/kchess-recognise/src/grid.rs`: `flats`
- `crates/kchess-recognise/src/grid.rs`: `edges`
- `crates/kchess-recognise/src/grid.rs`: `SPAN`
- `crates/kchess-recognise/src/grid.rs`: `CUT`
- `crates/kchess-recognise/src/grid.rs`: `search`
- `crates/kchess-recognise/src/grid.rs`: `refine`
- `crates/kchess-recognise/src/grid.rs`: `candidates`
- `crates/kchess-recognise/src/grid.rs`: `gap`
- `crates/kchess-recognise/src/grid.rs`: `Grid`
