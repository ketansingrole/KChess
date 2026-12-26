# gpui 0.3.0, patched for KChess

This is the published `gpui` 0.3.0 crate (Zed's GPUI, Apache-2.0, see `LICENSE-APACHE`),
used through `[patch.crates-io]` in the workspace `Cargo.toml`. Its `examples/` and `tests/`
are left out, and so are their targets in `Cargo.toml`. Everything else is unchanged except for
the lines marked `KChess patch`, which add a **window zoom** for the GPUI app's Settings →
Interface size: the whole window scales like a browser's page zoom (GPUI Kit sizes its widgets
in pixels, so scaling `rem` alone could not do this), make **reusing cached views** cheaper,
draw **icons with the drawing made for their size**, and **fade quads without drawing** (see below).

## What the zoom patch does

- `Window::zoom` / `Window::set_zoom` (`src/window.rs`). The zoom multiplies the display's scale
  factor, so everything is drawn `zoom` times larger and stays sharp. The logical viewport is
  `1 / zoom` the window's size.
- Input from the platform (`on_input` in `src/window.rs`) is converted by `PlatformInput::scaled`
  (`src/interactive.rs`). This covers pointer, touch, gesture and file-drop positions, and pixel
  scroll distances, from window points into zoomed pixels. Events that GPUI dispatches again
  internally are already converted.
- Positions handed back to the platform are converted the other way: IME caret and candidate
  bounds (`PlatformInputHandler::bounds_for_range`, `invalidate_character_coordinates`) and the
  point lookups (`character_index_for_point`) in `src/platform.rs`.
- `bounds_changed` keeps the zoom when the window is resized or moves to another display.
  Like upstream's change of display scale (0.3.15), a change of zoom clears the layout cache,
  whose layouts are in device pixels.

A second, test-only patch makes the test platform's `show_window_menu` and `start_window_move`
(`src/platform/test/window.rs`) do nothing instead of panicking, so the app's end-to-end tests
(`apps/gpui/src/e2e`) can click controls drawn over its title bar.

A third, test-only patch adds `Window::window_control_at` (`src/window.rs`), which answers as the
platform's title-bar hit test does, so the end-to-end tests can check that controls drawn over the
title bar take their own clicks on Windows.

A test-only patch counts the window's **zoom requests** (`TestWindow::zoom_requests`, read
through `Window::zoom_requests`): the test platform's `zoom` and `titlebar_double_click` add one
each instead of panicking or doing nothing, so `e2e::shell` can check that one double click on the
title bar zooms or restores the window exactly once.

A test-only patch counts the app's **quit requests** (`TestAppContext::quit_requests`): the test
platform's `quit` adds one instead of doing nothing, so `e2e::background` can check that closing
the last window quits only when KChess asks to, never through GPUI's own `QuitMode`.

A test-only patch lists the views **notified while the window drew**
(`Window::views_notified_while_drawing`, `src/window.rs`), each with the app's own frames that
notified it. GPUI draws such a view again in the next frame, with every view it is in, so a page
whose `render` notifies is never reused from its cache. `e2e::stability` draws every page, tab and
Settings section and requires the list to be empty. A window records them only once a test asks
(`Window::record_views_notified_while_drawing`), the first eight of a frame, and resolves their
frames only when they are read: resolved for every notification in every test, the app's tests
took 10 to 25 s each on Windows, where symbols are slow to look up, and ran out of the job's hour.

A macOS patch adds `Window::set_traffic_light_centre` (`src/window.rs`, with its
`PlatformWindow` method in `src/platform.rs`): the traffic lights' middle goes on the line given,
whatever height the buttons have on that macOS. `vendor/gpui_platform_macos` implements it.

A fourth patch makes a reused view keep its **title-bar areas** (`Window::reuse_paint`, with
`PaintIndex::window_control_hitboxes_index`). Upstream replayed everything else a view paints but
not these, so a frame that reused the top bar left Windows with no drag area or window buttons
until the bar next drew: the bar could not move the window and the buttons did nothing.

The app sets the zoom (`crates/kchess-ui-nav/src/interface_zoom.rs`) and moves the macOS traffic lights to
stay centred on its top bar.

A patch adds `Window::set_min_size` (`src/window.rs`, with its `PlatformWindow` method in
`src/platform.rs`), so the window's smallest size can follow the interface size after the window
opened (ADR 0081): `vendor/gpui_platform_macos` sets the content's minimum size, `vendor/gpui_platform_windows`
keeps it in a `Cell` its `WM_GETMINMAXINFO` reads, `vendor/gpui_platform_linux` writes X11's
`WM_NORMAL_HINTS` and Wayland's `xdg_toplevel.set_min_size`, and the test platform records it
(`Window::min_size`).

## Reusing cached views

The app draws its shell, pages and their parts as cached views (`AnyView::cached`,
`apps/gpui/src/part.rs`), so a frame redraws only what changed and replays the rest. Three
patches make that replay cheaper, and one keeps shaped text; none changes what is drawn.

- **Cached views inside a redrawn cached view are reused** (`prepaint_view` in `src/view.rs`).
  Upstream set `window.refreshing` while a cached view drew again, so every cached view inside it
  drew again too: a page redrawn for its clock redrew its board and panel. Now only a window
  refresh redraws every view.
- **Only from the last frame** (`ViewElementState::drawn_in`, `Window::frames_drawn`). A cached
  view keeps the ranges of the frame it was last drawn or reused in. When a view around it was
  reused whole, those ranges point into an older frame, so it draws again instead (as upstream
  always did). Reusing stale ranges panicked in the text layout cache.
- **Replayed primitives keep their order** (`Scene::replay` in `src/scene.rs`,
  `BoundsTree::insert_span` in `src/bounds_tree.rs`). A reused view's primitives move up together
  above whatever the frame drew under their bounds so far, and their bounds go into the tree once,
  at the highest of their orders with the highest kind drawn there, so later primitives share that
  order only where upstream would let them. Each paint operation keeps the order its primitive was
  given, which replay offsets. Upstream inserted each primitive into the tree again. Inside a
  layer still being painted, and for native views and animated sprites, each is still inserted.

- **Shaped text is kept for a while** (`LineLayoutCacheState::retained` in
  `src/text_system/line_layout.rs`). Upstream kept a line's shaping for one frame after its
  last use, so a page opened again shaped all its text with CoreText again. Lines no frame has
  used for two frames are kept, up to 16,384 of them, and dropped when new fonts are added.
  Since 0.3.15 upstream keeps the unused lines that text still holds (its measurement was
  reused, so it is not shaped again) in the last frame's cache; only the lines nothing holds
  go to `retained`.
  `apps/gpui/src/gpui_patches.rs` checks it.

## Icons drawn for their size

An icon set draws each icon on a pixel grid; scaled to another size its lines fall between
pixels and blur on a 1x display (Lucide's 2-unit strokes on a 24-unit grid were 1.17 px wide at
14 px). The app's icons (`apps/gpui/assets/icons`, `cargo xtask icons`) come as `name.svg` plus
the drawings made for each size, `name@16.svg`, `name@20.svg` and so on.

- `SvgRenderer::render_alpha_mask` (`src/svg_renderer.rs`) draws `icons/name.svg` with the
  drawing `icon_drawing` picks. The size on screen depends on the icon's box in points alone: it
  is the size a 2x display draws (a drawing at its own size or scaled a whole number of times, at
  most 8/7 of the box, preferring the least scale that nearly fills it; a 16 px drawing keeps a
  margin, so it fits a 14 px box), the same in points on every display. That side is drawn with
  the drawing made for it, or one scaled a whole number of times; between drawings (a 125% or
  150% display), with the next larger drawing scaled down to it. The tile is that side, and
  `paint_svg` centres it in the icon's bounds as before. `paint_svg` passes the window's scale
  factor in `RenderSvgParams::scale_milli` for this. Choosing the size from each display's own
  pixels drew an 18 pt icon at 16 pt on a Retina Mac but 20 px at 100% on Windows, and an icon
  drawn at 16 px only at 10.7 pt at 150%.
- `icon_drawing_for` treats a size the asset source cannot load as absent: GPUI Kit's asset
  source answers an error for a file it does not have, which once hid every icon without a
  12 px drawing.

`apps/gpui/src/gpui_patches.rs` checks the choice and the lookup.

The app's end-to-end tests draw as the window does (cached views reused), and
`e2e::screens` checks that every page drawn again from its cached frame is pixel for pixel the
picture drawn afresh. `e2e::shell::tab_and_shift_tab_walk_the_same_controls` checks the tab order.

## Quads the window fades

A `TimedTransformation` moves an SVG as the window presents, without drawing any view, but nothing
did so for a quad, and a placeholder's bar takes any size, which as an SVG would be a new tile of
the atlas for each. `Window::paint_fading_quad` (`src/window.rs`) paints a quad whose background
fades by the alpha of such a transformation. The scene keeps it as it keeps an animated sprite's
(`QuadFade`, `Scene::insert_fading_quad` in `src/scene.rs`): applied in `advance_animations`,
counted in `animation_frame_interval`, inserted again on `replay`. A quad names its fade in its
background's padding (`Background::pad`), as a sprite names its animation in its own, so no
backend or shader changes. The test-only `Window::simulate_present` moves what the scene animates
as a present would. `apps/gpui/src/gpui_patches.rs` checks it, through a reused view too.

## The background a window opens with

`WindowParams::window_background` (`src/platform.rs`, set in `src/window.rs`) hands the platform
the `WindowOptions::window_background` a window opens with. Upstream sets it only after the
window exists (`set_background_appearance`), too late for the X11 backend, which picks the
window's visual when it creates it: with it, an opaque window gets an opaque visual
(`vendor/gpui_platform_linux/KCHESS-PATCH.md`).

## Upgrading GPUI

Copy the new release's `src`, `build.rs`, `resources`, `README.md`, `LICENSE-APACHE` and
`Cargo.toml` (dropping its example, test and bench targets) over this folder. Then re-apply the
`KChess patch` changes; `rg "KChess patch" vendor/gpui` lists them. Check them against the
new release, since input handling and view caching may have moved.

A three-way merge does most of it: the published the previous release as the base, this folder as one side and
the new release as the other (0.3.9 → 0.3.11 conflicted only in `src/window.rs` and
`src/text_system/line_layout.rs`; 0.3.11 → 0.3.12 merged cleanly). 0.3.12 → 0.3.14 reworked the
drawing order (primitives of different kinds share an order, layers are inserted when they end),
so the replay patch was rewritten for it; upstream had meanwhile taken the lazy tab order and the
atomics' `try_update`, which left the patch. 0.3.14 → 0.3.15 conflicted in `src/window.rs`
(`bounds_changed` now clears the layout cache on a new scale factor), in
`src/text_system/line_layout.rs` (upstream keeps held lines, see above) and in the dropped
example and test targets of `Cargo.toml`; the bounds tree now stores corners (`NodeBounds`), so
`insert_span` converts its bounds as `insert` does. 0.3.15 → 0.3.16 conflicted in
`src/window.rs` (`bounds_changed` syncs the display instead of the window bounds, and keeps the
zoom) and in `src/bounds_tree.rs`, which upstream rewrote as a paged tree in size tiers: it was
taken whole, and `insert_span` written again on it, sharing `insert`'s storing (`store`), which
drops bounds a stored one already answers for. 0.3.16 also opens windows on a later turn of the
loop (`App::open_window` returns a task), which the app and its tests wait for. gpui-pre 0.3.16 →
gpui 0.3.0 (GPUI Kit 1.0 moved from the `gpui-pre` prerelease crates to Zed's published `gpui`,
with the platforms renamed `gpui_platform_*` and the renderers `gpui_renderer_*`) applied every
patch with offsets; only the backends' crate roots were renamed (`gpui_windows.rs` →
`gpui_platform_windows.rs`, `gpui_d3d11.rs` → `gpui_renderer_d3d11.rs`). Keep the gpui-kit pin
in `apps/gpui/Cargo.toml` on the release whose `gpui` this folder holds.
