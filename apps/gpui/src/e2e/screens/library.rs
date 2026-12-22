use super::*;

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn home() {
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
pub(super) fn players_search() {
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
                            super::super::draw(window, cx);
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
pub(super) fn lichess_history_search() {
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

pub(super) fn home_sizes() -> Vec<(f32, f32)> {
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

pub(super) fn seed_due(cx: &mut HeadlessAppContext) {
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

pub(super) fn seed_played(cx: &mut HeadlessAppContext, unfinished: bool) {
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
