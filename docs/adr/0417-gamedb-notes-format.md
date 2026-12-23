# 0417. A game's headers and annotations are packed as numbers in a format that only grows, and a game the notes cannot hold exactly is kept as text

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Broadcasts and online games put an engine eval and a clock after every move
(`{ [%eval 0.18] [%clk 1:30:58] }`), and several headers repeat one URL. Kept as PGN text, such a
game took about 5 KB beside its columns and move code. A game database outlives the release that
wrote it, so every later release must read the notes an earlier one packed. A damaged file can
hold any bytes.

## Decision
- The notes start with their format byte: `EXTRA_SHORT_NOTES` is written, and the first
  release's `EXTRA_NOTES` still read (`Format`). Numbers are LEB128, signed ones
  zigzag-encoded first; text is a length and UTF-8.
- Headers: their number, then each one's name (0, or 1 + its index in `NAMES`), doubled, plus 1
  when the value is the column's; the name's text when it is not in `NAMES`; and any other value
  (1 and its text, or 2 + an earlier header's index, the bytes
  shared with that header's value and the text after them). A shared start is stored only when it
  is at least `SHORTEST_SHARED_START` bytes, and ends on a character boundary.
- Then the game's comments before its first move, how many main-line moves there are up to the
  last with a note, and for each of those a shape byte:
  bits 0–1 its comments (0 none, 1 one comment whose shape is bits 4–7, 2 a list), bit 2 NAGs
  (their number, then each), bit 3 comments before the move (a list). A list is its length, then
  each comment as a shape byte and its values.
- A comment's shape is 0 for text, or one of `SHAPES` for a comment made only of an eval and a
  clock, in either order (Lichess writes the eval first). An eval is
  `zigzag(value) << 3 | decimals << 1 | mate`; a clock is the change in seconds from the same
  side's last clock, times four, plus its decimals, followed by the decimals' value when there
  are any. An eval or clock is held as a number only when it is written back to the same text
  ("-0.0" and "+1" stay text). A move's eval and clock take about four bytes.
- `EXTRA_NOTES` wrote the column's value as a second byte, 0, and a shape byte for every move, noted
  or not: a Lichess game without evals spent 80 of its 184 bytes on them.
- `UTCDate` is read from the date column when it is the same.
- `NAMES` and `SHAPES` only grow: a new header name or comment shape is added at the end, never in
  the middle, since their indexes are stored.
- `pack` unpacks its result and compares it with the game (`writes_same_pgn`); a game it cannot
  hold exactly is left to its full text.
- A list length is refused when it is longer than the bytes left (`In::count`), so a damaged
  length cannot make a large allocation.

## Consequences
Reordering `NAMES` or `SHAPES`, or changing a bit of the layout, makes existing databases read
wrong; such a change needs a new format byte. The read-back check costs an unpack per stored game
at import, and keeps any game the format gets wrong out of it.

## Where
- `crates/kchess-domain/src/gamedb/notes.rs`: `Format`, `NAMES`, `Shape`, `SHAPES`, `SHORTEST_SHARED_START`,
  `Out`, `In::count`, `Eval`, `Clock`, `Comments`, `put_headers`, `take_headers`, `pack`,
  `unpack`, `writes_same_pgn`
