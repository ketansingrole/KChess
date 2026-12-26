# 0237. Antichess ends only when the side to move has no pieces left, and that side wins

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
shakmaty's `is_variant_end` ends an Antichess game as soon as either side has no pieces. Lichess,
and the chessops rules KChess's boards follow, end it only when the side to move has no pieces
left: a side that has given away its last piece still has to wait for its turn. In Antichess the
side to move also wins when it has no pieces or no legal moves, where in every other variant no
moves is a mate or a stalemate.

## Decision
`variant_end` asks whether the side to move has no pieces in Antichess, and shakmaty's
`is_variant_end` in every other variant; `moves` lists no moves once it answers yes. `outcome`
gives an Antichess game to the side to move when it has no pieces or no moves, before any check
for mate, stalemate or too little material.

A replayed position (`review.replay`'s `end`) judges Antichess the same way, because `end_of` only
names what `outcome` answers from the side to move: `won` when that side is the winner.

## Consequences
`info`, `dests`, `drop_dests`, `legal_moves` and every frontend's view of a finished game read
these, so an Antichess board in which the side not to move has no pieces is still a game in
progress. Replacing `variant_end` with shakmaty's would end such games a move early and name the
wrong winner.

## Where
- `crates/kchess-domain/src/position.rs`: `variant_end`, `moves`, `outcome`,
  `antichess_ends_when_the_side_to_move_has_no_pieces`
- `crates/kchess-domain/src/replay.rs`: `end_of`,
  `an_antichess_side_left_without_moves_has_won`,
  `antichess_goes_on_while_only_the_side_not_to_move_has_no_pieces`
