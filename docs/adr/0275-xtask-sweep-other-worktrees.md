# 0275. Every sweep also deletes the idle build folders of the repository's other worktrees

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Every worktree builds into its own `target` (6–37 GB), and a worktree outlives its work: on
2026-11-11 about 45 of them filled a 926 GB disk to 1.2 GB free, and builds failed for want of
space. The sweep of a build folder (`tooling/xtask/src/sweep.rs`) only ever saw its own checkout's.
One full build of the workspace writes about 15 GB, and a build that runs out of space fails
halfway, in whatever step it was.

Two incidents shaped how a folder is deleted. The sweep once followed a worktree's `target` that
was a link to a build folder elsewhere, and emptied the folder it named, which other checkouts may
build in; it also once emptied a linked profile folder through its link. And Windows deletes no
file that is open, so a lock file a sweep holds cannot go while it is held.

Since Cargo 1.100 (2026-11-20) a build folder has no `deps`: a build writes its programs to a
profile folder, each unit to its own folder under `build/<package>`, and each session to a crate's
cache under `incremental`. Before, it also wrote `deps` and `.fingerprint`.

## Decision
Every sweep (`worktrees::sweep`, from `sweep.rs`) also looks at the `target` of every other
worktree `git worktree list --porcelain` lists with a checkout (not the bare repository, nor one
whose folder is gone), and deletes it
- once its commit is on `origin/main` and it has not been built for `MERGED_IDLE` (2 hours: long
  enough for a session that just started from main to build again), or
- once it has not been built for `IDLE` (3 days),

and while the disk has less than `LOW` (50 GB) free, the least recently built of the rest until it
has. A folder whose last build cannot be told stays. It deletes nothing but `target`: the worktree,
its changes and its commits stay.

When a folder was last built is the newest time of the folders a build writes to, in both Cargo
layouts (`folders_a_build_writes`); its profile folders are found by Cargo's locks as well as by
`deps` (`sweep::profile_folders`).

A `target` that is a link is never a worktree's to empty and is skipped; inside a build folder a
link is removed, never what it names. A folder goes only if no build holds Cargo's lock on any of
its profile folders: its contents are deleted while the sweep holds those locks, so no build starts
in it meanwhile, and the lock files themselves after they are released. A build that starts in
between finds an empty folder and builds it again.

After the sweep a build is refused while the disk has less than `TOO_LOW` (15 GB) free
(`enough_space`); where the free space cannot be read, nothing is said against it. Free space is
read with `kchess_host::disk::free_bytes`, the core's own reading (`statvfs` on Unix,
`GetDiskFreeSpaceExW` on Windows). Until 2026-12-26 it came from `df -Pk` and, through PowerShell,
.NET's `DriveInfo`, which refuses anything longer than a drive letter, so a network share had no
measured free space.

`KCHESS_FREE_SPACE` (`FREE_SPACE_VAR`) states the free space in bytes instead, so a test of a sweep
(`tooling/xtask/tests/commands.rs`) acts the same on any disk: with 15 GB or less free, the real
measurement made every sweep refuse, whatever it swept.

## Consequences
A deleted build folder costs its worktree one full build. A change must keep never following a
link, never deleting a folder a build holds the lock on, and reading the last build where both
Cargo layouts write; the tests named for those incidents and for Cargo 1.100 hold them.

## Where
- `tooling/xtask/src/worktrees.rs`: `sweep`, `sweep_at`, `MERGED_IDLE`, `IDLE`, `LOW`, `TOO_LOW`,
  `FREE_SPACE_VAR`, `enough_space`, `folder`, `last_built`, `delete`, `remove_all_but`,
  and the tests `a_linked_build_folder_is_never_followed`,
  `a_linked_profile_folder_is_never_followed`, `a_build_folder_of_cargo_1_100_being_built_is_never_deleted`
- `tooling/xtask/src/sweep.rs`: `profile_folders`
- `tooling/xtask/tests/commands.rs`: `KCHESS_FREE_SPACE`, `PLENTY_OF_FREE_SPACE` (the test's pinned
  free space, so a sweep neither refuses a build on a full disk nor takes the other worktrees'
  build folders)
