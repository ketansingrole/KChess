use super::*;

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn settings_sidebar() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("settings-sidebar");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        for height in [880., 560.] {
            let profile = tempfile::tempdir().expect("a temporary profile");
            let (mut cx, window) = start(profile.path(), 1320., height);
            cx.update(|cx| {
                crate::settings::change(cx, move |s| s.frontend.appearance = appearance)
            });
            cx.update_window(window, |_, window, cx| {
                crate::shell::open_settings(crate::pages::settings::Section::Sound, window, cx)
            })
            .expect("the window");
            settle(&mut cx, window);
            let shoot = |cx: &mut HeadlessAppContext, suffix: &str| {
                settle(cx, window);
                cx.capture_screenshot(window)
                    .expect("a screenshot")
                    .save(out.join(format!("{name}-{height}{suffix}.png")))
                    .expect("the screenshot saves");
            };
            shoot(&mut cx, "");
            cx.update_window(window, |_, window, cx| {
                crate::shell::open_settings(crate::pages::settings::Section::Updates, window, cx)
            })
            .expect("the window");
            shoot(&mut cx, "-updates");
            cx.update_window(window, |_, window, cx| window.click("sidebar-toggle", cx))
                .expect("the window");
            shoot(&mut cx, "-rail");
            let quit = cx.update(crate::quit::quit);
            cx.foreground_executor().block_test(quit);
            crate::profile::TEST_DATA_DIR.set(None);
        }
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn settings_reveal() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("settings-reveal");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1320., 880.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        cx.update_window(window, |_, window, cx| {
            let section = crate::pages::settings::Section::Appearance;
            crate::shell::open_settings_at(section, "Piece set", window, cx)
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("{name}.png")))
            .expect("the screenshot saves");
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn settings_undo() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("settings-undo");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        for width in [1320., 640.] {
            let profile = tempfile::tempdir().expect("a temporary profile");
            let (mut cx, window) = start(profile.path(), width, 880.);
            cx.update(|cx| {
                crate::settings::change(cx, move |s| s.frontend.appearance = appearance)
            });
            cx.update_window(window, |_, window, cx| {
                crate::shell::open_settings(crate::pages::settings::Section::Gameplay, window, cx)
            })
            .expect("the window");
            settle(&mut cx, window);
            cx.update_window(window, |_, window, cx| {
                crate::settings::change(cx, |s| s.frontend.premove = false);
                let edit = cx
                    .global::<crate::settings::SettingsHandle>()
                    .0
                    .read(cx)
                    .last_edit()
                    .cloned()
                    .expect("the change");
                crate::setting_notice::edited(&edit, window, cx);
            })
            .expect("the window");
            settle(&mut cx, window);
            cx.capture_screenshot(window)
                .expect("a screenshot")
                .save(out.join(format!("{name}-{width}.png")))
                .expect("the screenshot saves");
            let quit = cx.update(crate::quit::quit);
            cx.foreground_executor().block_test(quit);
            crate::profile::TEST_DATA_DIR.set(None);
        }
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn settings_sections() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("settings");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for width in [1320., 900.] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), width, 880.);
        cx.update(|cx| crate::settings::change(cx, |s| s.frontend.appearance = Appearance::Dark));
        for (section, label) in crate::pages::settings::Section::ALL
            .iter()
            .map(|&s| (s, s.label()))
        {
            cx.update_window(window, |_, window, cx| {
                crate::shell::open_settings(section, window, cx)
            })
            .expect("the window");
            settle(&mut cx, window);
            cx.capture_screenshot(window)
                .expect("a screenshot")
                .save(out.join(format!("{width}-{}.png", label.to_lowercase())))
                .expect("the screenshot saves");
        }
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}
