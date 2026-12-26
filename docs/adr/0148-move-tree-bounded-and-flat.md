# 0148. The analysis move tree is addressed by UCI paths, bounded, and never walked by recursion

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The analysis board, studies and the trainer keep a game as a move tree: every position holds the
moves tried from it. Other code finds a node by its path, the UCI moves from the root joined with
spaces, and reads the first child of each node as the main line. Trees arrive as PGN a user pastes
or imports, so a document can be long, wide or nested variations inside variations (hostile PGN).
A 1024-ply tree overflowed tokio's 2 MiB default stack in a debug build when it was built or
written by recursing once a ply, and a dropped PGN overflowed Windows' 1 MiB main thread when the
tree was dropped. Opening the Studies page built every study's tree only to show its card, and
writing SAN, UCI and a FEN for every move was most of that page's opening time.

A 100-move game could not be opened from Game history while the tree was refused past depth 128.
The deepest legal tree (1024 plies) must read and drop on a 1 MiB thread, as on Windows' main
thread, where reading the answer back overflowed the stack and aborted the app on a dropped PGN.

## Decision
- A node is addressed by its path of UCI moves; the first child continues the line (the main
  line); the root's `uci` is empty, a node's `ply` counts half-moves since the game's start (0 is
  White's first move still to play), and the PGN headers live on the root alone.
- A document is read only when it can be imported without loss, and is refused past
  `MAX_TEXT` UTF-16 units, `MAX_NODES` moves or `MAX_DEPTH` plies; each variation level counts as
  a ply. `valid_pgn` and `summarize_pgn` apply the same limits and move checks as `tree_from_pgn`
  without building the tree, and the study card is read through `summarize_pgn`.
- Nothing walks the tree by recursing once a ply: reading, merging, checking, writing PGN and
  dropping (`Drop for TreeNode`) use an explicit stack, so the deepest tree fits any thread's stack.
- Stored PGN headers that are not text, which no release wrote, are left out rather than refusing
  the whole tree.
- A tree's root is its start re-read under standard rules (the usual start when that fails); a
  variant's start is kept as it is, since its FEN carries what standard rules cannot (a
  Crazyhouse pocket, Three-check's checks).
- The tree's edits in `trainer::analysis_tree` never take the whole tree: the caller holds the
  tree and walks it, finding a child by its `uci`, and sends only the path and the few values a
  decision needs (the child ucis or child indices along the path, the parent's position and
  FEN); it applies the plan that comes back (`AddedMove`, `DeletePlan`, `promote_plan`) in place.
- A move is stored under one spelling: `add_move_plan` re-spells the played move with
  `rules::make_uci`, so a castle is always king-takes-rook in the tree, and a move entered as
  e1g1 finds the child already stored as e1h1 rather than adding a second node.

## Consequences
A new walk over `TreeNode` must be iterative; `the_deepest_tree_round_trips_on_a_small_stack` and
`deeply_nested_variations_are_held_to_the_depth_limit` run on a 256 KiB stack to hold this. A
change to a limit changes both readers, which the limit tests check agree. Code that addresses
nodes may rely on a path naming exactly one node and on the first child being the main line.

A new tree edit returns a plan for the caller to apply rather than taking or returning a tree; a
child's `uci` must be written by `rules::make_uci`, or one move gets two paths.

## Where
- `crates/kchess-domain/src/tree.rs`: `TreeNode`, `Drop for TreeNode`, `Headers`, `root_position`, `tree_from_pgn`, `walk`, `adopt`, `check`, `valid_pgn`, `PgnSummary`, `summarize_pgn`, `tree_to_pgn`
- `crates/kchess-domain/src/trainer/analysis_tree.rs`: `path_of`, `moves_of`, `on_mainline`,
  `add_move_plan`, `MoveInput`, `AddedMove`, `DeletePlan`, `delete_at_plan`, `promote_plan`
- `crates/kchess-domain/src/records/studies.rs`
