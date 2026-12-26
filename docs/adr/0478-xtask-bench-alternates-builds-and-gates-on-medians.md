# 0478. The frame benchmark alternates builds run by run, reports medians, and gates on a least rise

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
`cargo xtask bench` compares the GPUI app's frame benchmarks (`apps/gpui/src/bench.rs`) across
builds on one machine. A machine's load changes while it measures, so builds measured one after
the other would be compared under different loads. A build is the binary of
`cargo build --release -p kchess-gpui --features bench` (`target/release/KChess`), which the next
build replaces. A window that is covered draws no frames, so a run whose window was covered for a
while (`visible_fraction` below 1) measures nothing.

On a shared runner a frame of 0.3 ms that doubles is noise; one of 1.4 ms that grows to 9 is a
regression (#211, the voice bar asking macOS about the microphone on every frame). A scenario
that drew no frames proves nothing and reports times of 0: a GitHub macOS runner draws none, and
a gate trialled there passed with #211 put back (`docs/benchmarks/frame-guards.md`).

The `lichess-*` scenarios and `pages-tour` sign in to the stand-in Lichess the end-to-end tests
use (`kchess_standin::lichess`), through the core's test origin. The app's sign-in gives up after
20 s; an app built without `--features bench` never starts its scenario and would hold a run for
good.

## Decision
- Each run starts the app on a fresh throwaway profile. The builds alternate run by run, odd runs
  in reverse order, so a change in load falls on all of them; the report gives medians.
- Builds are passed as binaries copied aside from `target/release/KChess`. Nothing else should run
  while measuring. A covered run is reported and left out. A scenario whose every run on a build
  was left out fails the command, budgets or not, since nothing of it was measured.
- A scenario on the stand-in Lichess is signed in by an earlier launch (`lichess-login`) on the
  same profile, so it starts signed in as someone who plays on Lichess does.
- A launch may run 120 s past its scenario (`HUNG_AFTER_SCENARIO`) before it is stopped as hung;
  starting, signing in and writing the report take seconds.
- `--fail-above <ratio>` gates the first build against the last: it fails on each scenario's
  `GATED` figure whose median is over `ratio` times the last build's and over it by more than the
  figure's least rise (1 ms of `draw_ms_p50`, 0.1 of `main_thread_busy_fraction`), on a figure
  either build never measured, and on a scenario that drew no frames on either build.

## Consequences
A comparison needs every build at hand as its own binary, and takes runs × scenarios × builds
launches. A rise smaller than the least rise passes the gate whatever its ratio. A machine whose
window draws no frames (a CI runner today) cannot pass the gate, so it is run by hand on a Mac.
A change to the sign-in's give-up time or the report's writing must stay well inside the 120 s.

## Where
- `tooling/xtask/src/bench.rs`: `run`, `measure`, `HUNG_AFTER_SCENARIO`, `GATED`, `gate`,
  `regressions`, `unmeasured`
- `apps/gpui/src/bench.rs`: `log_in_and_quit`
- `docs/benchmarks/frame-guards.md`
- `apps/gpui/src/bench.rs`: `log_in_and_quit`, `set_up` (the `lichess-*` scenarios start signed
  in by the earlier `lichess-login` launch), `Totals` (`checks` and `visible`, which make
  `visible_fraction`; a covered or minimized window draws no frames)
