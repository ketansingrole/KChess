use gpui_kit::{App, Global};

struct FollowSystem;

impl Global for FollowSystem {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemTextScale(pub f32);

impl Global for SystemTextScale {}

pub const LARGEST: f32 = 3.;

pub fn init(cx: &mut App) {
    cx.set_global(FollowSystem);
    refresh(cx);
}

pub fn scale(cx: &App) -> f32 {
    cx.try_global::<SystemTextScale>()
        .map_or(1., |scale| scale.0)
}

pub fn refresh(cx: &mut App) {
    if !cx.has_global::<FollowSystem>() {
        return;
    }
    #[cfg(target_os = "linux")]
    cx.spawn(async move |cx| {
        let scale = cx
            .background_executor()
            .spawn(async { system_text_scale() })
            .await;
        cx.update(|cx| apply(scale, cx));
    })
    .detach();
    #[cfg(not(target_os = "linux"))]
    apply(system_text_scale(), cx);
}

pub fn apply(scale: f32, cx: &mut App) {
    let scale = SystemTextScale(held(scale));
    if cx.try_global::<SystemTextScale>().copied() != Some(scale) {
        cx.set_global(scale);
    }
}

fn held(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(1., LARGEST)
    } else {
        1.
    }
}

#[cfg(target_os = "linux")]
fn system_text_scale() -> f32 {
    crate::gsettings::get("org.gnome.desktop.interface", "text-scaling-factor")
        .and_then(|printed| gnome_scale(&printed))
        .unwrap_or(1.)
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "RegGetValueW writes the value through a pointer"
)]
fn system_text_scale() -> f32 {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let key: Vec<u16> = "Software\\Microsoft\\Accessibility\0"
        .encode_utf16()
        .collect();
    let name: Vec<u16> = "TextScaleFactor\0".encode_utf16().collect();
    let mut percent: u32 = 100;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the key and value names are NUL-terminated UTF-16 that outlive the call, and the
    // value is written into a u32 on the stack whose size is given; a missing value writes nothing.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut percent).cast(),
            &raw mut size,
        )
    };
    if read == 0 { percent as f32 / 100. } else { 1. }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn system_text_scale() -> f32 {
    1.
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn gnome_scale(printed: &str) -> Option<f32> {
    printed.trim().parse::<f32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnome_text_scaling_is_read() {
        assert_eq!(gnome_scale("1.25\n"), Some(1.25));
        assert_eq!(gnome_scale("1.0\n"), Some(1.));
        assert_eq!(gnome_scale("No such key\n"), None);
    }

    #[test]
    fn a_scale_is_held_between_normal_and_the_largest() {
        assert_eq!(held(0.8), 1.);
        assert_eq!(held(1.5), 1.5);
        assert_eq!(held(9.), LARGEST);
        assert_eq!(held(f32::NAN), 1.);
    }

    #[gpui_kit::test]
    fn the_harness_keeps_normal_text(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            refresh(cx);
            assert_eq!(scale(cx), 1.);
            apply(1.25, cx);
            assert_eq!(scale(cx), 1.25);
        });
    }
}
