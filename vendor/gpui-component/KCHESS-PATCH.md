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

Take this patch to a newer GPUI Kit until it does the same itself.
