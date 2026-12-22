# 0671. One core per profile: a claim in this process and an OS lock on a file in the profile, freed as the core closes

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Two cores on one profile directory would write the same database, discovery files and settings.
A second core can come from this process (a core reopened while the closed one's object still
exists) or from another (a second app launch, the command line on the same data directory). A
map in memory cannot see another process. A claim released late, by a core that has already
closed, could free the profile a later core has claimed.

## Decision
- `ProfileClaim::claim` names the profile by its real path (`std::fs::canonicalize`), so two
  spellings of one folder are one profile.
- Within the process, `PROFILES` maps each claimed profile to its claim's token (`CLAIMS`);
  `ProfileClaim::release` removes the entry only when it still holds its own token, so a stale
  release never frees a profile a later core has claimed.
- Across processes, the claim also holds an OS advisory lock on the file `PROFILE_LOCK` in the
  profile for the core's lifetime (`File::try_lock`: `flock` on Unix, `LockFileEx` on Windows).
  Both conflict across open file descriptions, which is how a second process opens the same
  file. A lock that would block is `ProfileInUse` (`is_profile_in_use`).
- `ProfileClaim::release` frees the OS lock when the core closes, not when the claim is dropped:
  a closed core's profile must open again while its shut-down object still exists. Drop releases
  too, for a claim never released.

## Consequences
The lock file must stay in the profile while a core runs, which is why erasing all data leaves
it (ADR [0211](0211-delete-all-data-erases-before-quitting.md)). Anything a closing core removes must go before `release` (ADR 0256). Changing the
OS lock to one that does not conflict between descriptions in two processes lets two cores open
one profile.

## Where
- `crates/kchess-core-base/src/profile_lock.rs`: `PROFILES`, `CLAIMS`, `ProfileClaim::claim`,
  `ProfileClaim::release`, `ProfileInUse`, `is_profile_in_use`
- `crates/kchess-core/src/core.rs`
- `crates/kchess-core/src/facade.rs`
- `crates/kchess-core/tests/core/profile_lock.rs`: `hold_as_another_process`, test
  `a_lock_held_elsewhere_refuses_the_claim`, test `a_second_process_lock_refuses_core_open`
