# 0139. The opening tree leaves out unfinished games, and the position index records each pawn structure of a game once

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Each game read into a database adds its first `index_depth` positions and moves to the opening
tree and the structures of the rest to the position index, in one pass over its moves. The tree
counts results; a game without a result (`*`) has none to count, and Lichess's opening explorer
leaves such games out. A structure (`structure_key`: the pawns and the count of each piece) can
change only by a capture or a pawn move, neither of which can be undone, so once a game leaves a
structure it never returns to it.

## Decision
- A game whose result is unknown adds nothing to the tree or the position index, as Lichess's
  explorer does.
- Past the tree's depth, a game adds a structure to the position index only when it differs from
  the one before; comparing with the previous structure alone is enough to add each once.

## Consequences
Unfinished games are found by search but never counted in the tree or by position. A change to
`structure_key` that let a structure recur (for example, one that left out the pawns) would need
the position index to keep every structure a game has seen.

## Where
- `crates/kchess-core-gamedb/src/gamedb/prepare.rs`: `Passed`
- `crates/kchess-domain/src/gamedb/mod.rs`: `structure_key`
