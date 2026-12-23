# 0950. A game's PDF draws its text as outlines and holds only what KChess wrote

Status: Accepted, 2026-12-23.

## Context
Games and studies are printed from a PDF. Its text mixes names in any script with chess symbols
such as ⩲ and ⨀ that no single font on every system has. A PDF that names its fonts must embed
them, cut down, with a character map for each, which needs a PDF library and the right to embed
whatever font the system chose.

## Decision
- Text is shaped by `usvg` with the system's fonts, as the PNG and GIF pictures are, so a missing
  sign falls back to a font that has it. Each distinct word becomes one form in the file, drawn as
  outlines and used again wherever the word stands. Pieces are the same outlines the board uses.
- The file is written by `game_pdf/file.rs`: objects, one shared resource list, compressed pages
  and the cross-reference table. No library was added.
- Diagrams are always the Cburnett pieces on white and light grey, whatever the board's theme,
  since they are for paper.
- A diagram stands after each move marked with the diagram NAG (`$220`, `$221`). In a game with no
  such mark, it stands after commented main-line moves at least eight plies apart, or after the
  last move when nothing is commented; a game that does not begin at the usual start begins with
  its position.

## Consequences
The text cannot be selected or searched in a PDF reader. The page is A4, in two columns. A PDF
looks the same everywhere but takes the fonts of the computer that made it.

## Where
- `crates/kchess-ui-board/src/game_pdf.rs`: `Document`, `Layout`
- `crates/kchess-ui-board/src/game_pdf/file.rs`: `File`
- `crates/kchess-ui-board/src/game_pdf/drawing.rs`: `Words`
- `crates/kchess-ui-board/src/game_pdf/reading.rs`: `game`, `Writer::wants_diagram`
