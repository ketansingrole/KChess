# 0083. The window opens before the core, files are written off the main thread, and long lists draw only what shows

Status: Accepted, 2026-12-09.

## Context
The design guidelines audit (`docs/design-guidelines-scorecard.md`, "Perceived performance")
found four things RAIL's "load in 1 s, respond in 100 ms" and Doherty's threshold hold against:

- No window appeared until the core had started (`CoreHandle::open`, blocking on the main
  thread), and four more blocking calls (`request_now` for the settings, the library, the custom
  themes and the view preferences) followed before the window opened. Launch had no budget.
- Exports wrote their files in the foreground task that awaited the save dialog.
- Database drew every row of a page of up to 200 games each frame.
- Every figure came from one Apple M5, and no benchmark timed an input to the frame that shows it.

## Decision
- **The window comes first.** `launch::begin` opens the main window at once with a skeleton (the
  sidebar, the top bar with the window's own controls, and pulsing rows), opens the core on the
  background executor, then reads the four startup answers asynchronously, the last three at
  once. When the models start, the Workspace replaces the skeleton as the same window's root
  (`Window::replace_root`), so the window neither closes nor moves. A core that refuses the
  profile is explained in that window; a profile it cannot read shows the startup screen there.
- **The last look is kept beside the log.** Before the core runs nothing knows where the window
  was or which theme it wore, so the app keeps `launch-look.json` in the profile: the window's
  bounds, the appearance, the two theme ids and whether the sidebar is shown. It is written on the
  background executor, after the core's own copy (`kchess:window-state` and the settings), and is
  only ever a hint: the core's view preference and settings win as soon as they arrive. This is
  the one file the app writes besides its log and crash mark; the core still owns everything
  else. A custom theme is not kept; its window opens in the default colours for the appearance.
- **Launch has a budget.** The skeleton is drawn before the core answers anything
  (`e2e::launch::the_window_is_drawn_before_the_core_has_started`, under 1 s headless on every
  CI runner). The app logs both times at every launch ("Launch: window drawn after … ms, ready
  after … ms"), the frame benchmark reports them (`launch_window_ms`, `launch_ready_ms`), and
  `cargo xtask bench --budgets` fails a build whose medians pass 500 ms to the first window,
  2 s to a ready window, or 50 ms from a move to the frame that shows it (p95).
- **Files are written off the main thread.** `export::write_file` writes on the background
  executor; `save_text` and `save_bytes` go through it, and the diagnostics report and a list of
  games are composed there too, under the busy and progress feedback each export already had.
- **Long lists draw only what shows.** A page with a list that can grow past about 100 rows is one
  GPUI `list`: its head, a row per item, then its foot (`widgets::fit_long_list`,
  `widgets::card_part`), so the page keeps a single scroll and lays out only the rows on screen
  and a screen's overdraw. Database and the followed players are the first. Your games pages 20
  at a time and a library holds at most 50 studies, so they stay as they are; a tournament's
  results (shown 25 more at a time, up to 1,000) and a team's members are next.
- **An input-to-frame scenario.** `local-move` plays a move on the board every 500 ms through the
  page's own method and reports from the call to the end of the frame that draws it
  (`input_to_frame_ms_p50`, `_p95`); the stepping scenarios report the same.
- **The other platforms.** CI's runners draw no frames, so `cargo xtask bench` cannot run there
  (`docs/benchmarks/frame-guards.md`). They can time the main thread's work headless, and
  `e2e::perf::launch_and_a_move_on_this_platform` does so on macOS, Windows and Linux from the
  test build at no build cost, keeping its figures as an artifact
  (`docs/benchmarks/platforms.md`).
- **A profile that cannot be read is said, not replaced.** The models start from the settings and
  library the core reads from the profile. When the core cannot read them, starting with defaults
  would write the defaults over the profile at the next save, so the startup screen
  (`StartupScreen`) says why instead, with Try again. The custom themes and view preferences may
  fail to read; the app then starts without them. Try again checks the profile off the main thread
  (`retry`, `check_later`): the check once waited for the core's library read inside the click, and
  the window froze until the answer came.

## Consequences
A launch shows a window in the time it takes to open one, whatever the disk or the service do;
a slow profile shows the skeleton instead of nothing. A row of a long list that is off screen is
not in the accessibility tree until it is scrolled to, as in any virtualised list. A change to
what the skeleton draws should keep it to the shell's shape, or the switch to the Workspace jumps.

## Where
- `apps/gpui/src/launch.rs`: `begin`, `present`, `Look`, `remember`, `Skeleton`, `times`
- `apps/gpui/src/core.rs`: `open_profile`, `install`
- `apps/gpui/src/startup.rs`: `start`, `check_later`, `StartupScreen`, `retry`
- `crates/kchess-ui-board/src/export.rs`: `write_file`
- `crates/kchess-ui/src/widgets/panel.rs`: `fit_long_list`, `card_part`
- `crates/kchess-page-database/src/lib.rs`, `crates/kchess-page-friends/src/lib.rs`: `render_item`
- `apps/gpui/src/bench.rs` (`local-move`), `tooling/xtask/src/bench.rs` (`--budgets`)
- `apps/gpui/src/e2e/launch.rs`, `apps/gpui/src/e2e/perf.rs`
