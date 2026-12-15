# 0076. Page text is spoken, notices go through one live region, and every theme meets contrast floors

Status: Accepted, 2026-12-09.

## Context
GPUI puts only elements with an id and a role in the accessibility tree, so plain text (headings,
hints, clocks, player names, the evaluation bar) was invisible to screen readers. GPUI Kit's toast
has no role and no live setting, so no notice was spoken. Theme presets shipped colours read as text
at 2.6:1, control edges at 1.5:1, and a 1 px focus line. The spinner stood still with motion reduced.
A cached view reused from the last frame replays its layout and paint but no accessibility nodes,
while its parent is sent again with only the children drawn this frame; AccessKit replaces a node
it is sent, so any partial redraw (a clock's tick) took the rest of the page out of the tree.

## Decision
- While a screen reader is connected, the vendored GPUI draws every view each frame rather than
  reuse a cached one (`vendor/gpui/src/view.rs`), so each tree update is the whole tree. Drawing
  is slower then; replaying a view's nodes with its prepaint would keep the cache, at more patching.
- `kchess_ui::widgets::{heading, hint, spoken, spoken_heading, spoken_as}` give text a `Heading`
  (level 2 under the page's level 1, which the shell draws unseen) or `Label` node. A text node's id
  is its call site and its text, so one line drawing several stays several nodes.
- Every notice goes through `kchess_ui::notice::PushNotice::push_notice`, which shows the toast and
  writes its words into the shell's polite live region; `push_notification` is a disallowed method
  (`clippy.toml`). A zero-width space after every other notice makes a repeat a change to speak. The
  move box's refusal has a live region of its own, always drawn, for the same reason.
- `kchess_domain::theme::legible` lifts `--ui-border-accented` to 3:1 and every colour read as text
  to 4.5:1 against the background, mixing toward the text colour as little as it takes; the primary
  button's label is the background, so it rises with the primary. GPUI Kit's focus ring is kept, in
  the text colour. The board cursor is a black and a white ring, one of which stands out on any
  square.
- While the system asks for more contrast (`kchess_ui::contrast`), the High contrast theme is used
  in both modes, and Settings says so.
- With motion reduced the spinner is a still hourglass. A function asking for frame after frame
  must read `reduce_motion` (`gpui_lints` `unreduced_motion`). Durations and curves come from
  `kchess_ui::motion` (`SHORT`, `MEDIUM`, `LONG`, `decelerate`, `standard`).
- `kchess_ui::widgets::LiveRegion` (`live_region`, `unseen_heading`) speaks text whenever it
  changes, without moving the reader's place (a move just played, a game's result). GPUI's
  elements cannot mark themselves live, so it sets AccessKit's `live` to polite and puts its text
  in both the node's label and its value, since each platform adapter announces a live node when
  its text changes and macOS reads the value while Windows and Linux read the name. Its `id` keeps
  it the same node from frame to frame, so only a change of text is announced. It is unseen but not
  empty: a 1 px box in its parent's corner, since a node with no area may be left out of the tree.
- Secondary text has floors of its own, whatever a palette gives: `--ui-text-muted` is lifted to
  7:1 against the background (`MUTED_CONTRAST`) and `--ui-text-dimmed` to WCAG AA, 4.5:1
  (`DIMMED_CONTRAST`), each mixed toward the text colour as little as it takes
  (`Rgb::at_least`). Thin grey labels under these ratios read as blurred on a 1x display.

## Consequences
A preset's own colours may be darkened or lightened where they fail a floor. New text that matters
to a reader is drawn through these widgets; new notices cannot bypass the live region.

## Where
- `crates/kchess-ui/src/widgets/panel.rs`, `crates/kchess-ui/src/widgets/mod.rs`
- `crates/kchess-ui/src/notice.rs`, `apps/gpui/src/shell.rs`
- `crates/kchess-domain/src/theme.rs`, `crates/kchess-ui/src/theme.rs`
- `crates/kchess-ui/src/contrast.rs`, `crates/kchess-ui/src/motion.rs`
- `tooling/xtask/src/gpui_lints/motion.rs`
- `vendor/gpui/src/view.rs`; `apps/gpui/src/e2e/audit.rs` reads the tree after a partial redraw
- `crates/kchess-ui/src/widgets/mod.rs`: `LiveRegion`, `live_region`, `unseen_heading`
- `crates/kchess-domain/src/theme.rs`: `MUTED_CONTRAST`, `DIMMED_CONTRAST`, `colors`
