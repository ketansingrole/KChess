# 0033. A position read from a picture can be turned around until another is set up

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The picture reader decides which way up a picture is, and a picture may have been drawn from the other side than it was read. Read from the wrong side, every piece stands on the opposite square.

## Decision
`from_picture` is the side the picture was read from. It is set for a position read from a picture and cleared when another position is set up. While it is set, the panel offers a button that turns the position around: `turn_around` puts each piece on the opposite square, turns the board with it so it still looks as the picture did, and moves the ringed squares with their pieces. The button names the side opposite to `from_picture`, not to the board, which can be flipped on its own. Undo and Redo bring back `from_picture` and the ringed squares with the position, and turn the board when they turn the picture.

`EditorSetup::turned_around` puts every piece on the opposite square (a1 to
h8), ticks every castling right (so `EditorSetup::fen` writes castling wherever king and rook
stand at home) and clears en passant. The side to move stays, unless that leaves the other side
in check, in which case the side in check is to move.

## Consequences
Setting up any other position must clear `from_picture`.

## Where
- `crates/kchess-page-editor/src/lib.rs`: `EditorPage::from_picture`
- `crates/kchess-page-editor/src/lib.rs`: `EditorPage::turn_around`
- `crates/kchess-domain/src/editor.rs`: `EditorSetup::turned_around`
