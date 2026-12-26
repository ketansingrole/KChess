# 0908. Replacing managed Stockfish suspends every core that uses its folder

Status: Accepted, 2026-12-12.

## Context
Installing or deleting the managed Stockfish holds a per-folder lock that is process-wide, but
it suspended only the engines of the core asking. When two open profiles in one process share a
`managed_engine_dir`, the other core's warm engine keeps the executable open while it is
replaced, and on Windows the rename fails. The code relied on nobody configuring that.

## Decision
- Each core registers its engine owners (`EngineOwners`, behind `EngineHandoff`) for its
  managed folder when it opens (`FolderUse`), in a process-wide list keyed by the folder's
  absolute path. The list holds them weakly; a core that closes drops its entry.
- Install and delete suspend every live owner registered for the folder, the asking core's
  included and each once, under the folder's lock, and resume them all when done.

## Consequences
Two profiles may share a managed folder; replacing the engine pauses both profiles' engines for
the replacement. A folder is matched by its absolute path, not its canonical one, so two
spellings through a link are not seen as one folder.

## Where
- `crates/kchess-core-engine/src/engine/managed.rs`: `FolderUse`, `owners_of`, `suspend_owners`, `delete`, `publish`
- `crates/kchess-core/src/core.rs`: `Core::opened`, `managed_location`
