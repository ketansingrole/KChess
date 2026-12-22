use super::*;

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn crazyhouse() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("crazyhouse");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1320., 880.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        cx.update_window(window, |_, window, cx| {
            crate::shell::open(Page::Local, window, cx);
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            let local = crate::shell::view::<crate::pages::local::LocalPage>(cx).expect("the page");
            local.update(cx, |local, cx| {
                let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
                let setup = kchess_domain::variant::Setup {
                    variant: kchess_domain::variant::Variant::Crazyhouse,
                    fen: fen.into(),
                };
                local.replace_game(setup, None, window, cx);
                for uci in [
                    "e2e4", "d7d5", "e4d5", "d8d5", "b1c3", "d5a5", "f1b5", "c7c6", "b5c6",
                ] {
                    local.play(uci, cx);
                }
                local.play("b8c6", cx);
            });
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            window.click("pocket-White-Pawn", cx)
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
pub(super) fn figurines() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("figurines");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1320., 880.);
        cx.update(|cx| {
            crate::settings::change(cx, move |s| {
                s.frontend.appearance = appearance;
                s.frontend.figurine_notation = true;
            })
        });
        cx.update_window(window, |_, window, cx| {
            crate::shell::open(Page::Local, window, cx);
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, _, cx| {
            let local = crate::shell::view::<crate::pages::local::LocalPage>(cx).expect("the page");
            local.update(cx, |local, cx| {
                for uci in [
                    "e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6", "b5c6", "d7c6", "e1g1", "f7f6",
                    "d2d4", "c8g4", "d4e5", "d8d1", "f1d1",
                ] {
                    local.play(uci, cx);
                }
            });
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("{name}-board.png")))
            .expect("the screenshot saves");
        cx.update_window(window, |_, window, cx| {
            crate::shell::open(Page::Settings, window, cx);
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("{name}-settings.png")))
            .expect("the screenshot saves");
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn computer_variant() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("computer-variant");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (width, height) in [(1320., 880.), SIZES[0]] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), width, height);
        cx.update_window(window, |_, window, cx| {
            crate::shell::open(Page::Computer, window, cx);
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            let page =
                crate::shell::view::<crate::pages::computer::ComputerPage>(cx).expect("the page");
            page.update(cx, |page, cx| {
                let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
                let setup = kchess_domain::variant::Setup {
                    variant: kchess_domain::variant::Variant::Crazyhouse,
                    fen: fen.into(),
                };
                page.start_from(setup, shakmaty::Color::White, window, cx);
            });
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("{width}.png")))
            .expect("the screenshot saves");
        cx.update_window(window, |_, window, cx| {
            window.click(gpui_kit::ElementId::from("game-options"), cx);
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("options-{width}.png")))
            .expect("the screenshot saves");
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn low_clock() {
    use crate::pages::local::LocalPage;
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("low-clock");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1320., 880.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        cx.update_window(window, |_, window, cx| {
            crate::shell::open(Page::Local, window, cx)
        })
        .expect("the window");
        wait_until_the_saved_game_is_resumed(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            let local = crate::shell::view::<LocalPage>(cx).expect("the page");
            local.update(cx, |local, cx| {
                let setup = kchess_domain::variant::Setup::standard();
                let clock = Some(kchess_domain::games::local::LocalClock::even(
                    kchess_domain::games::Clock {
                        minutes: 0.15,
                        increment: 0.,
                    },
                ));
                local.replace_game(setup, clock, window, cx);
                local.play("e2e4", cx);
            });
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
pub(super) fn over_the_board() {
    use crate::pages::local::LocalPage;
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("over-the-board");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (width, height) in SIZES {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), width, height);
        cx.update(|cx| crate::settings::change(cx, |s| s.frontend.appearance = Appearance::Dark));
        cx.update_window(window, |_, window, cx| {
            crate::shell::open(Page::Local, window, cx);
            let local = crate::shell::view::<LocalPage>(cx).expect("the page");
            local.update(cx, |local, cx| {
                let setup = kchess_domain::variant::Setup::standard();
                let clock = Some(kchess_domain::games::local::LocalClock::even(
                    kchess_domain::games::Clock {
                        minutes: 5.,
                        increment: 3.,
                    },
                ));
                local.replace_game(setup, clock, window, cx);
            });
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update(|cx| {
            let local = crate::shell::view::<LocalPage>(cx).expect("the page");
            local.update(cx, |local, cx| {
                local.play("e2e4", cx);
                local.play("e7e5", cx);
            });
        });
        for (index, mode) in ["board", "clock"].into_iter().enumerate() {
            cx.update_window(window, |_, window, cx| {
                window.click(("local-mode", index), cx);
            })
            .expect("the window");
            settle(&mut cx, window);
            cx.capture_screenshot(window)
                .expect("a screenshot")
                .save(out.join(format!("{width}-{mode}.png")))
                .expect("the screenshot saves");
        }
        if width >= 1024. {
            cx.update_window(window, |_, window, cx| {
                window.click(("local-mode", 0usize), cx);
            })
            .expect("the window");
            settle(&mut cx, window);
            cx.update_window(window, |_, window, cx| window.click("chevron-left", cx))
                .expect("the window");
            settle(&mut cx, window);
            cx.capture_screenshot(window)
                .expect("a screenshot")
                .save(out.join(format!("{width}-review.png")))
                .expect("the screenshot saves");
        }
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}
