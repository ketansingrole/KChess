use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AnyWindowHandle, HeadlessAppContext, Role};
use kchess_contracts::types::Appearance;

use super::SIZES;
use crate::pages::Page;
use crate::pages::PageExt as _;
use crate::pages::settings::SectionExt as _;

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn every_page_at_every_size() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let mut differ = Vec::new();
    for (width, height) in SIZES {
        capture(
            &Path::new(&out).join(format!("{width}x{height}")),
            width,
            height,
            &mut differ,
        );
    }
    assert!(
        differ.is_empty(),
        "drawn from their cached frames, these pages look different (see their -reused.png):\n  {}",
        differ.join("\n  ")
    );
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn every_tab_in_every_appearance() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    for (folder, appearance, theme) in [
        ("tabs-light", Appearance::Light, None),
        ("tabs-dark", Appearance::Dark, None),
        (
            "tabs-contrast",
            Appearance::Light,
            Some(kchess_ui::contrast::HIGH_CONTRAST_THEME),
        ),
    ] {
        tabs(&Path::new(&out).join(folder), appearance, theme);
    }
}

#[test]
#[ignore = "needs a GPU, KCHESS_SCREENSHOTS and KCHESS_E2E_LICHESS"]
fn every_screen_with_content() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    for (folder, appearance) in [
        ("content-light", Appearance::Light),
        ("content-dark", Appearance::Dark),
    ] {
        content(&Path::new(&out).join(folder), appearance);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn the_timeline() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("timeline");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        for (width, height) in [(1320., 1500.), (760., 1500.)] {
            let profile = tempfile::tempdir().expect("a temporary profile");
            let (mut cx, window) = start(profile.path(), width, height);
            cx.update(|cx| {
                crate::settings::change(cx, move |s| s.frontend.appearance = appearance)
            });
            let players = kchess_contracts::check::FriendList::new([
                "thibault",
                "EricRosen",
                "DrNykterstein",
                "penguingim1",
            ])
            .expect("Lichess usernames");
            let added = cx.update(|cx| {
                cx.global::<crate::core::AppCore>()
                    .request(kchess_contracts::calls::AddFriends { usernames: players })
            });
            cx.foreground_executor()
                .block_test(added)
                .expect("the players are added");
            let synced = cx.update(|cx| {
                cx.global::<crate::core::AppCore>()
                    .request(kchess_contracts::calls::SyncGames { username: None })
            });
            cx.foreground_executor()
                .block_test(synced)
                .expect("the players are synced");
            let lichess = cx.update(|cx| super::stand_in_of(cx));
            lichess.play("EricRosen", 300);
            lichess.play("penguingim1", 300);
            cx.update_window(window, |_, window, cx| {
                crate::shell::open(Page::Friends, window, cx)
            })
            .expect("the window");
            for _ in 0..10 {
                settle(&mut cx, window);
            }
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
fn settings_sidebar() {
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
fn settings_reveal() {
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
fn settings_undo() {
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
fn settings_sections() {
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

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn crazyhouse() {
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
fn figurines() {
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
fn computer_variant() {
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
fn home() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("home");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    let only = kchess_host::env::var("KCHESS_HOME_STATES").unwrap_or_default();
    let rail = kchess_host::env::var_os("KCHESS_HOME_RAIL").is_some();
    let turn = kchess_host::env::var_os("KCHESS_HOME_TURN").is_some();
    for state in ["new", "finished", "played", "practice", "lichess"] {
        if !only.is_empty() && !only.split(',').any(|wanted| wanted == state) {
            continue;
        }
        for (appearance, name) in [(Appearance::Dark, "dark"), (Appearance::Light, "light")] {
            for (width, height) in home_sizes() {
                let profile = tempfile::tempdir().expect("a temporary profile");
                let (mut cx, window) = start(profile.path(), width, height);
                cx.update(|cx| {
                    crate::settings::change(cx, move |s| s.frontend.appearance = appearance)
                });
                if state != "new" {
                    seed_played(&mut cx, state != "finished");
                }
                if state == "practice" {
                    seed_due(&mut cx);
                }
                if state == "lichess" {
                    connect_showcase(&mut cx, window, profile.path(), "Rattiestword5");
                }
                cx.update_window(window, |_, window, cx| {
                    crate::shell::open(Page::Dashboard, window, cx);
                    if turn {
                        crate::online::handle(cx).update(cx, |online, cx| {
                            online.ongoing = vec![
                                serde_json::from_value(serde_json::json!({
                                    "gameId": "corr1",
                                    "account": "",
                                    "opponent": { "name": "" },
                                    "color": "white",
                                    "fen": "",
                                    "variant": "standard",
                                    "speed": "correspondence",
                                    "rated": false,
                                    "isMyTurn": true,
                                }))
                                .expect("a game in progress"),
                            ];
                            cx.notify();
                        });
                    }
                    if rail {
                        crate::shell::toggle_sidebar(window, cx);
                    }
                })
                .expect("the window");
                for _ in 0..6 {
                    settle(&mut cx, window);
                }
                let suffix = if rail { "-rail" } else { "" };
                cx.capture_screenshot(window)
                    .expect("a screenshot")
                    .save(out.join(format!("{state}-{name}-{width}{suffix}.png")))
                    .expect("the screenshot saves");
                let quit = cx.update(crate::quit::quit);
                cx.foreground_executor().block_test(quit);
                crate::profile::TEST_DATA_DIR.set(None);
            }
        }
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn players_search() {
    use gpui_kit::test::TestWindowExt as _;
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("players-search");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for state in ["first", "recent", "typing", "invalid", "player"] {
        for (appearance, name) in [(Appearance::Dark, "dark"), (Appearance::Light, "light")] {
            for (width, height) in [(1320., 900.), (760., 900.)] {
                let profile = tempfile::tempdir().expect("a temporary profile");
                let (mut cx, window) = start(profile.path(), width, height);
                cx.update(|cx| {
                    crate::settings::change(cx, move |s| s.frontend.appearance = appearance);
                    if state != "first" {
                        let recent = ["teknaS", "anicrus", "Anixris007", "bobadya", "Kunjshah45"];
                        crate::prefs::set(
                            cx,
                            crate::prefs::ViewPreference::PlayersRecent(Some(
                                recent.map(String::from).to_vec(),
                            )),
                        );
                    }
                });
                cx.update_window(window, |_, window, cx| {
                    crate::shell::open(Page::Players, window, cx)
                })
                .expect("the window");
                settle(&mut cx, window);
                let typed = match state {
                    "typing" => Some("mag"),
                    "invalid" => Some("no one"),
                    _ => None,
                };
                if let Some(typed) = typed {
                    cx.update_window(window, |_, window, cx| {
                        use gpui_kit::{
                            InputEvent as _, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent,
                        };
                        let field = window
                            .try_find_by_label("Lichess username")
                            .expect("the search field");
                        let position = field.bounds().center();
                        for event in [
                            MouseDownEvent {
                                button: MouseButton::Left,
                                position,
                                modifiers: Modifiers::default(),
                                click_count: 1,
                                first_mouse: false,
                            }
                            .to_platform_input(),
                            MouseUpEvent {
                                button: MouseButton::Left,
                                position,
                                modifiers: Modifiers::default(),
                                click_count: 1,
                            }
                            .to_platform_input(),
                        ] {
                            window.dispatch_event(event, cx);
                            super::draw(window, cx);
                        }
                        window.input(typed, cx);
                        if state == "invalid" {
                            window.press("enter", cx);
                        }
                    })
                    .expect("the window");
                }
                if state == "player" {
                    connect_showcase(&mut cx, window, profile.path(), "Rattiestword5");
                    cx.update_window(window, |_, window, cx| {
                        crate::pages::players::open_player("Rattiestword5", window, cx)
                    })
                    .expect("the window");
                }
                for _ in 0..8 {
                    std::thread::sleep(Duration::from_millis(60));
                    settle(&mut cx, window);
                }
                cx.capture_screenshot(window)
                    .expect("a screenshot")
                    .save(out.join(format!("{state}-{name}-{width}.png")))
                    .expect("the screenshot saves");
                let quit = cx.update(crate::quit::quit);
                cx.foreground_executor().block_test(quit);
                crate::profile::TEST_DATA_DIR.set(None);
            }
        }
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn lichess_history_search() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("lichess-history");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (state, search) in [("all", ""), ("searched", "najdorf"), ("none", "nobody")] {
        for (appearance, name) in [(Appearance::Dark, "dark"), (Appearance::Light, "light")] {
            for (width, height) in [(1320., 900.), (760., 900.)] {
                let profile = tempfile::tempdir().expect("a temporary profile");
                let (mut cx, window) = start(profile.path(), width, height);
                cx.update(|cx| {
                    crate::settings::change(cx, move |s| s.frontend.appearance = appearance)
                });
                connect_showcase(&mut cx, window, profile.path(), "Rattiestword5");
                cx.update_window(window, |_, window, cx| {
                    crate::shell::open(Page::History, window, cx);
                    if let Some(page) = crate::shell::view::<crate::pages::history::HistoryPage>(cx)
                    {
                        page.update(cx, |page, cx| page.search_lichess(search, window, cx));
                    }
                })
                .expect("the window");
                for _ in 0..8 {
                    std::thread::sleep(Duration::from_millis(60));
                    settle(&mut cx, window);
                }
                cx.capture_screenshot(window)
                    .expect("a screenshot")
                    .save(out.join(format!("{state}-{name}-{width}.png")))
                    .expect("the screenshot saves");
                let quit = cx.update(crate::quit::quit);
                cx.foreground_executor().block_test(quit);
                crate::profile::TEST_DATA_DIR.set(None);
            }
        }
    }
}

fn home_sizes() -> Vec<(f32, f32)> {
    let sizes: Vec<(f32, f32)> = kchess_host::env::var("KCHESS_HOME_SIZES")
        .unwrap_or_default()
        .split(',')
        .filter_map(|size| {
            let (width, height) = size.split_once('x')?;
            Some((width.trim().parse().ok()?, height.trim().parse().ok()?))
        })
        .collect();
    if sizes.is_empty() {
        vec![(1320., 1100.), (760., 1400.)]
    } else {
        sizes
    }
}

fn seed_due(cx: &mut HeadlessAppContext) {
    use kchess_contracts::check::{RepertoireKey, RepertoireLine};
    let save = cx.update(|cx| {
        cx.global::<crate::studies::StudyHandle>()
            .0
            .read(cx)
            .command(kchess_contracts::types::StudyCommandFields::Save {
                name: "Open games".into(),
                pgn: "1. e4 e5 2. Nf3 Nc6 (2... d6) 3. Bb5 *".into(),
                id: None,
                chapter_id: None,
            })
    });
    let study = cx
        .foreground_executor()
        .block_test(save)
        .expect("the study is saved")
        .id
        .expect("its id");
    for line in ["e2e4 e7e5 g1f3 b8c6 f1b5", "e2e4 e7e5 g1f3 d7d6"] {
        let answered = cx.update(|cx| {
            cx.global::<crate::core::AppCore>()
                .request(kchess_contracts::calls::build(|| {
                    Ok(kchess_contracts::calls::ReviewRepertoireLine {
                        key: RepertoireKey::new(format!("{study}:white"))?,
                        line: RepertoireLine::new(line)?,
                        correct: false,
                    })
                }))
        });
        cx.foreground_executor()
            .block_test(answered)
            .expect("the line is answered");
    }
    for drill in ["kr-vs-k", "kp-opposition"] {
        let saved = cx.update(|cx| {
            cx.global::<crate::core::AppCore>()
                .request(kchess_contracts::calls::build(|| {
                    Ok(kchess_contracts::calls::SaveRun {
                        run: kchess_contracts::types::RunInput::new(
                            kchess_contracts::types::RunInputFields {
                                kind: kchess_contracts::types::RunKind::Endgame,
                                variant: drill.into(),
                                score: 0.,
                                detail: kchess_contracts::types::RunDetail::default(),
                                key: None,
                            },
                        )?,
                    })
                }))
        });
        cx.foreground_executor()
            .block_test(saved)
            .expect("the run is saved");
    }
}

fn seed_played(cx: &mut HeadlessAppContext, unfinished: bool) {
    use kchess_domain::games::Host;
    use kchess_domain::games::computer::ComputerGame;
    let host = Host {
        now: 0.,
        allowed: true,
        ready: false,
    };
    let saved = kchess_domain::games::computer::Saved {
        moves: Some(
            ["e2e4", "e7e5", "g1f3", "b8c6", "f1c4"]
                .map(str::to_string)
                .to_vec(),
        ),
        ..Default::default()
    };
    let session = kchess_contracts::types::SessionDocument::Computer(
        ComputerGame::resume(Some(saved), &host)
            .expect("the computer game")
            .session(host.now),
    );
    if unfinished {
        let saved = cx.update(|cx| {
            cx.global::<crate::core::AppCore>()
                .request(kchess_contracts::calls::SaveSession {
                    kind: kchess_contracts::types::SessionKind::Computer,
                    session: session.clone(),
                    based_on: None,
                })
        });
        cx.foreground_executor()
            .block_test(saved)
            .expect("the computer game is saved");
    }
    let moves: Vec<String> = OPERA.split_whitespace().map(str::to_string).collect();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    let games = [
        ("You", "Stockfish · Club Player", "1-0", "computer"),
        ("Stockfish · Club Player", "You", "1/2-1/2", "computer"),
        ("You", "Stockfish · Intermediate", "0-1", "computer"),
        ("You", "Stockfish · Club Player", "1-0", "computer"),
        ("Stockfish · Club Player", "You", "0-1", "computer"),
    ];
    cx.update(|cx| {
        let played = cx.global::<crate::played::PlayedHandle>().0.clone();
        played.update(cx, |played, cx| {
            for (index, (white, black, result, source)) in games.iter().enumerate() {
                let length = moves.len() - index * 2;
                let at = now - (index as u64 + 1) * 20 * 3_600_000;
                played.save(
                    serde_json::from_value(serde_json::json!({
                        "id": format!("home-{index}"),
                        "source": source,
                        "setup": { "variant": "standard", "fen": crate::game::STANDARD_FEN },
                        "moves": moves[..length],
                        "white": white,
                        "black": black,
                        "result": result,
                        "reason": "checkmate",
                        "finished": true,
                        "timeControl": "300+3",
                        "startedAt": at,
                        "updatedAt": at,
                    }))
                    .expect("a played game"),
                    cx,
                );
            }
        });
    });
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn account_menu() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("account-menu");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        for accounts in [1, 2] {
            let profile = tempfile::tempdir().expect("a temporary profile");
            let (mut cx, window) = start(profile.path(), 1320., 880.);
            cx.update(|cx| {
                crate::settings::change(cx, move |s| s.frontend.appearance = appearance)
            });
            if accounts == 2 {
                connect_showcase(&mut cx, window, profile.path(), "Knightowl");
            }
            connect_showcase(&mut cx, window, profile.path(), "Rattiestword5");
            let shoot = |cx: &mut HeadlessAppContext, suffix: &str| {
                cx.update_window(window, |_, window, cx| window.click("account-menu", cx))
                    .expect("the window");
                settle(cx, window);
                cx.capture_screenshot(window)
                    .expect("a screenshot")
                    .save(out.join(format!("{name}-{accounts}{suffix}.png")))
                    .expect("the screenshot saves");
                cx.update_window(window, |_, window, cx| window.click("account-menu", cx))
                    .expect("the window");
                settle(cx, window);
            };
            shoot(&mut cx, "");
            cx.update_window(window, |_, window, cx| window.click("sidebar-toggle", cx))
                .expect("the window");
            settle(&mut cx, window);
            shoot(&mut cx, "-rail");
            let quit = cx.update(crate::quit::quit);
            cx.foreground_executor().block_test(quit);
            crate::profile::TEST_DATA_DIR.set(None);
        }
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn shortcuts() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("shortcuts");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        for (width, height) in [SIZES[2], SIZES[0]] {
            let profile = tempfile::tempdir().expect("a temporary profile");
            let (mut cx, window) = start(profile.path(), width, height);
            cx.update(|cx| {
                crate::settings::change(cx, move |s| s.frontend.appearance = appearance)
            });
            cx.update_window(window, |_, window, cx| crate::shortcuts::open(window, cx))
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
fn low_clock() {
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

fn wait_until_the_saved_game_is_resumed(cx: &mut HeadlessAppContext, window: AnyWindowHandle) {
    use crate::pages::local::LocalPage;
    for _ in 0..100 {
        if cx.update(|cx| {
            crate::shell::view::<LocalPage>(cx).is_some_and(|local| local.read(cx).resumed())
        }) {
            break;
        }
        settle(cx, window);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn over_the_board() {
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

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn import_dialog() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("import");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (width, height) in [SIZES[2], SIZES[0]] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), width, height);
        cx.update_window(window, |_, window, cx| {
            crate::shell::open(Page::Analysis, window, cx);
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            let board =
                kchess_ui_nav::shell::made::<crate::pages::analysis::AnalysisPage>(window, cx)
                    .expect("the analysis board");
            board.update(cx, |board, cx| board.open_import(window, cx));
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("{width}.png")))
            .expect("the screenshot saves");
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn drop_zone() {
    use gpui_kit::InputEvent as _;
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("drop");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (appearance, name) in [(Appearance::Dark, "dark"), (Appearance::Light, "light")] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (width, height) = SIZES[0];
        let (mut cx, window) = start(profile.path(), width, height);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        cx.update_window(window, |_, window, cx| {
            crate::shell::open(Page::Puzzles, window, cx)
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            let position = gpui_kit::point(gpui_kit::px(width * 0.6), gpui_kit::px(height * 0.5));
            let paths = gpui_kit::ExternalPaths(std::iter::once("game.pgn".into()).collect());
            window.dispatch_event(
                gpui_kit::FileDropEvent::Entered { position, paths }.to_platform_input(),
                cx,
            );
            window.dispatch_event(
                gpui_kit::FileDropEvent::Pending { position }.to_platform_input(),
                cx,
            );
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

fn connect_showcase(
    cx: &mut HeadlessAppContext,
    window: AnyWindowHandle,
    profile: &Path,
    username: &str,
) {
    connect_showcase_with(cx, window, profile, username, Vec::new());
}

fn connect_showcase_with(
    cx: &mut HeadlessAppContext,
    window: AnyWindowHandle,
    profile: &Path,
    username: &str,
    synced: Vec<serde_json::Value>,
) {
    let (code, session) = cx
        .update(|cx| super::stand_in_of(cx))
        .session(username, false);
    session.lock().showcase = true;
    session.lock().synced = synced;
    let opened = profile.join("opened-urls.txt");
    let logins = || -> Vec<String> {
        std::fs::read_to_string(&opened)
            .unwrap_or_default()
            .lines()
            .filter(|line| line.contains("/oauth"))
            .map(str::to_string)
            .collect()
    };
    let logins_before = logins().len();
    cx.update_window(window, |_, window, cx| {
        crate::accounts::handle(cx).update(cx, |accounts, cx| accounts.connect(window, cx))
    })
    .expect("the window");
    let login = (0..400)
        .find_map(|_| {
            settle(cx, window);
            logins().into_iter().nth(logins_before)
        })
        .expect("the login page opens");
    super::fake_lichess::return_from_login(&login, &code);
    let connected = (0..400).any(|_| {
        settle(cx, window);
        cx.update(|cx| {
            let accounts = crate::accounts::handle(cx);
            let accounts = accounts.read(cx);
            accounts.active(cx).as_deref() == Some(username) && !accounts.working()
        })
    });
    assert!(connected, "{username} connects and syncs");
}

const OPERA: &str = "e2e4 e7e5 g1f3 d7d6 d2d4 c8g4 d4e5 g4f3 d1f3 d6e5 f1c4 g8f6 f3b3 d8e7 b1c3 c7c6 \
                     c1g5 b7b5 c3b5 c6b5 c4b5 b8d7 e1c1 a8d8 d1d7 d8d7 h1d1 e7e6 b5d7 f6d7 b3b8 \
                     d7b8 d1d8";

fn content(out: &Path, appearance: Appearance) {
    std::fs::create_dir_all(out).expect("the screenshot folder");
    let profile = tempfile::tempdir().expect("a temporary profile");
    let (mut cx, window) = start(profile.path(), 1320., 1500.);
    cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
    let moves: Vec<String> = OPERA.split_whitespace().map(str::to_string).collect();
    let results = ["1-0", "0-1", "1/2-1/2", "1-0", "0-1", "1-0"];
    cx.update(|cx| {
        let played = cx.global::<crate::played::PlayedHandle>().0.clone();
        played.update(cx, |played, cx| {
            for (index, result) in results.iter().enumerate() {
                let length = moves.len() - index * 2;
                played.save(
                    serde_json::from_value(serde_json::json!({
                        "id": format!("seed-{index}"),
                        "source": "computer",
                        "setup": { "variant": "standard", "fen": crate::game::STANDARD_FEN },
                        "moves": moves[..length],
                        "white": "You",
                        "black": "Stockfish · Club Player",
                        "result": result,
                        "reason": "checkmate",
                        "finished": true,
                        "timeControl": "300+3",
                        "startedAt": 1_790_000_000_000u64 + index as u64 * 90_000_000,
                        "updatedAt": 1_790_000_000_000u64 + index as u64 * 90_000_000,
                    }))
                    .expect("a played game"),
                    cx,
                );
            }
        });
    });
    let shoot = |cx: &mut HeadlessAppContext, name: &str, wait: u64| {
        std::thread::sleep(Duration::from_secs(wait));
        settle(cx, window);
        let image = cx.capture_screenshot(window).expect("a screenshot");
        image
            .save(out.join(format!("{name}.png")))
            .expect("the screenshot saves");
    };
    let open = |cx: &mut HeadlessAppContext, page: Page| {
        cx.update_window(window, |_, window, cx| crate::shell::open(page, window, cx))
            .expect("the window");
    };
    let click = |cx: &mut HeadlessAppContext, id: gpui_kit::ElementId| {
        cx.update_window(window, |_, window, cx| {
            if window.try_find(id.clone()).is_some() {
                window.click(id.clone(), cx);
            }
        })
        .expect("the window");
    };
    shoot(&mut cx, "home-loading", 1);
    open(&mut cx, Page::Dashboard);
    shoot(&mut cx, "home", 1);
    open(&mut cx, Page::History);
    shoot(&mut cx, "history", 1);
    let line = moves.clone();
    cx.update_window(window, move |_, window, cx| {
        kchess_ui_board::analysis::open(kchess_ui_board::analysis::Open::Line(line), window, cx)
    })
    .expect("the window");
    shoot(&mut cx, "analysis-moves", 1);
    click(&mut cx, ("analysis-tools", 1usize).into());
    shoot(&mut cx, "analysis-review-start", 1);
    click(&mut cx, "review-start".into());
    shoot(&mut cx, "analysis-reviewed", 20);
    click(&mut cx, ("analysis-tools", 2usize).into());
    shoot(&mut cx, "analysis-explorer", 4);
    for (page, name) in [
        (Page::Puzzles, "puzzles"),
        (Page::Tournaments, "tournaments"),
        (Page::Watch, "watch-tv"),
    ] {
        open(&mut cx, page);
        shoot(&mut cx, name, 5);
    }
    click(
        &mut cx,
        super::tab("watch-tabs", crate::pages::watch::Tab::Broadcasts).into(),
    );
    shoot(&mut cx, "watch-broadcasts", 5);
    open(&mut cx, Page::Players);
    shoot(&mut cx, "players-leaderboard", 4);
    cx.update_window(window, |_, window, cx| {
        crate::pages::players::open_player("thibault", window, cx)
    })
    .expect("the window");
    shoot(&mut cx, "player", 6);
    let quit = cx.update(crate::quit::quit);
    cx.foreground_executor().block_test(quit);
    crate::profile::TEST_DATA_DIR.set(None);
}

#[cfg(target_os = "macos")]
fn text_system() -> Arc<dyn gpui_kit::PlatformTextSystem> {
    Arc::new(gpui_platform_apple::AppleTextSystem::new())
}

#[cfg(target_os = "linux")]
fn text_system() -> Arc<dyn gpui_kit::PlatformTextSystem> {
    Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("IBM Plex Sans"))
}

#[cfg(windows)]
fn text_system() -> Arc<dyn gpui_kit::PlatformTextSystem> {
    gpui_platform_windows::direct_write_text_system().expect("DirectWrite")
}

#[cfg(target_os = "macos")]
fn renderer() -> gpui_kit::Result<Option<Box<dyn gpui_kit::PlatformHeadlessRenderer>>> {
    gpui_kit::platform::current_headless_renderer()
}

#[cfg(target_os = "linux")]
fn renderer() -> gpui_kit::Result<Option<Box<dyn gpui_kit::PlatformHeadlessRenderer>>> {
    Ok(Some(Box::new(
        gpui_renderer_wgpu::WgpuHeadlessRenderer::new()?,
    )))
}

#[cfg(windows)]
fn renderer() -> gpui_kit::Result<Option<Box<dyn gpui_kit::PlatformHeadlessRenderer>>> {
    Ok(Some(gpui_platform_windows::headless_renderer()?))
}

fn start(profile: &Path, width: f32, height: f32) -> (HeadlessAppContext, AnyWindowHandle) {
    let state = serde_json::json!({ "x": 0, "y": 0, "width": width, "height": height });
    std::fs::write(profile.join("window-state.json"), state.to_string()).expect("the window state");
    crate::profile::TEST_DATA_DIR.set(Some(profile.to_path_buf()));
    let mut cx =
        HeadlessAppContext::with_platform(text_system(), Arc::new(crate::assets::Assets), renderer);
    cx.allow_parking();
    cx.update(|cx| super::use_layout(cx, super::stand_in()));
    cx.update(crate::startup::init);
    cx.update(|cx| crate::core::start(profile.to_path_buf(), cx))
        .expect("the core opens the profile");
    cx.update(crate::startup::start);
    let waited = std::time::Instant::now();
    while !cx.update(|cx| cx.has_global::<crate::startup::Started>() && !cx.windows().is_empty()) {
        assert!(
            waited.elapsed() < std::time::Duration::from_secs(30),
            "the app started"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
        cx.run_until_parked();
    }
    let window = cx
        .update(|cx| cx.windows().first().copied())
        .expect("the main window opened");
    (cx, window)
}

fn tabs(out: &Path, appearance: Appearance, theme: Option<&'static str>) {
    std::fs::create_dir_all(out).expect("the screenshot folder");
    let profile = tempfile::tempdir().expect("a temporary profile");
    let (mut cx, window) = start(profile.path(), 1320., 1500.);
    cx.update(|cx| {
        crate::settings::change(cx, move |s| {
            s.frontend.appearance = appearance;
            if let Some(theme) = theme {
                s.frontend.light_theme = theme.into();
            }
        })
    });
    settle(&mut cx, window);
    let shoot = |cx: &mut HeadlessAppContext, name: String| {
        settle(cx, window);
        let image = cx.capture_screenshot(window).expect("a screenshot");
        image
            .save(out.join(format!("{name}.png")))
            .expect("the screenshot saves");
    };
    for page in Page::in_sidebar() {
        let label = page.info().label.text();
        cx.update_window(window, |_, window, cx| crate::shell::open(page, window, cx))
            .expect("the window");
        let name = slug(&label);
        shoot(&mut cx, name.clone());
        let tabs = cx
            .update_window(window, |_, window, _| {
                window
                    .elements()
                    .into_iter()
                    .filter(|e| e.visible() && e.role() == Some(Role::Tab))
                    .filter_map(|e| Some((e.path().last()?.clone(), e.label()?.to_string())))
                    .collect::<Vec<_>>()
            })
            .expect("the window");
        for (id, tab) in tabs {
            cx.update_window(window, |_, window, cx| {
                if window.try_find(id.clone()).is_some() {
                    window.click(id.clone(), cx);
                }
            })
            .expect("the window");
            shoot(&mut cx, format!("{name}--{}", slug(&tab)));
        }
    }
    for (section, label) in crate::pages::settings::Section::ALL
        .iter()
        .map(|&s| (s, s.label()))
    {
        cx.update_window(window, |_, window, cx| {
            crate::shell::open_settings(section, window, cx)
        })
        .expect("the window");
        shoot(&mut cx, format!("settings--{}", slug(label)));
    }
    let quit = cx.update(crate::quit::quit);
    cx.foreground_executor().block_test(quit);
    crate::profile::TEST_DATA_DIR.set(None);
}

fn slug(label: &str) -> String {
    label
        .to_lowercase()
        .replace(|c: char| !c.is_alphanumeric(), "-")
}

fn capture(out: &Path, width: f32, height: f32, differ: &mut Vec<String>) {
    std::fs::create_dir_all(out).expect("the screenshot folder");
    let profile = tempfile::tempdir().expect("a temporary profile");
    let (mut cx, window) = start(profile.path(), width, height);
    let pages: Vec<(Page, gpui_kit::SharedString)> = Page::all()
        .map(|page| (page, page.info().label.text()))
        .collect();
    for (page, label) in pages {
        cx.update_window(window, |_, window, cx| crate::shell::open(page, window, cx))
            .expect("the window");
        settle(&mut cx, window);
        let image = cx.capture_screenshot(window).expect("a screenshot");
        let name = slug(&label);
        image
            .save(out.join(format!("{name}.png")))
            .expect("the screenshot saves");
        redraw_only_the_shell(&mut cx, window);
        let reused = cx.capture_screenshot(window).expect("a screenshot");
        if reused.as_raw() != image.as_raw() {
            reused
                .save(out.join(format!("{name}-reused.png")))
                .expect("the screenshot saves");
            differ.push(format!("{label} at {width}×{height}"));
        }
    }
    let quit = cx.update(crate::quit::quit);
    cx.foreground_executor().block_test(quit);
    crate::profile::TEST_DATA_DIR.set(None);
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn board_coordinates() {
    use kchess_contracts::types::CoordinateMode;
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("coordinates");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (width, height) in [SIZES[0], SIZES[2]] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), width, height);
        for (page, name) in [(Page::Analysis, "analysis"), (Page::Local, "local")] {
            cx.update_window(window, |_, window, cx| crate::shell::open(page, window, cx))
                .expect("the window");
            for (mode, label) in [
                (CoordinateMode::Inside, "inside"),
                (CoordinateMode::Outside, "outside"),
            ] {
                cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.coordinates = mode));
                settle(&mut cx, window);
                cx.capture_screenshot(window)
                    .expect("a screenshot")
                    .save(out.join(format!("{name}-{label}-{width}.png")))
                    .expect("the screenshot saves");
            }
        }
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}

fn redraw_only_the_shell(cx: &mut HeadlessAppContext, window: AnyWindowHandle) {
    cx.update(crate::shell::notify_shell);
    cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
        .expect("the window");
}

fn settle(cx: &mut HeadlessAppContext, window: AnyWindowHandle) {
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(5));
        cx.advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
    }
    cx.update_window(window, |_, window, cx| window.render_frame(cx))
        .expect("the window");
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn move_box() {
    use gpui_kit::test::TestWindowExt as _;
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("move-box");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (width, height) in [(1320., 880.), SIZES[0]] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), width, height);
        cx.update_window(window, |_, window, cx| {
            crate::shell::open(Page::Openings, window, cx);
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            let page =
                crate::shell::view::<crate::pages::openings::OpeningsPage>(cx).expect("the page");
            page.update(cx, |page, cx| {
                page.show_line(Some(vec!["e2e4".into(), "e7e5".into()]), window, cx);
            });
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            let field = window
                .try_find_by_label("Enter a chess move in SAN or UCI")
                .expect("the move box");
            use gpui_kit::{InputEvent as _, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent};
            let position = field.bounds().center();
            for event in [
                MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }
                .to_platform_input(),
                MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .to_platform_input(),
            ] {
                window.dispatch_event(event, cx);
                super::draw(window, cx);
            }
            window.input("Ka8", cx);
            window.press("enter", cx);
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("{width}.png")))
            .expect("the screenshot saves");
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn voice_on() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("voice");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    for (width, height) in &SIZES[1..] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), *width, *height);
        cx.update(|cx| crate::settings::change(cx, |s| s.frontend.appearance = Appearance::Dark));
        cx.update_window(window, |_, window, cx| {
            crate::shell::open(Page::Computer, window, cx)
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            window.click(("computer-voice", 0usize), cx)
        })
        .expect("the window");
        for _ in 0..5 {
            settle(&mut cx, window);
        }
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("{width}.png")))
            .expect("the screenshot saves");
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn whats_new() {
    use gpui_kit::component::WindowExt as _;
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).join("whats-new");
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    type Open = fn(&mut gpui_kit::Window, &mut gpui_kit::App);
    let states: [(&str, Open); 6] = [
        ("after-update", |window, cx| {
            let releases = crate::whats_new::releases().into_iter().take(2).collect();
            crate::whats_new::open_after_update(releases, window, cx)
        }),
        ("before-install", |window, cx| {
            let releases = crate::whats_new::releases().into_iter().take(2).collect();
            crate::whats_new::open_before_update(
                "2026.11.10".into(),
                releases,
                None,
                |_| {},
                window,
                cx,
            )
        }),
        ("before-install-live-game", |window, cx| {
            let releases = crate::whats_new::releases().into_iter().take(1).collect();
            let cost =
                "Your Lichess game is still on, and its clock keeps running while KChess restarts";
            crate::whats_new::open_before_update(
                "2026.11.10".into(),
                releases,
                Some(cost),
                |_| {},
                window,
                cx,
            )
        }),
        ("before-install-puzzle-run", |window, cx| {
            let releases = crate::whats_new::releases().into_iter().take(1).collect();
            crate::whats_new::open_before_update(
                "2026.11.10".into(),
                releases,
                Some("Your puzzle run ends"),
                |_| {},
                window,
                cx,
            )
        }),
        ("notes-off", |window, cx| {
            crate::settings::change(cx, |s| s.frontend.update_show_notes = false);
            let updates = cx.global::<crate::updates::UpdatesHandle>().0.clone();
            updates.update(cx, |updates, _| updates.version = Some("2026.11.10".into()));
            crate::updates::view::ask_restart(window, cx)
        }),
        ("settings", |window, cx| {
            crate::settings::change(cx, |s| s.frontend.update_show_notes = true);
            crate::shell::open_settings(crate::pages::settings::Section::Updates, window, cx)
        }),
    ];
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1100., 760.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        for (state, open) in states {
            cx.update_window(window, |_, window, cx| {
                window.close_dialog(cx);
                open(window, cx)
            })
            .expect("the window");
            settle(&mut cx, window);
            cx.capture_screenshot(window)
                .expect("a screenshot")
                .save(out.join(format!("{state}-{name}.png")))
                .expect("the screenshot saves");
        }
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn repertoire_check() {
    use kchess_contracts::calls;
    use kchess_contracts::check::{DatabaseName, PgnFilePath};
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).to_path_buf();
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    let lines: [(&str, [usize; 3]); 8] = [
        (
            "1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6",
            [11, 10, 9],
        ),
        (
            "1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 g6",
            [4, 2, 2],
        ),
        ("1. e4 c5 2. Nf3 Nc6", [8, 7, 5]),
        ("1. e4 c5 2. Nc3 Nc6", [9, 9, 7]),
        ("1. e4 c5 2. Nc3 e6", [1, 0, 0]),
        ("1. e4 c5 2. c3 Nf6", [8, 2, 2]),
        ("1. e4 c5 2. c3 d5", [8, 9, 8]),
        ("1. e4 e5", [15, 15, 10]),
    ];
    let mut pgn = String::new();
    for (moves, results) in lines {
        for (result, count) in ["1-0", "1/2-1/2", "0-1"].into_iter().zip(results) {
            pgn += &format!(
                "[WhiteElo \"2400\"]\n[BlackElo \"2300\"]\n[Result \"{result}\"]\n\n{moves} {result}\n\n"
            )
            .repeat(count);
        }
    }
    let files = tempfile::tempdir().expect("a folder for the file");
    let path = files.path().join("club.pgn");
    std::fs::write(&path, pgn).expect("the file");
    let repertoire = "1. e4 c5 2. Nf3 (2. Nc3 e6) (2. c3 Nf6) (2. d4 cxd4) d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 (5. Bd3 Nc6) a6 *";
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1100., 820.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        let imported = cx.update(|cx| {
            cx.global::<crate::core::AppCore>()
                .request(calls::build(|| {
                    Ok(calls::GameDbImport {
                        path: PgnFilePath::new(path.to_string_lossy().into_owned())?,
                        into: None,
                        name: Some(DatabaseName::new("Club")?),
                    })
                }))
        });
        cx.foreground_executor()
            .block_test(imported)
            .expect("the games are imported");
        let saved = cx.update(|cx| {
            cx.global::<crate::studies::StudyHandle>()
                .0
                .read(cx)
                .command(kchess_contracts::types::StudyCommandFields::Save {
                    name: "Sicilian".into(),
                    pgn: repertoire.into(),
                    id: None,
                    chapter_id: None,
                })
        });
        let id = cx
            .foreground_executor()
            .block_test(saved)
            .expect("the study is saved")
            .id
            .expect("its id");
        cx.update_window(window, |_, window, cx| {
            crate::prefs::set(
                cx,
                crate::prefs::ViewPreference::RepertoireColor(Some(
                    kchess_contracts::types::ColorName::Black,
                )),
            );
            kchess_ui_nav::link::follow(kchess_ui_nav::link::Link::TrainStudy(id), window, cx)
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            let trainer = crate::shell::view::<crate::pages::practice::PracticePage>(cx)
                .and_then(|page| page.read(cx).repertoire())
                .expect("the repertoire trainer");
            trainer.update(cx, |trainer, cx| {
                trainer.check_against_databases(window, cx)
            })
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("repertoire-check-{name}.png")))
            .expect("the screenshot saves");
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn repertoire_your_games() {
    use kchess_contracts::calls;
    use kchess_contracts::check::ArchivedGame;
    use kchess_contracts::types::DatabaseSource;
    let out = kchess_host::env::var("KCHESS_SCREENSHOTS")
        .expect("KCHESS_SCREENSHOTS names the output folder");
    let out = Path::new(&out).to_path_buf();
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    let initial = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let lines: [(&[&str], &[&str]); 6] = [
        (
            &["e2e4", "e7e5", "g1f3", "b8c6", "f1c4"],
            &["1-0", "0-1", "1-0", "1/2-1/2"],
        ),
        (
            &["e2e4", "c7c6", "d2d4", "d7d5"],
            &["0-1", "0-1", "1/2-1/2"],
        ),
        (&["e2e4", "e7e5", "g1f3", "d7d6", "d2d4"], &["1-0", "1-0"]),
        (&["e2e4", "c7c5", "b1c3", "b8c6"], &["1/2-1/2", "0-1"]),
        (&["e2e4", "e7e6", "d2d4", "d7d5", "e4e5"], &["1-0"]),
        (
            &["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6"],
            &["1-0", "1-0", "0-1"],
        ),
    ];
    let repertoire =
        "1. e4 e5 (1... c5 2. Nf3 d6 3. d4) (1... e6 2. d4 d5 3. Nc3) 2. Nf3 Nc6 3. Bb5 *";
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1100., 820.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        let mut count = 0;
        for (moves, results) in lines {
            for result in results {
                count += 1;
                let game = serde_json::json!({
                    "id": format!("game-{count}"), "source": "computer",
                    "startedAt": 1_761_091_200_000_i64 + count * 86_400_000,
                    "updatedAt": 1_761_091_260_000_i64 + count * 86_400_000,
                    "white": "You", "black": "Stockfish", "result": result,
                    "reason": "Checkmate", "timeControl": "-", "finished": true,
                    "setup": { "variant": "standard", "fen": initial }, "moves": moves,
                });
                let saved = cx.update(|cx| {
                    cx.global::<crate::core::AppCore>()
                        .request(calls::build(|| {
                            Ok(calls::SaveArchivedGame {
                                game: ArchivedGame::new(game)?,
                            })
                        }))
                });
                cx.foreground_executor()
                    .block_test(saved)
                    .expect("the game is saved");
            }
        }
        let started = std::time::Instant::now();
        while !cx.update(|cx| {
            cx.global::<kchess_ui_data::game_db::GameDbHandle>()
                .0
                .read(cx)
                .databases(cx)
                .iter()
                .any(|database| database.source == DatabaseSource::Own)
        }) {
            assert!(started.elapsed() < Duration::from_secs(30), "Your games");
            settle(&mut cx, window);
        }
        let saved = cx.update(|cx| {
            cx.global::<crate::studies::StudyHandle>()
                .0
                .read(cx)
                .command(kchess_contracts::types::StudyCommandFields::Save {
                    name: "1. e4".into(),
                    pgn: repertoire.into(),
                    id: None,
                    chapter_id: None,
                })
        });
        let id = cx
            .foreground_executor()
            .block_test(saved)
            .expect("the study is saved")
            .id
            .expect("its id");
        cx.update_window(window, |_, window, cx| {
            crate::prefs::set(
                cx,
                crate::prefs::ViewPreference::RepertoireColor(Some(
                    kchess_contracts::types::ColorName::White,
                )),
            );
            kchess_ui_nav::link::follow(kchess_ui_nav::link::Link::TrainStudy(id), window, cx)
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            let trainer = crate::shell::view::<crate::pages::practice::PracticePage>(cx)
                .and_then(|page| page.read(cx).repertoire())
                .expect("the repertoire trainer");
            trainer.update(cx, |trainer, cx| {
                trainer.check_against_your_games(window, cx)
            })
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("repertoire-your-games-{name}.png")))
            .expect("the screenshot saves");
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn repertoire_from_games() {
    use kchess_contracts::calls;
    use kchess_contracts::check::ArchivedGame;
    use kchess_contracts::types::DatabaseSource;
    let out = kchess_host::env::var("KCHESS_SCREENSHOTS")
        .expect("KCHESS_SCREENSHOTS names the output folder");
    let out = Path::new(&out).to_path_buf();
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    let initial = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let lines: [(&[&str], usize); 7] = [
        (&["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6", "b5a4"], 4),
        (&["e2e4", "e7e5", "g1f3", "g8f6", "f3e5", "d7d6"], 2),
        (&["e2e4", "c7c5", "g1f3", "d7d6", "d2d4", "c5d4"], 3),
        (&["e2e4", "c7c5", "g1f3", "b8c6", "d2d4"], 2),
        (&["e2e4", "e7e6", "d2d4", "d7d5", "b1c3"], 2),
        (&["e2e4", "c7c6", "d2d4", "d7d5", "e4e5"], 2),
        (&["e2e4", "d7d5", "e4d5"], 1),
    ];
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1100., 820.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        let mut count = 0;
        for (moves, times) in lines {
            for _ in 0..times {
                count += 1;
                let game = serde_json::json!({
                    "id": format!("game-{count}"), "source": "computer",
                    "startedAt": 1_761_091_200_000_i64 + count * 86_400_000,
                    "updatedAt": 1_761_091_260_000_i64 + count * 86_400_000,
                    "white": "You", "black": "Stockfish", "result": "1-0",
                    "reason": "Checkmate", "timeControl": "-", "finished": true,
                    "setup": { "variant": "standard", "fen": initial }, "moves": moves,
                });
                let saved = cx.update(|cx| {
                    cx.global::<crate::core::AppCore>()
                        .request(calls::build(|| {
                            Ok(calls::SaveArchivedGame {
                                game: ArchivedGame::new(game)?,
                            })
                        }))
                });
                cx.foreground_executor()
                    .block_test(saved)
                    .expect("the game is saved");
            }
        }
        let started = std::time::Instant::now();
        while !cx.update(|cx| {
            cx.global::<kchess_ui_data::game_db::GameDbHandle>()
                .0
                .read(cx)
                .databases(cx)
                .iter()
                .any(|database| database.source == DatabaseSource::Own)
        }) {
            assert!(started.elapsed() < Duration::from_secs(30), "Your games");
            settle(&mut cx, window);
        }
        cx.update_window(window, |_, window, cx| {
            crate::prefs::set(
                cx,
                crate::prefs::ViewPreference::RepertoireColor(Some(
                    kchess_contracts::types::ColorName::White,
                )),
            );
            kchess_ui_nav::link::follow(
                kchess_ui_nav::link::Link::TrainStudy(String::new()),
                window,
                cx,
            )
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("repertoire-from-games-empty-{name}.png")))
            .expect("the screenshot saves");
        cx.update_window(window, |_, window, cx| {
            let trainer = crate::shell::view::<crate::pages::practice::PracticePage>(cx)
                .and_then(|page| page.read(cx).repertoire())
                .expect("the repertoire trainer");
            trainer.update(cx, |trainer, cx| {
                trainer.make_from_games("own".into(), None, shakmaty::Color::White, window, cx)
            })
        })
        .expect("the window");
        let started = std::time::Instant::now();
        while cx.update(|cx| {
            cx.global::<crate::studies::StudyHandle>()
                .0
                .read(cx)
                .items()
                .is_empty()
        }) {
            assert!(started.elapsed() < Duration::from_secs(30), "the study");
            settle(&mut cx, window);
        }
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("repertoire-from-games-{name}.png")))
            .expect("the screenshot saves");
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn repertoire_opponent() {
    use kchess_contracts::calls;
    use kchess_contracts::types::{GameSite, PlayerGames, PlayerGamesFields};
    let out = kchess_host::env::var("KCHESS_SCREENSHOTS")
        .expect("KCHESS_SCREENSHOTS names the output folder");
    let out = Path::new(&out).to_path_buf();
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    let repertoire = "1. e4 (1. d4 Nf6 2. c4 e6) c5 2. Nc3 (2. c3 Nf6) d6 *";
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1100., 820.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        let installed = cx.update(|cx| {
            cx.global::<crate::core::AppCore>()
                .request(calls::build(|| {
                    Ok(calls::GameDbPlayerInstall {
                        request: PlayerGames::new(PlayerGamesFields {
                            site: GameSite::Lichess,
                            username: super::fake_lichess::SCOUTED.into(),
                            months: None,
                            speeds: None,
                            rated: false,
                        })?,
                    })
                }))
        });
        let database = cx
            .foreground_executor()
            .block_test(installed)
            .expect("their games are downloaded")
            .database
            .id;
        let saved = cx.update(|cx| {
            cx.global::<crate::studies::StudyHandle>()
                .0
                .read(cx)
                .command(kchess_contracts::types::StudyCommandFields::Save {
                    name: "Sicilian".into(),
                    pgn: repertoire.into(),
                    id: None,
                    chapter_id: None,
                })
        });
        let id = cx
            .foreground_executor()
            .block_test(saved)
            .expect("the study is saved")
            .id
            .expect("its id");
        cx.update_window(window, |_, window, cx| {
            crate::prefs::set(
                cx,
                crate::prefs::ViewPreference::RepertoireColor(Some(
                    kchess_contracts::types::ColorName::Black,
                )),
            );
            kchess_ui_nav::link::follow(kchess_ui_nav::link::Link::TrainStudy(id), window, cx)
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            let trainer = crate::shell::view::<crate::pages::practice::PracticePage>(cx)
                .and_then(|page| page.read(cx).repertoire())
                .expect("the repertoire trainer");
            trainer.update(cx, |trainer, cx| {
                trainer.check_against_player(
                    database,
                    super::fake_lichess::SCOUTED.into(),
                    window,
                    cx,
                )
            })
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("repertoire-opponent-{name}.png")))
            .expect("the screenshot saves");
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn insights_endgames() {
    use super::fake_lichess::set_up;
    let out = kchess_host::env::var("KCHESS_SCREENSHOTS")
        .expect("KCHESS_SCREENSHOTS names the output folder");
    let out = Path::new(&out).to_path_buf();
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    const ROOK: &str = "8/8/8/8/8/8/1k6/R3K3 w - - 0 1";
    const QUEEN: &str = "8/8/8/8/8/2k5/8/1Q2K3 w - - 0 1";
    const HELD: &str = "8/8/8/8/8/8/kR6/4K3 b - - 0 1";
    const ISOLATED: &str = "r1bq1rk1/pp2bppp/2n1pn2/8/3P4/2NB1N2/PP3PPP/R1BQ1RK1 w - - 0 1";
    const CARLSBAD: &str = "r1bq1rk1/pp2bppp/2p2n2/3p4/3P4/2NBPN2/PP3PPP/R2Q1RK1 w - - 0 1";
    let me = "Rattiestword5";
    let synced = || {
        vec![
            set_up("Rook0001", me, true, ROOK, "Ra8 Kc2", Some("white")),
            set_up("Rook0002", me, true, ROOK, "Ra8 Kc3", Some("white")),
            set_up("Rook0003", me, true, ROOK, "Ra2+ Kxa2", None),
            set_up("Queen001", me, true, QUEEN, "Qb2+ Kxb2", None),
            set_up("Queen002", me, true, QUEEN, "Qb8 Kc2", Some("white")),
            set_up("Held0001", me, false, HELD, "Kxb2", None),
            set_up("Held0002", me, false, HELD, "Ka3 Rb8", Some("white")),
            set_up(
                "Isolani1",
                me,
                true,
                ISOLATED,
                "Re1 Nb4 Bb1 b6",
                Some("white"),
            ),
            set_up(
                "Isolani2",
                me,
                true,
                ISOLATED,
                "Re1 Nb4 Bb1 b6",
                Some("black"),
            ),
            set_up("Carlsbd1", me, false, CARLSBAD, "Qc2 Re8 Rab1 Bd6", None),
        ]
    };
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        super::practice::with_tablebases(profile.path());
        let (mut cx, window) = start(profile.path(), 1320., 1500.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        connect_showcase_with(&mut cx, window, profile.path(), me, synced());
        cx.update_window(window, |_, window, cx| {
            crate::shell::open(Page::Insights, window, cx)
        })
        .expect("the window");
        let started = std::time::Instant::now();
        while !cx.update(|cx| {
            crate::shell::view::<crate::pages::insights::InsightsPage>(cx).is_some_and(|page| {
                let page = page.read(cx);
                page.settled() && page.report_total().is_some_and(|total| total > 7.)
            })
        }) {
            assert!(started.elapsed() < Duration::from_secs(30), "the report");
            settle(&mut cx, window);
        }
        for _ in 0..8 {
            std::thread::sleep(Duration::from_millis(60));
            settle(&mut cx, window);
        }
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("insights-endgames-{name}.png")))
            .expect("the screenshot saves");
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn your_endgames() {
    use kchess_contracts::calls;
    use kchess_contracts::check::ArchivedGame;
    use kchess_contracts::types::DatabaseSource;
    let out = kchess_host::env::var("KCHESS_SCREENSHOTS")
        .expect("KCHESS_SCREENSHOTS names the output folder");
    let out = Path::new(&out).to_path_buf();
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/kchess-core-store/src/tablebase/fixtures");
    let games: [(&str, &[&str], &str); 4] = [
        (
            "8/8/8/8/8/8/1k6/R3K3 w - - 0 61",
            &["a1a2", "b2a2"],
            "white",
        ),
        (
            "8/8/8/8/8/8/1K6/r3k3 b - - 0 48",
            &["a1a2", "b2a2"],
            "black",
        ),
        (
            "8/8/8/8/8/2k5/8/1Q2K3 w - - 0 55",
            &["b1b2", "c3b2"],
            "white",
        ),
        ("8/8/8/8/8/8/1k6/R3K3 w - - 0 70", &["a1a8"], "white"),
    ];
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let folder = profile.path().join("tablebases");
        std::fs::create_dir_all(&folder).expect("the folder");
        for table in ["KQvK.rtbw", "KQvK.rtbz", "KRvK.rtbw", "KRvK.rtbz"] {
            std::fs::copy(fixtures.join(table), folder.join(table)).expect("a table");
        }
        let (mut cx, window) = start(profile.path(), 1100., 820.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        for (count, (fen, moves, side)) in games.iter().enumerate() {
            let day = count as i64 * 86_400_000;
            let (white, black) = if *side == "white" {
                ("You", "Stockfish")
            } else {
                ("Stockfish", "You")
            };
            let game = serde_json::json!({
                "id": format!("game-{count}"), "source": "computer",
                "startedAt": 1_761_091_200_000_i64 + day,
                "updatedAt": 1_761_091_260_000_i64 + day,
                "white": white, "black": black, "result": "1/2-1/2",
                "reason": "Insufficient material", "timeControl": "-", "finished": true,
                "setup": { "variant": "standard", "fen": fen }, "moves": moves,
            });
            let saved = cx.update(|cx| {
                cx.global::<crate::core::AppCore>()
                    .request(calls::build(|| {
                        Ok(calls::SaveArchivedGame {
                            game: ArchivedGame::new(game)?,
                        })
                    }))
            });
            cx.foreground_executor()
                .block_test(saved)
                .expect("the game is saved");
        }
        let started = std::time::Instant::now();
        while !cx.update(|cx| {
            cx.global::<kchess_ui_data::game_db::GameDbHandle>()
                .0
                .read(cx)
                .databases(cx)
                .iter()
                .any(|database| database.source == DatabaseSource::Own && database.games == 4)
        }) {
            assert!(started.elapsed() < Duration::from_secs(30), "Your games");
            settle(&mut cx, window);
        }
        cx.update_window(window, |_, window, cx| {
            kchess_page_practice::open_tab(crate::pages::practice::Tab::Endgames, window, cx)
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            use gpui_kit::test::TestWindowExt as _;
            let by = gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-3000.));
            window.scroll("endgame-courses", gpui_kit::ScrollDelta::Pixels(by), cx);
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("your-endgames-card-{name}.png")))
            .expect("the screenshot saves");
        cx.update(|cx| {
            crate::prefs::set(
                cx,
                crate::prefs::ViewPreference::EndgameView(Some(
                    kchess_contracts::types::EndgameView::Yours,
                )),
            )
        });
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("your-endgames-{name}.png")))
            .expect("the screenshot saves");
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn event_table() {
    use kchess_contracts::calls;
    use kchess_contracts::check::{DatabaseName, PgnFilePath};
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    let out = Path::new(&out).to_path_buf();
    std::fs::create_dir_all(&out).expect("the screenshot folder");
    const PLAYERS: [(&str, u32); 10] = [
        ("Gukesh D", 2794),
        ("Praggnanandhaa R", 2741),
        ("Abdusattorov, Nodirbek", 2768),
        ("Wei, Yi", 2743),
        ("Firouzja, Alireza", 2760),
        ("Giri, Anish", 2745),
        ("Erigaisi, Arjun", 2801),
        ("Keymer, Vincent", 2730),
        ("Van Foreest, Jorden", 2680),
        ("Mendonca, Leon Luke", 2650),
    ];
    let mut pgn = String::new();
    let mut round = 0;
    for (white, (w, we)) in PLAYERS.iter().enumerate() {
        for (black, (b, be)) in PLAYERS.iter().enumerate().skip(white + 1) {
            round += 1;
            let result = match (white * 7 + black * 3 + round) % 5 {
                0 | 1 => "1/2-1/2",
                2 | 3 => "1-0",
                _ => "0-1",
            };
            pgn += &format!(
                "[Event \"Tata Steel Masters\"]\n[Site \"Wijk aan Zee\"]\n\
                 [Date \"2025.01.{:02}\"]\n[Round \"{}\"]\n[White \"{w}\"]\n[Black \"{b}\"]\n\
                 [WhiteElo \"{we}\"]\n[BlackElo \"{be}\"]\n[Result \"{result}\"]\n\n1. e4 e5 {result}\n\n",
                18 + round % 13,
                1 + round % 13
            );
        }
    }
    let files = tempfile::tempdir().expect("a folder for the file");
    let path = files.path().join("tata.pgn");
    std::fs::write(&path, pgn).expect("the file");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1100., 820.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        let imported = cx.update(|cx| {
            cx.global::<crate::core::AppCore>()
                .request(calls::build(|| {
                    Ok(calls::GameDbImport {
                        path: PgnFilePath::new(path.to_string_lossy().into_owned())?,
                        into: None,
                        name: Some(DatabaseName::new("Tata Steel")?),
                    })
                }))
        });
        let database = cx
            .foreground_executor()
            .block_test(imported)
            .expect("the games are imported")
            .database
            .id;
        let page = cx.update(|cx| {
            cx.global::<crate::core::AppCore>()
                .request(calls::build(|| {
                    Ok(calls::GameDbGames {
                        query: kchess_contracts::types::GameDbQuery::new(
                            kchess_contracts::types::GameDbQueryFields {
                                database: database.clone(),
                                offset: 0,
                                limit: 1,
                                ..Default::default()
                            },
                        )?,
                    })
                }))
        });
        let game = cx
            .foreground_executor()
            .block_test(page)
            .expect("the games")
            .games[0]
            .id;
        cx.update_window(window, |_, window, cx| {
            kchess_page_database::event_table(
                database,
                game,
                "Tata Steel Masters".into(),
                window,
                cx,
            )
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.capture_screenshot(window)
            .expect("a screenshot")
            .save(out.join(format!("event-table-{name}.png")))
            .expect("the screenshot saves");
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
fn lessons() {
    let out =
        kchess_host::env::var_os("KCHESS_SCREENSHOTS").expect("KCHESS_SCREENSHOTS names a folder");
    for (folder, appearance) in [
        ("lessons-light", Appearance::Light),
        ("lessons-dark", Appearance::Dark),
    ] {
        let out = Path::new(&out).join(folder);
        std::fs::create_dir_all(&out).expect("the screenshot folder");
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1320., 880.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        cx.update_window(window, |_, window, cx| {
            kchess_page_practice::open_tab(crate::pages::practice::Tab::Lessons, window, cx)
        })
        .expect("the window");
        let shoot = |cx: &mut HeadlessAppContext, clicks: &[&'static str], name: &str| {
            for id in clicks {
                settle(cx, window);
                cx.update_window(window, |_, window, cx| window.click(*id, cx))
                    .expect("the window");
            }
            settle(cx, window);
            cx.capture_screenshot(window)
                .expect("a screenshot")
                .save(out.join(format!("{name}.png")))
                .expect("the screenshot saves");
        };
        shoot(&mut cx, &[], "courses");
        shoot(&mut cx, &["card-the-pieces"], "the-pieces");
        shoot(&mut cx, &["training-bp-rook", "lesson-next"], "walk");
        shoot(
            &mut cx,
            &["lesson-back", "card-tactics-1", "training-tx-fork"],
            "fork",
        );
        shoot(&mut cx, &["lesson-next"], "fork-exercise");
        shoot(
            &mut cx,
            &[
                "lesson-back",
                "card-advanced-tactics-2",
                "training-ax-greek-gift",
            ],
            "greek-gift",
        );
        shoot(&mut cx, &["lesson-next"], "greek-gift-exercise");
        shoot(
            &mut cx,
            &[
                "lesson-back",
                "card-advanced-tactics-2",
                "training-ax-counter-check",
                "lesson-next",
                "lesson-next",
                "lesson-next",
            ],
            "counter-check-as-black",
        );
        shoot(
            &mut cx,
            &[
                "lesson-back",
                "card-advanced-tactics-2",
                "training-ax-zugzwang",
            ],
            "zugzwang",
        );
        let quit = cx.update(crate::quit::quit);
        cx.foreground_executor().block_test(quit);
        crate::profile::TEST_DATA_DIR.set(None);
    }
}
