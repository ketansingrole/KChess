# 0943. CI holds the main thread's share of launch, and reports the wait for the disk

Status: Accepted, 2026-12-16. Changes the launch budget on CI of [0216](0216-performance-budgets-and-the-real-window.md).

## Context
ADR [0216](0216-performance-budgets-and-the-real-window.md) held `launch_ready_ms` to 2 s on every CI runner: the wall-clock time from the launch to
a ready Workspace, headless, over a profile the test creates. On 2026-12-11 it failed main on
Windows at 3270 ms (run 48688276590), with every other figure at its usual value. One storage
call, the first on the new profile, which opens and builds its database, took 3223 ms of that, on
a thread of the core.

From 2026-12-11 to 12-16, 308 green Windows jobs reported 72 to 1370 ms: 113 ms at the median,
147 ms at the 90th percentile, 802 ms at the 99th. In the same jobs, 53 of 316 logged a storage
call slower than half a second, the slowest 5.1 s, most of them the first write to a new
database. So the figure's tail is the runner's disk, and no budget on it tells a slower launch
from a slow disk: 2 s was eighteen times the median and a disk still passed it.

The headless benchmarks are there for the main thread's work (`docs/benchmarks/platforms.md`). A
move and a page switch are timed that way: one call on the main thread, after everything else has
settled. The launch was not. It counted the core opening the profile, which the app does on the
background executor and the test platform runs on the test's thread, and the main thread's waits
for answers from the core's threads.

## Decision
- The launch is timed in two figures. `launch_ready_ms` is the wall clock, as before.
  `launch_main_thread_ms` is that less the time the core took to open the profile and the time the
  test waited for other threads with nothing to run.
- CI's budget of 2 s moves to `launch_main_thread_ms`, unchanged: no runner has reported the new
  figure, and it is never more than the old one. It is lowered with the runners' figures, from the
  `perf-<os>` artifacts.
- `launch_ready_ms` stays in the report and the artifact, with no budget on CI.

## Consequences
A runner's slow disk no longer fails the launch budget. A change that keeps the main thread busy
or blocked during launch still does, which is what ADR 0083 took out of the launch. A core that
takes longer to open the profile, or to answer, without holding the main thread passes CI: the
budget for a player's machine (`cargo xtask bench --budgets`, 2 s to ready) and the launch's own
log line still show it. Why a new database's first call stalls for seconds on a Windows runner is
not known.

## Where
- `apps/gpui/src/e2e/perf.rs`: `launched`, `CI_BUDGETS`, `a_core_slow_to_open_is_not_the_main_threads_time`
- `apps/gpui/src/e2e/mod.rs`: `waiting_for_other_threads_until_started`
