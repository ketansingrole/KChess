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
- Each kind declares its resource (CPU, network, disk) and whether it can be cancelled once
  running (`jobs::policy`). An account sync and the voice model install cannot be
  stopped once they run: `cancelJob` answers false for them, and each job says whether it
  can be cancelled (`cancellable`). Any job can be cancelled while it is still queued.
- Every job is owned by the profile today, so losing a connection stops none. Whoever first
  gives a job to a connection (`JobOwner::Connection`, already on the wire) also cancels it in
  `Core::end_connection`. An observer that stops watching does not cancel anything.
- Every change is published as a `Revised<Vec<Job>>`: `watchJobs` answers the snapshot,
  `jobs:revised` carries each later revision, and `cancelJob` cancels one job by id. A change
  that changes nothing publishes nothing.
- Ended jobs are kept for an hour, at most twenty, then forgotten; history beyond that stays
  out of memory.
- The tablebase and puzzle database downloads, game imports and downloads, copies between
  game databases, Lichess and Chess.com syncs and the voice model install run as jobs. Their
  existing progress events and cancel calls stay as they were, for the command line.
- A job carries the detail of its own kind (`JobDetail`): what its progress event last said,
  with the phase, counts and units. The host every service reports through
  (`crates/kchess-core/src/facade.rs`, `GatedHost`) gives each progress event to the running
  job it describes before sending it, so the two never disagree.
- Each review is a job from the moment it is asked for or picked by the automatic pass until
  it ends. A review that yields to a newer request goes back to queued and keeps its id;
  cancelling it by id does what cancelling its key does. An automatic review stopped by power
  or an online game is listed as cancelled, and the next pass lists a new one.

## Consequences
- A frontend can list and cancel background work without knowing how each kind runs.
- Reviews take engine time through the engine scheduler (ADR 0924), so they are jobs without
  going through admission.
- Reading a book's pages and recognising a pictured position stay in the window that shows
  them: they draw and read pictures there, and stop when the window closes. They are not
  jobs, and there is no job kind for them until that work moves into the core.
- The app's download indicators show tablebase, puzzle database and game database work from
  the jobs alone: a window opened midway shows the amount and step at once, and one that
  missed the end (a reconnect, or a failure) stops showing it. The speech model also follows
  its progress event, since voice input prepares the model without a job.
