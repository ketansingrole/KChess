use std::path::Path;

pub use actions::{ZoomIn, ZoomOut};

#[expect(
    clippy::disallowed_types,
    reason = "GPUI builds an action from its JSON in a keymap (Action::build)"
)]
mod actions {
    gpui_kit::actions!(kchess, [ZoomIn, ZoomOut]);
}

#[cfg(target_os = "macos")]
use crate::shell::TOPBAR_HEIGHT;
use gpui_kit::*;
use kchess_ui_app::prefs::ViewPreference;

const LEGACY_FILE: &str = "interface-zoom.json";

#[derive(serde::Deserialize)]
struct LegacyFile {
    #[serde(default)]
    zoom: Option<LegacyZoom>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum LegacyZoom {
    Percent(u64),
    Other(serde::de::IgnoredAny),
}

pub const PERCENTS: [u16; 13] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300];

pub const SMALLEST_WINDOW_AT_100: (f32, f32) = (640., 620.);

const DESIGN_WORKSPACE_LONG_SIDE: f32 = 2560.;
const DESIGN_WORKSPACE_SHORT_SIDE: f32 = 1360.;
const TASKBAR_SLACK_PERCENT: f32 = 3.;
#[cfg(target_os = "macos")]
const TRAFFIC_LIGHT_X: f32 = 12.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Auto,
    Percent(u16),
}

impl Setting {
    fn of(percent: Option<u16>) -> Setting {
        percent
            .filter(|n| PERCENTS.contains(n))
            .map_or(Setting::Auto, Setting::Percent)
    }

    fn from_legacy_file(text: &str) -> Option<Setting> {
        let saved: LegacyFile = serde_json::from_str(text).ok()?;
        Some(Setting::of(match saved.zoom {
            Some(LegacyZoom::Percent(n)) => u16::try_from(n).ok(),
            Some(LegacyZoom::Other(_)) | None => None,
        }))
    }

    fn preference(self) -> ViewPreference {
        ViewPreference::InterfaceZoom(match self {
            Setting::Auto => None,
            Setting::Percent(percent) => Some(percent),
        })
    }
}

pub(crate) fn auto_percent(width: f32, height: f32, text_scale: f32) -> u16 {
    let (long, short) = (width.max(height), width.min(height));
    let ratio = (long / DESIGN_WORKSPACE_LONG_SIDE).min(short / DESIGN_WORKSPACE_SHORT_SIDE) * 100.;
    let wanted = ratio.max(100.) * text_scale;
    PERCENTS
        .into_iter()
        .rev()
        .find(|step| *step >= 100 && f32::from(*step) <= wanted + TASKBAR_SLACK_PERCENT)
        .unwrap_or(100)
}

pub fn largest_fitting(width: f32, height: f32) -> u16 {
    PERCENTS
        .into_iter()
        .rev()
        .find(|step| {
            let (smallest_width, smallest_height) = smallest_window(*step);
            smallest_width <= width && smallest_height <= height
        })
        .unwrap_or(PERCENTS[0])
}

pub fn smallest_window(percent: u16) -> (f32, f32) {
    at_percent(SMALLEST_WINDOW_AT_100, percent)
}

fn at_percent((width, height): (f32, f32), percent: u16) -> (f32, f32) {
    let factor = f32::from(percent) / 100.;
    ((width * factor).round(), (height * factor).round())
}

#[doc(hidden)]
pub fn step(percent: u16, direction: i8) -> u16 {
    if direction > 0 {
        PERCENTS
            .into_iter()
            .find(|step| *step > percent)
            .unwrap_or(300)
    } else {
        PERCENTS
            .into_iter()
            .rev()
            .find(|step| *step < percent)
            .unwrap_or(PERCENTS[0])
    }
}

pub fn setting(cx: &App) -> Setting {
    Setting::of(kchess_ui_app::prefs::get(cx).interface_zoom)
}

pub fn init(profile: &Path, cx: &mut App) {
    kchess_ui_app::prefs::take_file(cx, &profile.join(LEGACY_FILE), |text| {
        Setting::from_legacy_file(text).map(Setting::preference)
    });
}

pub fn auto_for(window: &Window, cx: &App) -> u16 {
    window.display(cx).map_or(100, |display| {
        let area = display.visible_bounds().size;
        auto_percent(
            area.width.as_f32(),
            area.height.as_f32(),
            kchess_ui::text_scale::scale(cx),
        )
    })
}

pub fn largest_for(window: &Window, cx: &App) -> u16 {
    window
        .display(cx)
        .map_or(PERCENTS[PERCENTS.len() - 1], |display| {
            let area = display.visible_bounds().size;
            largest_fitting(area.width.as_f32(), area.height.as_f32())
        })
}

pub fn percent(window: &Window, cx: &App) -> u16 {
    let chosen = match setting(cx) {
        Setting::Auto => auto_for(window, cx),
        Setting::Percent(percent) => percent,
    };
    chosen.min(largest_for(window, cx))
}

pub fn apply(window: &mut Window, cx: &App) {
    apply_over(SMALLEST_WINDOW_AT_100, window, cx);
}

pub fn keep_up(smallest_at_100: (f32, f32), window: &mut Window, cx: &App) {
    let wanted = f32::from(percent(window, cx)) / 100.;
    if (wanted - window.zoom()).abs() > f32::EPSILON {
        apply_over(smallest_at_100, window, cx);
    }
}

pub fn apply_over(smallest_at_100: (f32, f32), window: &mut Window, cx: &App) {
    let percent = percent(window, cx);
    let factor = f32::from(percent) / 100.;
    window.set_zoom(factor);
    hold_smallest_window(at_percent(smallest_at_100, percent), window);
    #[cfg(target_os = "macos")]
    window.set_traffic_light_centre(traffic_lights(factor));
}

#[cfg(target_os = "macos")]
fn traffic_lights(factor: f32) -> Point<Pixels> {
    point(px(TRAFFIC_LIGHT_X), TOPBAR_HEIGHT * factor / 2.)
}

fn hold_smallest_window((width, height): (f32, f32), window: &mut Window) {
    let smallest = size(px(width), px(height));
    window.set_min_size(Some(smallest));
    let viewport = window.viewport_size();
    let content = size(
        viewport.width * window.zoom(),
        viewport.height * window.zoom(),
    );
    if content.width < smallest.width || content.height < smallest.height {
        window.resize(size(
            content.width.max(smallest.width),
            content.height.max(smallest.height),
        ));
    }
}

pub fn choose(chosen: Setting, window: &mut Window, cx: &mut App) {
    kchess_ui_app::prefs::set(cx, chosen.preference());
    if !kchess_ui_app::main_window::beside_main(window.window_handle(), cx) {
        apply(window, cx);
    }
}

pub fn step_window(direction: i8, window: &mut Window, cx: &mut App) {
    let setting = if direction == 0 {
        Setting::Auto
    } else {
        Setting::Percent(step(percent(window, cx), direction).min(largest_for(window, cx)))
    };
    choose(setting, window, cx);
}

#[cfg(test)]
mod tests {
    use super::auto_percent;
    use super::step;

    #[test]
    fn the_smallest_window_grows_with_the_interface() {
        assert_eq!(super::smallest_window(100), (640., 620.));
        assert_eq!(super::smallest_window(150), (960., 930.));
        assert_eq!(super::smallest_window(300), (1920., 1860.));
    }

    #[test]
    fn the_largest_step_keeps_the_smallest_window_on_the_display() {
        assert_eq!(super::largest_fitting(1920., 1080.), 150);
        assert_eq!(super::largest_fitting(1440., 875.), 125);
        assert_eq!(super::largest_fitting(2560., 1415.), 200);
        assert_eq!(super::largest_fitting(3840., 2135.), 300);
        assert_eq!(super::largest_fitting(1280., 720.), 110);
        assert_eq!(super::largest_fitting(300., 300.), 50);
    }

    #[test]
    fn auto_never_asks_for_more_than_fits() {
        for (width, height) in [
            (1280., 760.),
            (3840., 2120.),
            (5120., 2850.),
            (7680., 4280.),
        ] {
            assert!(auto_percent(width, height, 1.) <= super::largest_fitting(width, height));
        }
    }

    #[test]
    fn auto_grows_with_the_systems_text_size() {
        assert_eq!(auto_percent(1920., 1040., 1.), 100);
        assert_eq!(auto_percent(1920., 1040., 1.25), 125);
        assert_eq!(auto_percent(1920., 1040., 1.5), 150);
        assert_eq!(auto_percent(3840., 2120., 1.), 150);
        assert_eq!(auto_percent(3840., 2120., 1.25), 175);
        assert_eq!(auto_percent(1920., 1040., 1.1), 110);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn traffic_lights_centre_on_the_top_bar_12pt_in() {
        use gpui_kit::px;
        for factor in [0.5, 0.76, 1., 1.25, 2.] {
            let centre = super::traffic_lights(factor);
            assert_eq!(centre.x, px(12.), "beside the toggle at {factor}");
            let middle = super::TOPBAR_HEIGHT * factor / 2.;
            assert_eq!(centre.y, middle, "on the top bar's middle at {factor}");
        }
    }

    #[test]
    fn steps_hold_at_the_ends() {
        assert_eq!(step(100, 1), 110);
        assert_eq!(step(100, -1), 90);
        assert_eq!(step(300, 1), 300);
        assert_eq!(step(50, -1), 50);
        assert_eq!(step(133, 1), 150);
    }
}
