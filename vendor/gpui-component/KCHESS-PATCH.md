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
defaults to GPUI Kit's own), and `crates/kchess-ui-nav/src/shell.rs` passes KChess's text.
That audit keeps it: the crate's own tests read files of GPUI Kit's repository and do not build
here.

## The frame of a zoomed window

KChess scales the whole window (`Window::set_zoom`, `vendor/gpui/KCHESS-PATCH.md`), so its layout
and pointer are in zoomed pixels while `Window::window_bounds` stays in window points.
`WindowBorder` (`src/window_border.rs`) and `PopupMenu`'s height (`src/menu/popup_menu.rs`) took
the window's size from there, so at any size but 100% the right and bottom resize edges and the
shadow of a client-decorated window (GNOME on Wayland) were in the wrong place. They now use
`Window::viewport_size`, and the shadow keeps its size in window points, so the compositor is told
one frame width at every zoom. `apps/gpui/src/gpui_patches.rs` checks the edges.

## A spinner the window turns

`Spinner` (`src/spinner.rs`) turned its icon with `with_animation`, which asks for a frame and
draws the view around the spinner again, at the display's rate, for as long as it turns: a page
whose engine was thinking drew itself again on every frame for a 12 px icon. The spinner now gives
its icon a `TimedTransformation` (`Icon::timed_transform` in `src/icon.rs`), which GPUI plays as it
presents, without drawing any view, at most `MAX_FPS` times a second. `Spinner::ease` takes an
`Easing`, the easings such a transformation knows. `apps/gpui/src/gpui_patches.rs` checks it.

## A placeholder the window fades

`Skeleton` (`src/skeleton.rs`) pulsed with `with_animation` too, so every page with a placeholder
drew itself again on every frame for as long as it waited: 60 times a second, or 120 on a faster
display, on an Analysis board waiting for lines. It now paints its bar with
`Window::paint_fading_quad` (`vendor/gpui/KCHESS-PATCH.md`), at the spinner's `MAX_FPS`, which looks
the same and stands still with reduced motion as before. `apps/gpui/src/gpui_patches.rs` checks it.

Take these patches to a newer GPUI Kit until it does the same itself.
