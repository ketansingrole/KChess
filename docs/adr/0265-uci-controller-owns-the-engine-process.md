# 0265. A UCI controller owns its engine process, answers each line to the oldest matching command, and never reuses a process whose answer is still on the way

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A UCI engine answers commands in the order they were sent, and a command's answer arrives even
when the caller stopped waiting for it: a `bestmove` follows every `go`, a `readyok` every
`isready`. Callers drop futures at any time (a client that leaves mid-search), cancel searches
just as the engine finishes, and run several cores and parallel tests in one process. A dropped
`isready` once let its `readyok` confirm the next options change before the engine had read it,
and a stopped analysis whose finished reply won the race with the stop was published and kept
as completed.

## Decision
- `UciController` owns the process, its pipes, every deadline, termination and the option cache;
  consumers own positions and the meaning of `info` lines. Cancellation flows through
  `CancellationToken`s, and dropping a controller terminates its process, so a dropped future
  never leaves a search running unobserved.
- Engines are registered in an `EngineHub` per core, not a global registry, so independent cores
  and parallel tests do not share or close one another's engines.
- `Inner::dispatch` gives a line to the oldest waiter it matches only: two `isready`s get one
  `readyok` each. Callbacks run without the state lock, so they may call back into the
  controller.
- `ListenerGuard` abandons a dropped command's waiter but leaves it in line, so it absorbs the
  answer still on the way instead of letting it answer the next command waiting for that line.
- `SearchGuard` fails the engine when a search did not complete (dropped or failed): its
  `bestmove` is still on the way and would answer the next search, so the process is not reused.
- `Inner::search` watches the caller's token only while its own stop token is not cancelled, so
  a token cancelled just before the first poll still sends `stop`. A search cancelled as the
  engine finished reports `search_cancelled()`, even when the finished reply arrived first.
- `Inner::ensure_options` forgets the options it is about to send before sending them, and
  records them again only once `isready` is acknowledged: once sent, the engine may hold the new
  values even if the wait is dropped, so the next search sends them rather than trusting a stale
  cache. A failed sync has failed the engine for good, and its replacement is a new controller
  with an empty cache.
- `read_lines` fails the engine when stdout ends and the process has not exited within
  `STOP_DEADLINE`: an engine that exits ends its output first and its exit says why, while one
  still running can answer nothing more and a search waiting on it would wait forever.
- `write_commands` reads the exit flag before its loop, so an exit that already happened is
  seen rather than awaited.
- `request_termination` signals the child's pid with SIGTERM only while `reap` has not reaped
  it, so the pid still names that child; `reap` escalates to a kill after
  `TERMINATION_DEADLINE`. `Inner::fail` ignores a failed kill request, which means the reaper
  is already gone because the process exited on its own.
- `uci_command_name` logs a command as its word and move count, never the position itself.

## Consequences
A change to this controller must keep each answer matched to the command that asked for it, keep
a process whose answer is still pending out of reuse, and keep positions out of the log. The cost
is that an interrupted search always costs a fresh engine process.

## Where
- `crates/kchess-core-engine/src/engine/uci.rs`: `UciController`, `EngineHub`, `ListenerGuard`,
  `SearchGuard`, `Inner::dispatch`, `Inner::search`, `Inner::ensure_options`, `read_lines`,
  `write_commands`, `reap`, `request_termination`, `uci_command_name`
