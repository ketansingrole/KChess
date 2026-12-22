# 0081. The smallest window follows the interface size, and one size class lays out every page

Status: Accepted, 2026-12-09. Its Linux consequence is superseded by [0210](0210-linux-window-keeps-its-smallest-size.md).

## Context
KChess's window could not be made smaller than 640×620 points, whatever the interface size. At
300% the page had 213×207 of the app's own pixels, smaller than any page is laid out for. Pages
also decided when to stack or drop columns on their own, at 620, 720, 860, 900 and 1060 px, some
measured against the window and some against the page, so a closed sidebar or a larger interface
size changed one page and not the next.

Apple's Human Interface Guidelines ask that a window's minimum size keep its content usable, and
that a Mac app scale its interface without clipping it. Windows offers a display only the scale
factors that still leave a usable workspace (1920×1080 stops at 175%), and its guidance for
resizable windows asks for a minimum size below which the layout no longer works. Neither platform
offers a zoom that shrinks the workspace below the app's own minimum.

## Decision
- The smallest window is 640×620 of the app's pixels at every interface size: its size in window
  points is that times the zoom (`interface_zoom::smallest_window`), set on the window each time
  the zoom changes (`Window::set_min_size`, a KChess patch to GPUI) and the window grown to it.
- The interface size is held to the largest step whose smallest window fits on the window's
  display (`interface_zoom::largest_fitting`): 150% on a 1920×1080 display, 125% on a 1440×900
  one, 300% on 4K. A step chosen on a larger display is kept, and used again there; Settings lists
  only the steps that fit, and ⌘+ stops at the last of them.
- One size class (`kchess_ui_nav::size_class::SizeClass`) is measured from the page area, never
  the window: Compact below 640 px, Medium to 840, Expanded to 1200, Large above. The steps are
  Material 3's window size classes, except Compact ends at 640 rather than 600: a board beside its
  panel needs 616 px, and 640 is the page KChess's smallest window gives with the sidebar closed.
  A page that stacks or drops columns asks the class; Settings asks it of its dialog.
- A compact Settings dialog shows its category list or one category, with a way back to the list,
  as iOS and macOS System Settings do in a narrow window.
- On Auto, the size follows the display: when the window's bounds change, the shell applies
  the zoom again if the display calls for another (`Workspace::follow_window`).

## Consequences
A large interface size on a small display is held lower than the person chose; the larger step
comes back on a larger display. Linux's GPUI backend is not patched, so there the window can still
be dragged below the smallest size after the zoom grew, though it grows to it on every change. A
new page lays out by the size class, not a width of its own.

## Where
- `crates/kchess-ui-nav/src/interface_zoom.rs`: `smallest_window`, `largest_fitting`, `apply`
- `crates/kchess-ui-nav/src/size_class.rs`
- `crates/kchess-ui-nav/src/play_layout.rs`: `board_size_around`
- `apps/gpui/src/shell/settings_dialog.rs`: `Pane`
- `vendor/gpui/KCHESS-PATCH.md`: `Window::set_min_size`
- `apps/gpui/src/shell.rs`: `Workspace::follow_window`
- `crates/kchess-page-home/src/lib.rs`: `HomePage::area`
