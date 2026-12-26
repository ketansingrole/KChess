# 0440. A flat board is painted in one pass on whole device pixels, a textured board is a stretched image

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A board look's squares are either two flat colours or a textured image under
`apps/gpui/assets/boards`. Flat colours need no texture and stay sharp at any size; an image is
one texture whatever the board's size. Sixty-four squares laid out as elements would each take
layout and could each need notifying. A square edge between device pixels blurs into its
neighbour (the board side itself is kept a whole number of device pixels per square, see 0181).
A board sits in a rounded box, and its corner squares must follow that box's rounding.

## Decision
`surface` draws a flat board as one `canvas` that calls `paint_squares`: the light colour over
the whole board, then each dark square from `dark_squares` over it. Each square edge is snapped
to the nearest whole device pixel at the window's scale factor. The board's `corners` are
capped at one square's side; the light fill takes them, and a dark corner square (bottom left
and top right from either side, `dark_square`) takes the one at its corner, so the squares stay
concentric with what holds the board. A textured board is the image stretched (`ObjectFit::Fill`)
over the same box with the same corners.

GPUI does not clip a quad to the rounded box that holds the board, so every highlight a frame
paints over a square (last move, selection, hover, premove) takes the board's corner when the
square is a corner square (`square_corners`), as the surface's own corner squares do.

## Consequences
A new way to draw the squares must snap its edges to device pixels and round only the corner
squares, or squares blur and corners poke out of the rounded box. Flat boards cost one paint and
no layout per square.

## Where
- `crates/kchess-ui-board/src/board/looks.rs`: `Surface`, `surface`, `paint_squares`, `dark_squares`, `dark_square`, `square_corners`
- `crates/kchess-ui-board/src/board/paint.rs`: `paint_frame`
