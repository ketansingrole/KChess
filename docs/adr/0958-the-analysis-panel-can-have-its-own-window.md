# 0958. The analysis panel can have its own window, beside one main window

Status: Accepted, 2026-12-24.

## Context
Players with two screens ask for the board on one and the moves, engine and explorer on the other.
KChess had one window, and code took "the active window" or "the first window" to mean it. GPUI
binds an input's entity to the window it was made in.

## Decision
- **One main window, recorded when it opens.** `main_window` holds it. Pages, dialogs, settings and
  links asked for beside it are done in it (`in_main`), and closing it closes the others.
- **The page stays one entity.** The panel's window draws the same `AnalysisPage`, so moves, engine
  and undo have one state. Only the inputs (`Fields`: explorer, notes, number of lines) are made
  again in the window the panel moves to.
- **The core hears one focus**: KChess is in front while any of its windows is.
- **The window's place is kept as a view preference**, checked against the screens there are, by
  the code that keeps the main window's (`kchess_ui_nav::window_state`).

## Consequences
What is typed in the explorer's filters starts again when the panel moves. The panel's window is not
opened again at launch. While another page is shown the panel's window says so and offers the board.
Another panel in a window needs the same split of its inputs.

## Where
- `crates/kchess-ui-app/src/main_window.rs`
- `crates/kchess-page-analysis/src/panel_window.rs`: `Place`, `Fields`, `PanelWindow`
- `crates/kchess-ui-nav/src/window_state.rs`, `crates/kchess-ui-nav/src/interface_zoom.rs`
