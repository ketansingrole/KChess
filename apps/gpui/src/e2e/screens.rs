mod boards;
mod library;
mod repertoire;
mod settings;
mod training;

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

fn wait_until_the_saved_game_is_resumed(cx: &mut HeadlessAppContext, window: AnyWindowHandle) {
    use crate::pages::local::LocalPage;
    for _ in 0..100 {
        if cx.update(|cx| {
            crate::shell::view::<LocalPage>(cx).is_some_and(|local| local.read(cx).resumed())
        }) {
            return;
        }
        settle(cx, window);
    }
    panic!("Over the board did not resume its saved game");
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
