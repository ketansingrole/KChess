# gpui-component 1.0.0, patched for KChess

This is the published `gpui-component` 1.0.0 crate (GPUI Kit's components, Apache-2.0, see
`LICENSE-APACHE`), used through `[patch.crates-io]` in the workspace `Cargo.toml`. Its `tests/`
are left out, and so are their targets in `Cargo.toml`. Everything else is unchanged except for
the lines marked `KChess patch`.

## Shift+F10 on a sidebar row

`SidebarMenu` (`src/sidebar/menu.rs`) is one Tab stop: the arrows move a focused row inside it,
and focus stays on the menu. A row's context menu listened for `ShowContextMenu` on the row, so
Shift+F10 and the Menu key never reached it. The menu now keeps the focused row's keyboard
trigger (`MenuFocus::row_menu`) as it draws, and opens that row's context menu on
`ShowContextMenu`, as GPUI Kit's `Tree` does for its selected row. Since 1.0 a row's context
menu wraps the row (`with_context_menu`), which keeps the focused row's trigger.

## The title bar's window buttons named in KChess's language

1.0 names the title bar's Minimize, Maximize, Restore and Close buttons for assistive technology
from GPUI Kit's own translations (`TitleBar` in `src/title_bar.rs`), which have no German and
follow a locale KChess never sets, so on Windows they stayed in English after the interface
language changed (`e2e::audit::every_page_relabels_itself_when_the_language_changes`).
`TitleBar::window_control_labels` takes the names from the caller (`WindowControlLabels`, which
defaults to GPUI Kit's own), and `apps/gpui/src/launch.rs` passes KChess's text.
That audit keeps it: the crate's own tests read files of GPUI Kit's repository and do not build
here.

Take these patches to a newer GPUI Kit until it does the same itself.
