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

## What the patch does: an opaque window on the screen's own visual

The published X11 backend opens every window on a 32-bit visual with an alpha channel when the
X server offers one, so that a window can turn transparent later. Mesa's software Vulkan (no GPU,
or no DRI3: Xvfb, VNC, xrdp, many virtual machines) sends each frame to the X server with
`xcb_put_image` at depth 24 in Mesa 23 (Ubuntu 22.04, Debian 12), which a 32-bit window refuses
with `BadMatch`: every frame is drawn and lost, and the window stays black, or invisible under a
compositing manager. The AppImage catalog's test found it so. Newer Mesa sends the window's own
depth.

The patch (`window_visual` in `src/linux/x11/window.rs`) opens a window on the screen's own visual
unless it asks for a transparent or blurred background when it opens
(`WindowParams::window_background`, `vendor/gpui/KCHESS-PATCH.md`). KChess's windows are opaque.
A window opened opaque and made transparent later stays opaque on X11. CI reads the window back
from Xvfb and fails if it shows one colour (`.github/workflows/ci.yml`).

## What the patch does: an X11 window that rests while nothing changes

The published X11 backend asks each visible window for a frame at the display's rate for as long as
it is open, though nearly every one is refused because nothing changed: 67 wake-ups a second with
KChess idle. Wayland and macOS ask only when a frame is wanted.

The patch (`FrameClock` in `src/linux/x11/window.rs`) uses the same signals, `frame_waker` and
`schedule_frame`. The refresh loop keeps the display's rate while frames are wanted and for
`FRAMES_LINGER` after, then ticks once a `RESTING_INTERVAL`. A frame wanted meanwhile starts the
loop again at once, through a ping, since the client may be borrowed where the frame is asked for.
The loop never stops altogether: each tick also reads X events that a reply or the Vulkan driver
moved into xcb's queue, which do not wake the event loop. A frame after a rest comes sooner than
before, as it no longer waits for the next tick.

`rg "KChess patch" vendor/gpui_platform_linux` lists the changed lines. When GPUI is updated, take the
new release's crate and apply them again, unless its Linux backend has learned `set_min_size`,
rests while nothing changes, or opens opaque windows on an opaque visual.
