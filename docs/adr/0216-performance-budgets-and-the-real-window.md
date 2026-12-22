# 0216. Performance budgets, held on CI, and a real window at 200%

Status: Accepted, 2026-12-10. Extends the launch budgets of 0083 and the smallest window of 0081
and [0210](0210-linux-window-keeps-its-smallest-size.md).

## Context
ADR 0083 set launch budgets for `cargo xtask bench --budgets`: 500 ms to the first window, 2 s to
a ready Workspace and 50 ms from a move to its frame. Nothing held them: the frame benchmark needs
a window that draws, CI's runners were said to draw none, and the headless timing CI runs on every
platform (`e2e::perf::launch_and_a_move_on_this_platform`) gated nothing. Switching pages had no
budget at all. The smallest window (0081, [0210](0210-linux-window-keeps-its-smallest-size.md)) was tested headless only: a window manager, not
GPUI, enforces a window's size hints on Linux, so the headless test could not show the hints
reach a real one.

Measured on 2026-12-10:
- Seven green runs of `main`, headless and in a debug build, CI's runners: the window at most
  7 ms, ready at most 561 ms (Windows), a move's median at most 12 ms and its slowest 44 ms
  (macOS).
- A Linux VM with 4 cores and no GPU, Xvfb and Mesa's software renderer, `--features bench` at
  opt-level 1 without LTO, three runs of 12 s: the window in 154 to 170 ms, ready in 202 to
  218 ms, a move to its frame 19 ms at the 95th percentile, a page opened 22 ms at the 95th.
  A first launch on a cold machine took 704 ms to its window. The same VM, headless in a debug
  build, switched pages in 12 ms at the median.

## Decision
- **Budgets for a player's machine**, `cargo xtask bench --budgets`, the median of the runs:
  the window in 500 ms, ready in 2 s, a move drawn in 50 ms and a page opened in 100 ms
  (`page_open_ms_p95`, from `pages-tour`), each at the 95th percentile where it is a percentile.
- **Budgets on CI**, the headless test on every runner and every pull request, from the test
  build the app's tests make: the window in 100 ms, ready in 2 s, a move's median in 50 ms and
  its slowest in 200 ms, the median page switch in 150 ms. Each is three to fifteen times the
  worst figure the runners gave (the page switch: thirteen times this VM's 12 ms, the runners
  not yet having run it), so a shared runner's bad minute does not fail a pull
  request and a cost grown several times over does; `--fail-above`, run by hand, and the end-to-end
  tests' `slow_calls` catch smaller ones. A budget is raised only with the figures that show why, in
  this record.
- **A real window at 200%** on CI's Linux job: the `window-resize` scenario chooses 200%, asks
  the window down to 480×360 and back up every 2 s, and fails the run unless the window's content
  keeps the smallest size 200% allows (1280×1240) and the page keeps 640×620. It runs under Xvfb
  and Openbox, which honours size hints as desktop window managers do; without a window manager
  the same run fails, which shows the test can. Every page lays out without clipping at exactly
  that size in `every_page_lays_out_its_controls_at_the_largest_interface_sizes`, so the two
  together hold that nothing clips at 200%.

## Consequences
A change that slows launch, a move or a page switch fails CI on the platform it slows. The
budgets for a player's machine still rest on a fast Mac and a software-rendered VM; a low-end
Windows laptop has not been measured. The real-window run covers X11 on Linux; macOS's and
Windows's minimum size stays tested headless, through the same `set_min_size` call. CI builds
the bench binary in debug for it, a few minutes of the Linux job, and times nothing with it.

## Where
- `apps/gpui/src/e2e/perf.rs`: `CI_BUDGETS`, `launch_and_a_move_on_this_platform`
- `apps/gpui/src/bench.rs`: `Scenario::WindowResize`, `window_report`
- `tooling/xtask/src/bench.rs`: `BUDGETS`, `over_budget`
- `.github/workflows/ci.yml`: the `gpui` job's Linux steps
