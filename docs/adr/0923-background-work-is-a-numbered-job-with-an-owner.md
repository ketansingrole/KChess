# 0923. Background work is a numbered job with an owner

Status: Accepted. 2026-12-13.

## Context
Downloads, imports, reviews, account syncs, voice model installs and readers each kept their
own idea of running and stopping. A window could cancel only the kind of work it started,
by kind (`tablebaseCancel`); nothing said who owned the work, whether a window going away
should stop it, or which outcome won when a cancel and a completion crossed.

## Decision
- `kchess_core_base::jobs::Jobs` admits each piece of background work as a `Job` with a
  `JobId`, a `JobKind` and a `JobOwner`: the profile, or one connection. Its phase moves
  queued, running, cancelling, then exactly one of finished, failed or cancelled. The first
  terminal phase recorded wins; later cancels and completions change nothing.
- Work that completes while it is being cancelled is reported as finished: its result was
  kept. Work that stops because it was cancelled is reported as cancelled. A ticket dropped
  before it finishes ends its job as cancelled.
- Each kind declares its resource (CPU, network, disk), whether it restarts from the start
  or a checkpoint, and whether it can pause (`jobs::policy`). None pauses yet.
- Losing a connection cancels that connection's jobs and leaves profile jobs running. An
  observer that stops watching does not cancel anything.
- Every change is published as a `Revised<Vec<Job>>`: `watchJobs` answers the snapshot,
  `jobs:revised` carries each later revision, and `cancelJob` cancels one job by id. A change
  that changes nothing publishes nothing.
- Ended jobs are kept for an hour, at most twenty, then forgotten; history beyond that stays
  out of memory.
- The tablebase download is the first job. Its existing progress events and
  `tablebaseCancel` stay as they were.

## Consequences
- A frontend can list and cancel background work without knowing how each kind runs.
- The other kinds join one at a time; until then they keep their own progress events.
