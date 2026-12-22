# What each platform can measure

Every frame figure in these notes came from one Apple M5, except a Linux VM's under Xvfb
(ADR [0216](../adr/0216-performance-budgets-and-the-real-window.md)). This page says what the other
platforms, and CI's runners in particular, can and cannot measure, and where each figure is kept.

## Three kinds of figure

| Figure | Where it comes from | Needs |
| --- | --- | --- |
| Real frames: draw time, frames a second, input to frame, launch to a drawn window | `cargo xtask bench` over a `--features bench` release build (`apps/gpui/src/bench.rs`) | A display that draws: a real Mac, Windows or Linux desktop |
| The main thread's work: reads, views, layout, a move and the frame's layout | The headless end-to-end benchmarks (`apps/gpui/src/e2e/perf.rs`) | Nothing: GPUI's test platform, any machine |
| A frame that waits outside the main thread | `slow_calls` in every end-to-end test (`frame-guards.md`) | Nothing: it is a counter |

## CI's runners

GitHub's `macos-latest`, `windows-latest` and `ubuntu-latest` runners have no GPU, and their own
displays drew the frame benchmark's window at 0 frames a second (`frame-guards.md`, "Why not
nightly in CI"). So:

- **Real frames: by hand, and one window on Linux.** `cargo xtask bench` needs a window that
  draws. Xvfb with Mesa's software renderer draws one: on a 4-core VM without a GPU, real frames
  came within every budget (`docs/adr/0216-performance-budgets-and-the-real-window.md`). CI's
  Linux job runs the `window-resize` scenario that way, under Openbox, to hold the smallest
  window at 200%; it times nothing, being a debug build. `--budgets` checks one build against
  the budgets for a player's machine; `--fail-above` compares two.
- **The main thread's work: on every runner, every pull request, within CI's budgets.**
  `e2e::perf::launch_and_a_move_on_this_platform` runs from the test build the app's tests already
  made (seconds, no second build). It times the launch window's first frame without the core, the
  launch to a ready Workspace with the embedded core, twelve moves on the board, each to the
  end of its frame's layout, and ten page switches. CI keeps its JSON as the `perf-<os>` artifact
  and fails a figure over CI's budgets (`CI_BUDGETS`), set at three to fifteen times the worst a
  runner gave, so they catch a cost that grows, not a slow minute. The launch's budget is on the
  main thread's share (`launch_main_thread_ms`): the wall clock (`launch_ready_ms`) also counts
  the core building a new profile on the runner's disk, which took 3.2 s once on Windows, and is
  reported without a budget (`docs/adr/0943-ci-holds-the-main-threads-share-of-launch.md`).
- **The launch budget's floor: on every runner.** `e2e::launch::the_window_is_drawn_before_the_core_has_started`
  fails if the skeleton window takes over 1 s to draw headless, and if it waits for the core at all.

## Low-end hardware

No figure here comes from a low-end machine. The headless figures from the Windows and Linux
runners (3 or 4 shared cores) are the closest stand-in. A Linux VM with no GPU, drawing
in software, came within every budget (ADR [0216](../adr/0216-performance-budgets-and-the-real-window.md)). A run of `cargo xtask bench --budgets` on a
low-end Windows laptop would close the gap; until then the budgets rest on the M5's and the VM's
figures with room to spare, and the scorecard says so.

## Every launch logs its own times

Each launch writes "Launch: window drawn after … ms, ready after … ms" to the profile's log at
Info, on every platform, so a player's diagnostics report (Settings → Data → Export diagnostics)
carries the figures from their own machine.
