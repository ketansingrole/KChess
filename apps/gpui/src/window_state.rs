use std::path::Path;

use crate::prefs::ViewPreference;
use gpui_kit::*;
use kchess_ui_nav::window_state::{self, Sizes};
pub(crate) use kchess_ui_nav::window_state::{WindowState, usable};

pub(crate) const MIN_SIZE: (f32, f32) = kchess_ui_nav::interface_zoom::SMALLEST_WINDOW_AT_100;
const SIZES: Sizes = Sizes {
    first: (1320., 880.),
    smallest: MIN_SIZE,
};
const LEGACY_FILE: &str = "window-state.json";

fn parse(text: &str) -> Option<WindowState> {
    usable(serde_json::from_str(text).ok()?)
}

pub(crate) fn read(cx: &App) -> Option<WindowState> {
    crate::prefs::get(cx).window_state.and_then(usable)
}

pub(crate) fn init(profile: &Path, cx: &mut App) {
    crate::prefs::take_file(cx, &profile.join(LEGACY_FILE), |text| {
        Some(ViewPreference::WindowState(Some(parse(text)?)))
    });
}

pub(crate) fn bounds(cx: &App) -> (Option<WindowBounds>, WindowState) {
    bounds_for(read(cx), cx)
}

pub(crate) fn bounds_for(
    saved: Option<WindowState>,
    cx: &App,
) -> (Option<WindowBounds>, WindowState) {
    window_state::bounds_for(SIZES, saved, cx)
}

pub(crate) fn track<V: 'static>(window: &mut Window, cx: &mut Context<V>) -> Subscription {
    window_state::track(window, cx, |state, cx| {
        crate::prefs::set(cx, ViewPreference::WindowState(Some(state)));
        crate::launch::remember(Some(state), cx);
    })
}
