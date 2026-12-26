use gpui_kit::{App, Global};

pub const HIGH_CONTRAST_THEME: &str = "high-contrast";

struct FollowSystem;

impl Global for FollowSystem {}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct SystemContrast(pub bool);

impl Global for SystemContrast {}

pub fn init(cx: &mut App) {
    cx.set_global(FollowSystem);
    refresh(cx);
}

pub fn high(cx: &App) -> bool {
    cx.try_global::<SystemContrast>()
        .is_some_and(|contrast| contrast.0)
}

pub fn refresh(cx: &mut App) {
    if !cx.has_global::<FollowSystem>() {
        return;
    }
    #[cfg(target_os = "linux")]
    cx.spawn(async move |cx| {
        let high = cx
            .background_executor()
            .spawn(async { system_high_contrast() })
            .await;
        cx.update(|cx| apply(high, cx));
    })
    .detach();
    #[cfg(not(target_os = "linux"))]
    apply(system_high_contrast(), cx);
}

pub fn apply(high: bool, cx: &mut App) {
    if cx.try_global::<SystemContrast>().copied() != Some(SystemContrast(high)) {
        cx.set_global(SystemContrast(high));
    }
}

#[cfg(target_os = "macos")]
fn system_high_contrast() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast()
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "SystemParametersInfoW writes the setting through a pointer"
)]
fn system_high_contrast() -> bool {
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW};
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: SPI_GETHIGHCONTRAST fills the HIGHCONTRASTW it is given, whose size is set, on the
    // stack for the call.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            (&raw mut contrast).cast(),
            0,
        )
    };
    read != 0 && contrast.dwFlags & HCF_HIGHCONTRASTON != 0
}

#[cfg(target_os = "linux")]
fn system_high_contrast() -> bool {
    crate::gsettings::get("org.gnome.desktop.a11y.interface", "high-contrast")
        .is_some_and(|printed| gnome_high(&printed))
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
fn system_high_contrast() -> bool {
    false
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn gnome_high(printed: &str) -> bool {
    printed.trim() == "true"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnome_high_contrast_on_is_read() {
        assert!(gnome_high("true\n"));
        assert!(!gnome_high("false\n"));
        assert!(!gnome_high("No such schema\n"));
    }

    #[gpui_kit::test]
    fn the_harness_keeps_its_own_theme(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            refresh(cx);
            assert!(!high(cx));
            apply(true, cx);
            assert!(high(cx));
        });
    }
}
