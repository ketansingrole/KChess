use super::*;

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn repertoire_check() {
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
pub(super) fn repertoire_your_games() {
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
pub(super) fn repertoire_from_games() {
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
pub(super) fn repertoire_opponent() {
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
                            username: super::super::fake_lichess::SCOUTED.into(),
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
                    super::super::fake_lichess::SCOUTED.into(),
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
