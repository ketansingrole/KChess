# 0518. A stored review's fields and key carry meanings their names do not show

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
`StoredReview` and its parts are saved in the profile and cross the wire to every frontend, and
reviews made in KChess sit beside reviews read from Lichess and reviews an earlier release stored.
Their field names cannot change, and several carry a convention that name and type do not show:

- Scores (`ReviewEval.cp`, `mate`, and `Score`) are from White's side. A checkmated position is
  `mate: 0`: the side to move has lost.
- `ReviewEval.best` is the engine's move in that position (UCI) and `pv` the line it expects after
  it. With `tablebase` set the entry is the endgame tablebases' verdict, not the engine's: `cp` is
  1000 or -1000 for a win or a loss and 0 for a draw, and `best` is the tables' move.
- `StoredReview.evals` index 0 is the starting position and index i the position after move i;
  an entry is null until analysed. `moves` are UCI from `fen`. `depth` is the depth the local
  analysis aims for, 0 for Lichess's analysis.
- `judgments` (index i is move i+1) and `accuracy` are Lichess's own, present only when Lichess
  did the analysis; `ReviewAccuracy` keeps the numbers as Lichess sent them (`87`, `64.5`).
  `ReviewSide` figures keep the form they were stored in (`100` when read back, `100.0` when just
  worked out); `acpl` is average centipawn loss.
- `variant` is a variant game's variant, reviewed by Fairy-Stockfish, by its Lichess key. A key
  this release does not play, or the empty one, is kept as it was stored.
- `rest` (`Unread`) holds fields a later release stored that this one does not know: written back
  as they were read and never read by key, so JSON is their type.
- `game_id` is the Lichess game the review belongs to, if any.

## Decision
- The same moves from the same start share one review, under `review_key`: cyrb53 of
  `fen|moves` (moves joined by spaces) over UTF-16 code units, as 16 hex digits, computed as cyrb53's
  JavaScript computes it, with `>>>` read back as the signed 32-bit value
  `^` works on (`zero_fill_shr`). A game of a variant whose rules differ from standard chess
  prefixes the variant's key to the start (`variant|fen`), since the same moves are another game
  in Atomic.
- Background review of synced games (`synced_variant`) takes a game filed under one of Lichess's
  speeds as standard chess; ADR 0455 says which variants it also takes.
- `end_eval` scores a finished game's last position: checkmate is lost for the side to move, a
  variant won by the side to move (`won`, as in Antichess) is mate for it, everything else drawn.
- `ReplayedPosition.end`, which `end_eval` reads, is named from the side to move: `checkmate`
  when it has lost (mated, its king exploded in Atomic, the other king reached the hill), `won`
  when it has won (Antichess, its own king on the hill), `draw` for stalemate, insufficient
  material or a variant's draw, and absent while play goes on.

## Consequences
Changing the hash, its UTF-16 input or the variant prefix moves every stored review to a new key,
parting it from its games and from what earlier releases stored. Changing a score's sign, the mate
or tablebase conventions or an index offset misreads every stored review. `Unread` must stay
written back unchanged so a later release's fields survive this one.

## Where
- `crates/kchess-domain/src/records/review.rs`: `ReviewEval`, `ReviewAccuracy`, `StoredReview`,
  `Unread`, `ReviewSide`, `review_key`, `cyrb53`, `zero_fill_shr`, `Score`,
  `end_eval`
- `crates/kchess-core-engine/src/engine/review/background.rs`: `synced_variant`
- `crates/kchess-domain/src/records.rs`: `a_review_key_names_a_variant_only_when_its_rules_differ`
- `crates/kchess-domain/src/replay.rs`: `ReplayedPosition`, `end_of`, `variant_end_of`
