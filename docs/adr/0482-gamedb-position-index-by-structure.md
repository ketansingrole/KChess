# 0482. A game database finds positions past the opening tree through their pawn structure, one row a bucket

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The opening tree counts each game's first `index_depth` plies. Past them, indexing every position
of every game would take a hundred rows a game. A position's structure
(`gamedb::structure_key`: where the pawns stand and how many pieces of each kind there are)
changes only on a capture or a pawn move, and neither can be undone, so a game never comes back
to a structure it left: a game passes through a few dozen structures, each as one run of plies.
An import can hold more entries than fit in memory, and a file an older release wrote has no
position index at all.

## Decision
- **Structures, not positions.** For each finished game, `Passed::of` lists every structure it
  has from ply `index_depth` on, once each: since a structure is one run of plies, only a change
  from the previous ply's structure is new. A lookup replays only the games listed for its
  position's structure (ADR 0121).
- **One row a bucket.** The `deep` table holds one row a bucket, the key's high bits (`LOW_BITS`
  low bits stay with each entry). Its blob holds the bucket's entries sorted by the key's low bits,
  then by game, six bytes each (`ENTRY`: the low 16 bits and the game id, little-endian), so a
  lookup (`games`) is one row and a binary search. A game id that does not fit 32 bits (four
  billion games in) is left out of the index (`DeepBuilder::add`).
- **Gathered, sorted, merged.** `DeepBuilder` packs an entry as the key above the game (`entry`),
  so that its sort order is bucket, then low bits, then game, the order `DeepBuilder::write` needs
  to fill buckets one at a time. It holds `CAPACITY` entries (64 MB) during an import, and
  `BUILD_CAPACITY` (128 MB) while building the index of an older file, then writes sorted run
  files (`.deep-`) and merges them at the end, merged in turn into the buckets already there
  (`Buckets::write_open`), as the opening tree does. The caller holds the transaction.
- **Older files built once.** `ensure` builds the index of a file an older release wrote from
  every finished game, on every core: a few seconds a million games, once, behind the reads
  (ADR 0371). Until then a lookup past the tree replays every game.

## Consequences
The buckets must come out the same however many run files they were merged from and whether
the entries came in one import or several (`runs_and_additions_merge_to_what_one_builder_holds`).
A change to `structure_key` that a reversible move could change breaks the once-per-run
listing in `Passed::of`. Changing `LOW_BITS` or `ENTRY` changes the file format: every existing
index must be rebuilt.

## Where
- `crates/kchess-core-gamedb/src/gamedb/buckets.rs`: `LOW_BITS`, `ENTRY`, `Buckets`
- `crates/kchess-core-gamedb/src/gamedb/deep.rs`: `CAPACITY`,
  `BUILD_CAPACITY`, `entry`, `DeepBuilder`, `games`, `ensure`
- `crates/kchess-core-gamedb/src/gamedb/prepare.rs`: `Passed`
- `crates/kchess-domain/src/gamedb/mod.rs`: `structure_key`
