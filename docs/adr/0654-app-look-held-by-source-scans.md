# 0654. Ticking times use tabular figures, selects are named where built, and the look and feel is read in one call

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Some rules of the app's look hold across every page, and no test of one page can see them:

- A large ticking time drawn in proportional figures shifts its digits sideways on every tick.
  The title bar's "Updating N%" is anchored on the right, so a proportional figure moved the
  button's left edge with every percent.
- A GPUI Kit `Select`'s placeholder and value are never its accessible name (GPUI Kit 0.9). Most
  of the unnamed selects sat behind a connected account, where the end-to-end audit cannot reach.
- `settings::frontend(cx)` reads the player's look and feel in one call, and 37 hand-written
  five-line chains of `global::<SettingsHandle>().0.read(cx).settings.frontend` had grown beside
  it.

## Decision
- The clocks of Puzzle Rush, timed practice runs and Over the board's chess clock draw through
  `widgets::timer`, and the title bar's update button uses `widgets::tabular()` figures.
- Each `Select` is given its `accessibility_label` in the builder chain that makes it.
- The app reads its look and feel through `settings::frontend(cx)` only.
- A player's clock (`clock`) is centred in its 72px minimum width, not right-aligned: a short time
  ("5:00") right-aligned left a gap on its left. It draws in `tabular()` figures so it holds still
  as it counts down.

Tests over the app's shipped sources (`app_sources`, test modules left out) hold each:
`ticking_times_in_the_app_hold_still`, `every_select_in_the_app_is_named` and
`the_app_reads_its_look_and_feel_in_one_call`.

## Consequences
A new ticking time draws through `widgets::timer`; a new select names itself where it is built;
a new reader of the look and feel calls `settings::frontend`. The scans read text, not syntax: a
`Select` is looked for within the eight lines after `Select::new(`, the title bar button by its
function `title_bar_button`, so moving or renaming those needs the tests to follow.

## Where
- `tooling/xtask/src/boundaries/look.rs`: `proportional_timers`, `unnamed_selects`, `frontend_read_by_hand`
- `crates/kchess-ui-board/src/widgets/players.rs`: `timer`, `clock`
- `crates/kchess-ui/src/widgets/badges.rs`: `tabular`
- `apps/gpui/src/updates/view.rs`: `title_bar_button`
- `crates/kchess-ui-app/src/settings.rs`: `frontend`
