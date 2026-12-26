use std::time::Duration;

use gpui_kit::component::animation::cubic_bezier;
use gpui_kit::{App, Global};

pub const SHORT: Duration = Duration::from_millis(150);
pub const MEDIUM: Duration = Duration::from_millis(250);
pub const LONG: Duration = Duration::from_millis(400);

pub fn decelerate(t: f32) -> f32 {
    cubic_bezier(0.05, 0.7, 0.1, 1.)(t)
}

pub fn standard(t: f32) -> f32 {
    cubic_bezier(0.2, 0., 0., 1.)(t)
}

pub fn ease_in_out(t: f32) -> f32 {
    cubic_bezier(0.77, 0., 0.175, 1.)(t)
}

struct FollowSystem;

impl Global for FollowSystem {}

struct Chosen;

impl Global for Chosen {}

pub fn init(cx: &mut App) {
    cx.set_global(FollowSystem);
    refresh(cx);
}

pub fn choose(on: bool, cx: &mut App) {
    if on == cx.has_global::<Chosen>() {
        return;
    }
    if on {
        cx.set_global(Chosen);
    } else {
        cx.remove_global::<Chosen>();
    }
    refresh(cx);
}

pub fn refresh(cx: &mut App) {
    if !cx.has_global::<FollowSystem>() {
        return;
    }
    if cx.has_global::<Chosen>() {
        apply(true, cx);
        return;
    }
    #[cfg(target_os = "linux")]
    cx.spawn(async move |cx| {
        let reduce = cx
            .background_executor()
            .spawn(async { system_reduces_motion() })
            .await;
        cx.update(|cx| apply(reduce, cx));
    })
    .detach();
    #[cfg(not(target_os = "linux"))]
    apply(system_reduces_motion(), cx);
}

fn apply(reduce: bool, cx: &mut App) {
    if reduce != cx.reduce_motion() {
        crate::log(
            cx,
            kchess_contracts::Level::Debug,
            "motion",
            &format!("Reduced motion {}", if reduce { "on" } else { "off" }),
        );
        cx.set_reduce_motion(reduce);
    }
}

#[cfg(target_os = "macos")]
fn system_reduces_motion() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "SystemParametersInfoW writes the setting through a pointer"
)]
fn system_reduces_motion() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut animate: i32 = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to the pointer, which lives on the stack
    // for the call.
    let read = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animate).cast(), 0)
    };
    read != 0 && animate == 0
}

#[cfg(target_os = "linux")]
fn system_reduces_motion() -> bool {
    let gnome = crate::gsettings::get("org.gnome.desktop.interface", "enable-animations")
        .and_then(|printed| gnome_reduces(&printed));
    gnome.unwrap_or_else(|| {
        dirs::config_dir()
            .and_then(|dir| std::fs::read_to_string(dir.join("kdeglobals")).ok())
            .is_some_and(|globals| kde_reduces(&globals))
    })
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
fn system_reduces_motion() -> bool {
    false
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn gnome_reduces(printed: &str) -> Option<bool> {
    match printed.trim() {
        "false" => Some(true),
        "true" => Some(false),
        _ => None,
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn kde_reduces(globals: &str) -> bool {
    let mut in_kde = false;
    for line in globals.lines().map(str::trim) {
        if line.starts_with('[') {
            in_kde = line == "[KDE]";
        } else if in_kde && let Some(factor) = line.strip_prefix("AnimationDurationFactor=") {
            return factor
                .trim()
                .parse::<f32>()
                .is_ok_and(|factor| factor == 0.);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curves_start_at_rest_and_end_there() {
        for curve in [decelerate, standard] {
            assert!(curve(0.).abs() < 1e-3);
            assert!((curve(1.) - 1.).abs() < 1e-3);
            assert!(curve(0.5) > 0.5, "both front-load their movement");
        }
        assert!(SHORT < MEDIUM && MEDIUM < LONG);
    }
}
