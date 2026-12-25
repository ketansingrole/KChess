use super::*;

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn home() {
    let out = folder("home");
    let only = kchess_host::env::var("KCHESS_HOME_STATES").unwrap_or_default();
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
                open(&mut cx, window, Page::Dashboard);
                for _ in 0..6 {
                    settle(&mut cx, window);
                }
                shoot(
                    &mut cx,
                    window,
                    out.join(format!("{state}-{name}-{width}.png")),
                );
                finish(&mut cx);
            }
        }
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn players_search() {
    let out = folder("players-search");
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
                open(&mut cx, window, Page::Players);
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
                shoot(
                    &mut cx,
                    window,
                    out.join(format!("{state}-{name}-{width}.png")),
                );
                finish(&mut cx);
            }
        }
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn lichess_history_search() {
    let out = folder("lichess-history");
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
                shoot(
                    &mut cx,
                    window,
                    out.join(format!("{state}-{name}-{width}.png")),
                );
                finish(&mut cx);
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
    let study = save_study(cx, "Open games", "1. e4 e5 2. Nf3 Nc6 (2... d6) 3. Bb5 *");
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
