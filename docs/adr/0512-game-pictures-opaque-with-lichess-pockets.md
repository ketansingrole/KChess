# 0512. A game picture is drawn opaque, with Crazyhouse pockets in Lichess's order on light tiles

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A game is exported as a PNG of one position or an animated GIF of the whole game. tiny-skia
draws into a premultiplied RGBA pixmap, while the PNG and GIF encoders take plain RGBA. The
players' names sit on dark bars above and below the board, and in Crazyhouse each side's pocket
is drawn at the right of its bar. Lichess lists the droppable roles in a pocket as pawn, knight,
bishop, rook, queen. A black piece drawn straight on the dark bar does not read.

## Decision
- Every frame starts from a base that fills the whole picture with the bar colour, so each
  pixel is opaque and its premultiplied value is its plain value. `rgba_image` hands the pixmap's
  bytes to the encoders as they are, without converting.
- `LICHESS_POCKET_ORDER` keeps Lichess's pocket order for the board's own pockets and the
  picture's, and `Painter::draw_pockets` draws each pocket piece on a light
  tile (`kchess_ui::theme::chess::pocket_tile`).

## Consequences
A transparent or translucent background (for example a picture with no name bars) would need
the pixels unpremultiplied before encoding, or its colours come out dark. A change to the pocket
order departs from what a Lichess player sees; drawing pocket pieces without the tile makes
black ones unreadable.

## Where
- `crates/kchess-ui-board/src/game_image.rs`: `rgba_image`, `painter`, `Painter::draw_pockets`
- `crates/kchess-ui-board/src/board/pocket.rs`: `LICHESS_POCKET_ORDER`
