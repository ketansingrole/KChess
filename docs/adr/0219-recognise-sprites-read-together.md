# 0219. Squares that show one drawing are read as one sprite, and the sprites together within what a position allows

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A picture draws every piece of a kind alike, so the squares that show the same drawing (a
sprite) are one piece. A set no bundled set draws is read badly square by square, each by its
own nearest bundled drawing; read by what most of its squares and the rules say, it reads well.
What a position allows: one king a side, no more than eight pawns and none on the first or last
rank, two of a minor piece or a rook and one queen, but by promotion. What was measured, and what
the pictures do:

- Copies of one sprite in a scaled or compressed picture are drawn under 0.1 apart (`drawn_apart`)
  for nine pairs in ten; two different pieces are over it for all but one pair in a hundred.
- Pieces of different kinds have outlines (`outline_apart`) 0.12 apart or more for all but under
  one pair in a thousand. A white and a black piece of one kind share their outline.
- A square's own colour can differ across it (a check's glow, a highlight's gradient). That can
  pass for the share of the square a piece lets through, but never for its outline.
- One piece drawn over two square colours differs between them only where it lets the square show
  through, and there by a share of the difference between the two squares' colours. A board's
  squares need not fall on whole pixels.
- The sides' pieces differ in tone in a picture, the lighter White's; but a set may shade one of a
  side's pieces unlike the rest of its side (the letter set's black queen, drawn light on dark).
- A queen's crown shows more points across its top than a king's cross: in four pictures of five
  where the two differ, over the online corpus.
- Of all pieces a knight alone is lopsided: over 0.12 (`lopsided`) for nineteen knights in twenty
  over the online corpus, under 0.06 for half the other pieces.
- On a printed picture's hatched squares the hatching's lines join a piece's top as points of their
  own, and slant it to one side.

## Decision
`together` reads the pieces of one picture after each square's own reading (`Seen::best`, how
unlike each of the 12 pieces of `piece_index` it reads, `f32::MAX` for a piece no reference was
drawn of):

- Two squares are drawn apart by the larger of `drawn_apart` and their outlines' distance scaled
  from `ONE_KIND` to `ALIKE` (0.1), so one sprite is drawn alike and outlined as one kind. A pair
  is drawn as far apart either way round to the bit, so each is measured once.
- `drawn_apart` takes off each pixel's difference the share of the two squares' colours' difference
  it shows, over what either piece covers, as a part of how far the pieces stand out from their
  squares; `drawn_apart` and `outline_apart` each take the nearest of no shift and a pixel's shift
  each way (`SHIFTS`).
- `cluster` joins squares whose furthest members are nearest first, while every two of a group are
  under `ALIKE`. A sprite's cost is the mean of its squares'; a pawn costs `PAWN_HOME` more on a
  sprite with a square on the first or last rank.
- `sides` splits the sprites by tone, each square counted, where the split sets the sides' means
  furthest apart; it tells the sides only when the means are `SIDES_APART` (0.12) twice apart and
  the two nearest sprites across the split `SIDES_APART`. A sprite read on the other side's pieces
  costs `OTHER_SIDE` more, unless the bundled sets read it nearer that side by `CLEAR`.
- `assign` chooses a piece per sprite at the least `total_cost`: each square's distance, `KINGS`
  per king more or less than one a side, `PAWNS`, `MORE` and `QUEENS` per piece past what a side
  holds without promotion, `CROWN` for a king with more points across its top than a queen of its
  side, and `KNIGHTS` in proportion across `LOPSIDED` for a knight that is even or another piece
  that is lopsided. It improves one sprite at a time, then a kind for every sprite of one outline
  (`ONE_KIND`) at once each keeping its side, then two sprites at once (a king's sprite and the
  one that should be), until none is better.
- A printed picture's sprites have no points or lopsidedness read (`Sprite::points` and
  `Sprite::lopsided` are `None`).
- The chosen piece is put first: where it is not the nearest, it is made just nearer than the
  nearest, so the square reads as doubtful.
- `Outline` holds a silhouette's rows as `u128` bits, pixel `x` at bit `x`, so `outline_apart`
  counts a row at once over every pair at every shift; a square is resampled to at most
  `LARGEST_CELL` pixels a side, which `Outline::of` asserts is below 128.

## Consequences
The thresholds are measured over the picture sweep and the online corpus
([0070](0070-kchess-ui-reader-picture-reading-measured.md)); a change to one is measured again.
Raising `LARGEST_CELL` to 128 or more needs a wider row than `u128` in `Outline`. `assign` is a
local search: a reading two sprites' changes cannot reach stays unfound.

## Where
- `crates/kchess-recognise/src/sprites.rs`: `together`
- `crates/kchess-recognise/src/sprites.rs`: `Seen`
- `crates/kchess-recognise/src/sprites.rs`: `sides`
- `crates/kchess-recognise/src/sprites.rs`: `assign`
- `crates/kchess-recognise/src/sprites.rs`: `total_cost`
- `crates/kchess-recognise/src/sprites.rs`: `drawn_apart`
- `crates/kchess-recognise/src/sprites.rs`: `Outline`
- `crates/kchess-recognise/src/lib.rs`: `LARGEST_CELL`
