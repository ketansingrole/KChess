use super::*;
use crate::pages::practice::PracticePage;
use kchess_contracts::types::ColorName;
use kchess_page_practice::Repertoire;

fn against_stockfish(count: i64, moves: &[&str], result: &str) -> serde_json::Value {
    serde_json::json!({
        "id": format!("game-{count}"), "source": "computer",
        "startedAt": 1_761_091_200_000_i64 + count * 86_400_000,
        "updatedAt": 1_761_091_260_000_i64 + count * 86_400_000,
        "white": "You", "black": "Stockfish", "result": result,
        "reason": "Checkmate", "timeControl": "-", "finished": true,
        "setup": { "variant": "standard", "fen": crate::game::STANDARD_FEN }, "moves": moves,
    })
}

fn train_study(cx: &mut HeadlessAppContext, window: AnyWindowHandle, id: String, color: ColorName) {
    cx.update_window(window, |_, window, cx| {
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::RepertoireColor(Some(color)),
        );
        kchess_ui_nav::link::follow(kchess_ui_nav::link::Link::TrainStudy(id), window, cx)
    })
    .expect("the window");
    settle(cx, window);
}

fn with_trainer(
    cx: &mut HeadlessAppContext,
    window: AnyWindowHandle,
    act: impl FnOnce(&mut Repertoire, &mut gpui_kit::Window, &mut gpui_kit::Context<Repertoire>),
) {
    cx.update_window(window, |_, window, cx| {
        let trainer = crate::shell::view::<PracticePage>(cx)
            .and_then(|page| page.read(cx).repertoire())
            .expect("the repertoire trainer");
        trainer.update(cx, |trainer, cx| act(trainer, window, cx))
    })
    .expect("the window");
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn repertoire_check() {
    use kchess_contracts::calls;
    use kchess_contracts::check::{DatabaseName, PgnFilePath};
    let out = folder("");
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
        let id = save_study(&mut cx, "Sicilian", repertoire);
        train_study(&mut cx, window, id, ColorName::Black);
        with_trainer(&mut cx, window, |trainer, window, cx| {
            trainer.check_against_databases(window, cx)
        });
        settle(&mut cx, window);
        shoot(
            &mut cx,
            window,
            out.join(format!("repertoire-check-{name}.png")),
        );
        finish(&mut cx);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn repertoire_your_games() {
    let out = folder("");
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
                save_archived(&mut cx, against_stockfish(count, moves, result));
            }
        }
        wait_for_own_games(&mut cx, window, |_| true);
        let id = save_study(&mut cx, "1. e4", repertoire);
        train_study(&mut cx, window, id, ColorName::White);
        with_trainer(&mut cx, window, |trainer, window, cx| {
            trainer.check_against_your_games(window, cx)
        });
        settle(&mut cx, window);
        shoot(
            &mut cx,
            window,
            out.join(format!("repertoire-your-games-{name}.png")),
        );
        finish(&mut cx);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn repertoire_from_games() {
    let out = folder("");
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
                save_archived(&mut cx, against_stockfish(count, moves, "1-0"));
            }
        }
        wait_for_own_games(&mut cx, window, |_| true);
        train_study(&mut cx, window, String::new(), ColorName::White);
        shoot(
            &mut cx,
            window,
            out.join(format!("repertoire-from-games-empty-{name}.png")),
        );
        with_trainer(&mut cx, window, |trainer, window, cx| {
            trainer.make_from_games("own".into(), None, shakmaty::Color::White, window, cx)
        });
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
        shoot(
            &mut cx,
            window,
            out.join(format!("repertoire-from-games-{name}.png")),
        );
        finish(&mut cx);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn repertoire_opponent() {
    use kchess_contracts::calls;
    use kchess_contracts::types::{GameSite, PlayerGames, PlayerGamesFields};
    let out = folder("");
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
        let id = save_study(&mut cx, "Sicilian", repertoire);
        train_study(&mut cx, window, id, ColorName::Black);
        with_trainer(&mut cx, window, |trainer, window, cx| {
            trainer.check_against_player(
                database,
                super::super::fake_lichess::SCOUTED.into(),
                window,
                cx,
            )
        });
        settle(&mut cx, window);
        shoot(
            &mut cx,
            window,
            out.join(format!("repertoire-opponent-{name}.png")),
        );
        finish(&mut cx);
    }
}
