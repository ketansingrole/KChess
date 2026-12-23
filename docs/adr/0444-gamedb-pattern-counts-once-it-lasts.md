# 0444. A game database pattern counts once it lasts four plies, or when the game ends with it

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A deep search of a game database keeps games that reach a material balance, a pawn structure or
pieces on given squares. Each game is checked by replaying its moves. A position that passes
through a pattern for a single ply is not a game that had it: a capture made and taken back
(1. e4 d5 2. exd5 Qxd5) is a pawn up for one ply only, and a pawn traded off at once never left
an isolated d-pawn. Asking the test after every ply of every game is the cost of the search.

## Decision
A balance or a structure counts once it lasts `HOLD` (four) plies in a row, or holds on the
game's last position: a game that ends with it has it, as a search finds it. The replay
(`reaches`) asks its test again only after a move its `changes` says can change the answer
(`changes_material`: captures and promotions; `changes_pawns`: pawn moves and captures), and
otherwise carries the last answer forward. Player insights (`structures_held`) count a side's
structures by the same rule, for each colour on its own, so a side can have several and both
sides the same one.

Themes (`Theme`) follow the same rule for each colour on its own. A manoeuvre (`Manoeuvre`) is a
route one piece took from square to square, so it is found on the move that completes it and
nothing has to last. When a search also names a player, the theme or manoeuvre must be theirs.

Pieces on given squares have no narrower `changes` predicate: any move can bring a piece to its
square or take it away, so a deep search asks the test after every move (`Wanted::keeps`).

## Consequences
A `changes` predicate must name every move that can change its test's answer, or a pattern
reached by another move is missed. Changing `HOLD` changes which games every saved search and
every insights report finds. A pattern reached and given back within four plies is never found.

## Where
- `crates/kchess-domain/src/gamedb/patterns.rs`: `HOLD`, `reaches`, `structures_held`,
  `changes_material`, `changes_pawns`
- `crates/kchess-domain/src/gamedb/themes.rs`: `Theme`, `Held`
- `crates/kchess-domain/src/gamedb/manoeuvre.rs`: `Manoeuvre`
- `crates/kchess-core-store/src/store/insights.rs`: `structures_held`
- `crates/kchess-core-gamedb/src/gamedb/scan.rs`: `Wanted::keeps`
