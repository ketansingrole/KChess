# gpui_platform_linux 0.3.0, patched for KChess

This is the published `gpui_platform_linux` 0.3.0 crate (Zed's GPUI, Apache-2.0, see
`LICENSE-APACHE`), used through `[patch.crates-io]` in the workspace `Cargo.toml`. Everything is
unchanged except for the lines marked `KChess patch`.

## What the patch does: a smallest window size set after the window opened

KChess's smallest window grows with the interface size (ADR 0081, ADR 0210), set through
`Window::set_min_size` (`vendor/gpui/KCHESS-PATCH.md`). The published backend reads
`WindowOptions::window_min_size` once, when the window opens, and leaves the platform method a
no-op, so a window at 200% could be dragged down to the size it opened with. The patch implements
`PlatformWindow::set_min_size`:

- X11 (`src/linux/x11/window.rs`): `WM_NORMAL_HINTS` written again with the new minimum, in the
  window's device pixels, and the maximum the GPU can draw, as the window was opened with.
- Wayland (`src/linux/wayland/window.rs`): `xdg_toplevel.set_min_size`, in surface coordinates,
  applied by the compositor at the next commit. A window without an `xdg_toplevel` (a layer
  surface or a popup) is left alone.

`rg "KChess patch" vendor/gpui_platform_linux` lists the changed lines. When GPUI is updated, take the
new release's crate and apply them again, unless its Linux backend has learned `set_min_size`.
