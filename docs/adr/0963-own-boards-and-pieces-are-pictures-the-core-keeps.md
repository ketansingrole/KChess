# 0963. A player's own board and pieces are pictures the core keeps, named by what they hold

Status: Accepted. 2026-12-29.

## Context
The boards and piece sets are a catalogue compiled into the app
([0441](0441-looks-catalogue-compiled-in.md)), so a player could only choose among them. Players
asked for their own board, as two colours or a picture, and their own art for each piece, apart for
White and Black or for themselves and their opponent.

A chosen file can be moved, changed or deleted afterwards, can be far larger than a board needs,
and can be damaged or made to harm. The settings cross the wire on every change, so they cannot
carry pictures.

## Decision
- The core reads the chosen file once, within limits on its size and dimensions, and keeps its own
  copy in the profile's `pictures` folder: a board cropped to a square JPEG, a piece fitted into a
  square transparent PNG. An SVG is drawn once to such a PNG, and nothing it links to is loaded.
- A kept picture is named `own-` and the start of its SHA-256, so a picture never changes under its
  name and choosing one twice keeps one file. The settings hold only the name. A picture no setting
  names is removed once it is a day old, which leaves time to undo.
- The core measures a board picture's light and dark squares, for the coordinates' colours, and
  whether it already has squares, which decides if KChess shades its own over it.
- Anything missing is shown as the choice beneath it: a piece as its piece set's, a board as the
  default. A profile without its pictures still plays.
- "You" is the player's colour in a game with one, and otherwise the side at the bottom. Over the
  board, where two people share one screen, it stays White, so that flipping the board after each
  move does not swap the pieces.
- Captured pieces, figurine notation and a printed game keep the piece set, because they draw
  one-colour outlines that a picture does not have.

## Consequences
A settings backup names the pictures and does not hold them: restored on another computer, it shows
the default board and the piece set until the pictures are chosen again.

## Where
- `crates/kchess-core/src/own_pictures.rs`
- `crates/kchess-domain/src/looks.rs`: `PieceChoices`, `Whose`
- `crates/kchess-ui-board/src/board/looks.rs`: `chosen_board`, `Pieces`
- `crates/kchess-ui-board/src/own_pictures.rs`
- `crates/kchess-page-settings/src/own_looks.rs`
