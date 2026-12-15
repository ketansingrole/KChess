#![cfg(target_os = "windows")]

mod clipboard;
mod destination_list;
mod dialog;
mod direct_manipulation;
mod direct_write;
mod dispatcher;
mod display;
mod events;
mod graphics;
mod keyboard;
mod platform;
mod system_notifications;
mod system_settings;
mod util;
mod vsync;
mod window;
mod wrapper;

pub(crate) use clipboard::*;
pub(crate) use destination_list::*;
pub(crate) use direct_write::*;
pub(crate) use dispatcher::*;
pub(crate) use display::*;
pub(crate) use events::*;
pub(crate) use keyboard::*;
pub(crate) use platform::*;
pub(crate) use system_notifications::*;
pub(crate) use system_settings::*;
pub(crate) use util::*;
pub(crate) use vsync::*;
pub(crate) use window::*;
pub(crate) use wrapper::*;

pub use platform::WindowsPlatform;
/// KChess patch: what the app's offscreen screenshot tests draw with: the Direct3D 11 renderer
/// its windows draw with, offscreen, with the text settings a window is given.
#[cfg(all(feature = "test-support", feature = "d3d11"))]
pub fn headless_renderer() -> anyhow::Result<Box<dyn gpui::PlatformHeadlessRenderer>> {
    Ok(Box::new(gpui_renderer_d3d11::D3D11HeadlessRenderer::new(
        system_font_rendering_params().into(),
    )?))
}

/// KChess patch: the text system the app shapes with, for its offscreen screenshot tests.
#[cfg(feature = "test-support")]
pub fn direct_write_text_system() -> anyhow::Result<std::sync::Arc<dyn gpui::PlatformTextSystem>> {
    Ok(std::sync::Arc::new(DirectWriteTextSystem::new()?))
}

pub(crate) use windows::Win32::Foundation::HWND;
