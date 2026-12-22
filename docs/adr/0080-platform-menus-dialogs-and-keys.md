# 0080. One set of menus, dialogs and key names, each in the platform's own form

Status: Accepted, 2026-12-09. Its F1 and ⌘? bindings are superseded by [0212](0212-f1-opens-help.md).

## Context
KChess runs on macOS, Windows and Linux. macOS draws the menus `cx.set_menus` gives it in its menu
bar; GPUI's Windows and Linux backends only store them, so those players had no visible menu.
Each platform also orders a dialog's buttons and writes shortcuts its own way, and Apple, Microsoft
and GNOME agree that Return must never run a destructive button.

## Decision
- One definition of the menus (`menu::menus`), built from a `MenuState` of the window in front:
  toggles name what they do (Show/Hide Sidebar, Enter/Exit Full Screen) or carry a checkmark, and
  the page shown is ticked in Go. The menus are set again only when that state changes.
- macOS shows them in its menu bar with its own KChess menu (About, Settings, Services, Hide,
  Quit). Windows and Linux show the same menus as submenus of one button at the top bar's right end
  (`primary_menu`), opened by F10; Settings and Quit (Exit on Windows) end File, About heads Help.
- Every dialog row goes through `widgets::dialog_footer`, given dismissing first and affirmative
  last; `platform_order` reverses it on Windows. Alerts go through `widgets::ask`, whose Return
  confirms except when the confirming button is a danger button, where it cancels.
- Shortcut labels come from `kchess_ui::keys`: macOS's glyphs run together (⇧⌘P), elsewhere the
  modifiers are spelled out and joined with "+" (Ctrl+Shift+P), as GPUI Kit's own `Kbd` writes them.
- Windows and Linux bind F1 (shortcuts), F10 (menu), F11 (full screen) and the Menu key (context
  menu); every platform binds ⌘?/Ctrl+? and F6 (between the sidebar and the page). ⌘W closes
  Settings when it is open.

## Consequences
A menu item is added once and appears on every platform. A new dialog that builds its own button
row outside `dialog_footer` or `ask` breaks the Windows order.

## Where
- `apps/gpui/src/menu.rs`: `MenuState`, `menus`, `follow`
- `apps/gpui/src/primary_menu.rs`
- `apps/gpui/src/shell.rs`: `menu_state`, `follow_in_menus`, `close_settings`, `focus_other_pane`
- `crates/kchess-ui/src/widgets/dialogs.rs`: `ask`, `return_confirms`, `platform_order`, `confirm_danger` (its danger button beside Cancel, so Return cancels)
- `crates/kchess-ui/src/keys.rs`: `keystroke_label`
