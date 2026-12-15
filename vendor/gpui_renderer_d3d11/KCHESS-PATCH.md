# gpui_renderer_d3d11 0.3.0, patched for KChess

This is the published `gpui_renderer_d3d11` 0.3.0 crate (Zed's GPUI, Apache-2.0, see
`LICENSE-APACHE`), used through `[patch.crates-io]` in the workspace `Cargo.toml`. It is the
Direct3D 11 renderer that `gpui_platform_windows` draws its windows with (0.3.16 moved it out of that
crate, then named `gpui-pre-d3d11`). Everything is unchanged except for the lines marked `KChess patch`.

## What the patch does: drawing offscreen for screenshots

GPUI renders offscreen for tests through a `PlatformHeadlessRenderer`, and has one for macOS
(Metal) and Linux (wgpu) but none for Windows, so the app's offscreen screenshot tests
(`apps/gpui/src/e2e/screens.rs`) could not run there. With the `test-support` feature:

- `D3D11HeadlessRenderer` (`src/directx_renderer.rs`) is the renderer the app draws its windows
  with, created without a window: `DirectXResources::swap_chain` is an `Option`, and without one
  the render target is a texture of the swap chain's format, made again on resize. Each scene is
  drawn and read back with the existing `render_to_image`; there is nothing to present. It takes
  the first adapter with Direct3D 11, as windows do, which is WARP (software) on a machine without
  a GPU, such as CI's runners. A resize that fails is an error here, where a window's asks for the
  device to be made again.
- It draws text with the `FontRenderingParams` it is given; `gpui_platform_windows`'s
  `headless_renderer()` gives it the system's, as a window gets them.

Windowed drawing is unchanged: a window always has its swap chain.

`rg "KChess patch" vendor/gpui_renderer_d3d11` lists the changed lines. When GPUI is updated, take the
new release's crate and apply them again, unless it has a Windows headless renderer of its own.
0.3.16 is the first release with this crate: the patch moved here from `gpui_platform_windows` 0.3.15's
`src/directx_renderer.rs`, where a three-way merge carried it over unchanged, and its constructor
follows the renamed `D3D11Renderer`'s fields.
