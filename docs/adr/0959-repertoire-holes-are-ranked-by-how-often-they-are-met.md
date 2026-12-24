# 0959. Repertoire holes at a rating are looked up most likely first

Status: Accepted, 2026-12-24.

## Context
0391 checks a repertoire against databases on this computer. Which replies a player will meet
depends on their rating, and only the Lichess explorer has games by rating. It answers one position
at a time and refuses a caller who asks too fast, so a large repertoire cannot be asked whole.

## Decision
- **Positions are asked one at a time, most likely first.** A position's likelihood is the product
  of the shares of the other side's moves that lead to it; the player's own moves count as certain.
- **A reply is a hole when it comes up in at least 1% of the games** that follow the repertoire
  (`WORTH_LISTING`) and the repertoire has no answer to it. The search ends when nothing left is
  that likely, or after `MOST_ASKED` (80) positions.
- **The rating starts at the player's own**: the latest of their blitz, rapid and classical ratings
  on Lichess, or 1600 without one. A chosen rating is kept.

## Consequences
The rows appear while the search goes on and are ranked by how often they are met. Where the
repertoire has two moves of its own, each counts as always played. A transposition found after its
position was asked does not raise what was listed. Both numbers are chosen, not measured.

## Where
- `crates/kchess-domain/src/training/repertoire_holes.rs`: `HoleSearch`, `WORTH_LISTING`, `MOST_ASKED`
- `crates/kchess-domain/src/records/ratings.rs`: `latest_game_rating`
- `crates/kchess-page-practice/src/repertoire/at_a_rating.rs`
