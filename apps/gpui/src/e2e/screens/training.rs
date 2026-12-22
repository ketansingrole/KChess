use super::*;

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn insights_endgames() {
    use super::super::fake_lichess::set_up;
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
        super::super::practice::with_tablebases(profile.path());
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
pub(super) fn your_endgames() {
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
pub(super) fn event_table() {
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
pub(super) fn lessons() {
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
