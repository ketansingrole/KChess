# gpui_platform_windows 0.3.0, patched for KChess

This is the published `gpui_platform_windows` 0.3.0 crate (Zed's GPUI, Apache-2.0, see `LICENSE-APACHE`), used
through `[patch.crates-io]` in the workspace `Cargo.toml`. Everything is unchanged except for the
lines marked `KChess patch`.

## What the patch does: notifications answered with typed text

GPUI's system notifications carry buttons, and a response names the button pressed, but nothing
can be typed into one. KChess lets a correspondence game's "your move" notification take a move
(`apps/gpui/src/notifications/move_reply.rs`). GPUI's notification types are left as they are; the
patch keeps to a convention instead:

- A `SystemNotificationAction` whose `id` starts with `input:` is a text box with its button.
  Its `label` is the button's title, then after a tab the box's placeholder
  (`"Play\tYour move, such as Nf3"`). At most one such action is shown per notification.
- When it is answered, the response's `action_id` is that id, a newline, then what was typed
  (`"input:move\ne4"`).

Here that is a toast's text box: an `<input>` before the buttons, its button pointing at it with `hint-inputId`, and the typed text read from `ToastActivatedEventArgs::UserInput` (which needs the `Foundation_Collections` feature, added to `Cargo.toml`). A backend without the patch (Linux) shows the button alone, whose response
is its id without text.

## The smallest size changed while the window is open

`set_min_size` (declared in `gpui`, `Window::set_min_size`, ADR 0081) keeps the size in a `Cell`
that `WM_GETMINMAXINFO` reads.

`rg "KChess patch" vendor/gpui_platform_windows` lists the changed lines. When GPUI is updated, take the new
release's crate and apply them again, unless it has learned typed replies of its own.

## What the patch does: drawing offscreen for screenshots

GPUI has no headless renderer for Windows, so the app's offscreen screenshot tests
(`apps/gpui/src/e2e/screens.rs`) draw with the Direct3D 11 renderer its windows use, offscreen:
`vendor/gpui_renderer_d3d11` adds it (its own `KCHESS-PATCH.md`). With the `test-support` feature:

- `headless_renderer()` (`src/gpui_platform_windows.rs`) makes it, with the text settings a window is given
  (`system_font_rendering_params`).
- `direct_write_text_system()` gives the tests the DirectWrite text system the app shapes with,
  which a headless platform replaces with a no-op one.

Until 0.3.15 the renderer, and this patch's part of it, lived here in `src/directx_renderer.rs`.
