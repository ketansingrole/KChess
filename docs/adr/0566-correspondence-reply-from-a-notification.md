# 0566. A correspondence move typed in its notification is confirmed before it is sent

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A correspondence game's "your move" notification takes a typed move. A move typed into a system
notification is played without the board in sight, so a slip would be played unseen. A live game
has a clock and an opponent waiting, and is played on the board where both are in sight.

Lichess's list of ongoing games gives only the board's placement and the last move, not a full
FEN: no side to move, castling rights, en passant square or move counters. The game can also move on, or come back
to the same position, between the notification and the player's answer.

## Decision
- Only correspondence games are offered a reply from their notification; live games are not.
- The typed move (SAN or UCI, read as the move box reads it) must be legal in the listed position.
  It then comes back as a second notification, "Play ... against ...?", with Play and Cancel, so
  nothing typed there is played before the player sees it.
- The confirmation is offered for the game's turn as the core reads it (`correspondenceTurn`: the
  moves played so far at that position on the account's move). The reply keeps that position
  (`fen`) and turn (`plies`), and the core sends the move (`playCorrespondence`) only while the
  game is still at that turn, so a game that moved on, even back to the same position, refuses it
  (see ADR 0110).
- A waiting reply is held under its confirmation's tag and taken on Play or Cancel, so it is
  answered once.
- The listed placement is completed into a full FEN on the player's move: the side to move is the
  player's colour, castling is allowed where king and rook still stand on their starting squares,
  the en passant square is the one a pawn passed when the last move took it two squares from its
  start, and the counters are fresh. When that guess allows a castling the game no
  longer does, Lichess refuses the move, and the refusal is shown in the reply's notification.

## Consequences
A change must keep the confirmation step and the once-only take, and must keep sending the
confirmed `fen` and `plies` so the core can refuse a reply to a turn that has passed. The
completed FEN can wrongly allow a castling; Lichess's refusal is the safeguard, at the cost of a
refused reply instead of a prevented one.

Lichess cannot be asked to play a move only on a given turn, so a move from the player's other
device (Alice's phone) between the core's turn check and its move may still beat it, and the reply
lands on a later turn. The seeded simulation plays a correspondence game from notifications:
the player confirms a reply for a turn (`correspondenceTurn`), types it, sometimes for minutes, and
sends it (`playCorrespondence`), while the phone sometimes plays first and the script brings the
start position back at plies 0, 4 and 8 (both knights out and home twice, then the Scholar's
mate), so a reply typed for an earlier turn meets its own position again; now and then the player
moves on the board instead, which is for the position it shows, whichever turn that is. After
every seed each move KChess sent reached Lichess on the turn its reply was confirmed for, unless
the phone moved while it was on its way or it was made on the board; no reply was sent twice; a
reply the core called sent reached Lichess; and the game ended.

## Where
- `apps/gpui/src/notifications/move_reply.rs`: `Reply`, `position`, `read`, `hold`, `take`, `turn`, `send`
- `apps/gpui/src/notifications/mod.rs`: `your_move`, `answer_move`, `confirm_reply`, `confirm_move`
- `crates/kchess-core/tests/core/simulation/correspondence.rs`: `SCRIPT`, `simulate`,
  `random_correspondence_replies_land_on_their_turn`
