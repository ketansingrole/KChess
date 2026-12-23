use super::Practice;
use super::open;
use crate::Tab;
use kchess_contracts::calls;
use kchess_contracts::types::AnalysisRequest;
use kchess_contracts::types::AnalysisUpdate;
use kchess_contracts::types::DatabaseInfo;
use kchess_contracts::types::DatabaseSource;
use kchess_contracts::types::EngineLine;
use kchess_contracts::types::EngineManaged;
use kchess_contracts::types::EngineStatus;
use kchess_contracts::types::GameDbPage;
use kchess_contracts::types::GameDbRow;
use kchess_contracts::types::GameDbStatus;
use kchess_contracts::types::GameResult;
use kchess_contracts::types::LichessGame;
use kchess_contracts::types::ProfileArea;
use kchess_ui_app::core::AppCore;
use kchess_ui_app::core::ClientEvent;
use kchess_ui_app::core::CoreEvent;
use kchess_ui_app::scripted::Script;
use serde_json::json;
use std::time::Duration;

const GAME: &str =
    "[White \"Morphy\"]\n[Black \"Duke\"]\n[Date \"1858.??.??\"]\n\n1. e4 e5 2. Nf3 Nc6 *";

const REPLY: Duration = Duration::from_millis(450);

fn engine_status(ready: bool) -> EngineStatus {
    EngineStatus {
        ready,
        path: String::new(),
        bundled: true,
        managed: EngineManaged {
            installed: false,
            path: String::new(),
            version: None,
            bytes: 0,
        },
        can_download: false,
        identity: ready.then(|| "stockfish".into()),
    }
}

fn guess(cx: &mut gpui_kit::TestAppContext, engine: bool) -> Practice {
    open(cx, Tab::Guess, |script: &Script| {
        script
            .answer::<calls::EngineStatus>(engine_status(engine))
            .answer::<calls::StartAnalysis>(1)
            .answer::<calls::StopAnalysis>(())
            .answer::<calls::GameDbStatus>(GameDbStatus {
                databases: Vec::new(),
                busy: false,
            })
            .answer::<calls::SearchPlayers>(Vec::new());
    })
}

impl Practice {
    fn start_typed(&mut self, pgn: &str) {
        self.click_label("Game PGN");
        self.type_text(pgn);
        self.click("guess-start");
    }

    fn banner(&mut self) -> Option<(String, String)> {
        self.drawn(|window, _| {
            use gpui_kit::test::TestWindowExt as _;
            window.try_find("status-banner").map(|banner| {
                (
                    banner.label().unwrap_or_default().to_string(),
                    banner.description().unwrap_or_default().to_string(),
                )
            })
        })
    }

    fn score(&mut self) -> String {
        self.label("guess-score").expect("the score")
    }

    fn play(&mut self, from: &str, to: &str) {
        self.drag_square(from, to, true);
    }

    fn searched(&self) -> AnalysisRequest {
        let calls = self.script.calls::<calls::StartAnalysis>();
        let last = calls.last().expect("a search");
        serde_json::from_value(last[0].clone()).expect("a search request")
    }

    fn engine_says(&mut self, lines: &[(&str, f64)]) {
        let request = self.searched();
        let moves = request.moves.clone().unwrap_or_default();
        let root = request
            .root_fen
            .clone()
            .unwrap_or_else(|| request.fen.clone());
        let update = AnalysisUpdate {
            id: 1,
            fen: request.fen.clone(),
            depth: 20.,
            nps: None,
            lines: lines
                .iter()
                .enumerate()
                .map(|(rank, (first, cp))| EngineLine {
                    rank: rank as u32 + 1,
                    depth: 20.,
                    cp: Some(*cp),
                    mate: None,
                    pv: vec![(*first).to_string()],
                })
                .collect(),
            done: false,
            context: kchess_domain::records::context::analysis_context(&root, &moves),
            client_id: request.client_id.and_then(|id| i64::try_from(id).ok()),
            reason: None,
            engine: "stockfish".into(),
            error: None,
            beside: false,
        };
        self.in_window(move |_, cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| {
                cx.emit(ClientEvent::Event(CoreEvent::Analysis(update)))
            });
        });
    }
}

#[gpui_kit::test]
fn a_game_that_cannot_be_guessed_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = guess(cx, false);
    assert!(page.shows("guess-start"));
    assert!(!page.enabled("guess-start"), "nothing typed");
    assert!(page.shows(("guess-classic", 0usize)));
    assert!(page.shows_label("Lichess username"));
    assert!(!page.shows("guess-databases"), "no database");

    page.start_typed("[Variant \"Atomic\"]\n\n1. e4 *");
    assert_eq!(
        page.label("guess-error").as_deref(),
        Some("Only standard chess games can be guessed")
    );
    assert!(page.shows("guess-start"));

    page.click_label("Game PGN");
    page.press("secondary-a");
    page.type_text("*");
    page.click("guess-start");
    assert_eq!(
        page.label("guess-error").as_deref(),
        Some("That game has no moves")
    );
}

#[gpui_kit::test]
fn without_the_engine_only_the_move_played_scores(cx: &mut gpui_kit::TestAppContext) {
    let mut page = guess(cx, false);
    page.start_typed(GAME);
    assert!(!page.shows("guess-start"));
    assert!(page.shows("guess-panel"));
    assert_eq!(page.score(), "0 points · 0 of 0 matched");
    assert_eq!(page.banner(), None, "nothing guessed yet");

    page.play("e2", "e4");
    let (title, detail) = page.banner().expect("the guess scored");
    assert_eq!(title, "e4 ✓");
    assert!(detail.contains("The move played"), "{detail}");
    assert_eq!(page.score(), "5 points · 1 of 1 matched");

    page.play("d2", "d4");
    assert_eq!(page.score(), "5 points · 1 of 1 matched");
    page.after(REPLY);
    page.play("d2", "d4");
    let (title, detail) = page.banner().expect("the guess scored");
    assert_eq!(title, "Played Nf3");
    assert_eq!(detail, "Your d4: Not the move played · 0 points");
    page.after(REPLY);

    let (title, detail) = page.banner().expect("the total");
    assert!(!title.is_empty());
    assert!(
        detail.starts_with("5 of 10 points (50%) · 1 of 2 moves matched"),
        "{detail}"
    );
    assert_eq!(page.label("guess-restart").as_deref(), Some("Again"));
    assert_eq!(
        page.script.count::<calls::StartAnalysis>(),
        0,
        "no engine to ask"
    );

    page.click("guess-restart");
    assert_eq!(page.score(), "0 points · 0 of 0 matched");
    assert_eq!(page.label("guess-restart").as_deref(), Some("Restart"));
    page.click("guess-another");
    assert!(page.shows("guess-start"));
}

#[gpui_kit::test]
fn guessing_as_black_plays_white_s_moves(cx: &mut gpui_kit::TestAppContext) {
    let mut page = guess(cx, false);
    page.click(("guess-side", 1usize));
    let stored = page.read_with(|_, cx| crate::prefs::get(cx).guess_side);
    assert_eq!(stored.map(|color| json!(color)), Some(json!("black")));
    page.start_typed(GAME);
    page.drag_square("e7", "e5", false);
    let (title, _) = page.banner().expect("the guess scored");
    assert_eq!(title, "e5 ✓");

    page.click(("guess-side", 0usize));
    assert_eq!(page.score(), "0 points · 0 of 0 matched");
    page.play("e2", "e4");
    assert_eq!(page.banner().expect("scored").0, "e4 ✓");
}

#[gpui_kit::test]
fn the_engine_scores_a_guess_by_how_close_it_comes(cx: &mut gpui_kit::TestAppContext) {
    let mut page = guess(cx, true);
    page.start_typed(GAME);
    let asked = page.searched();
    assert_eq!(asked.lines, 3, "the best lines");
    assert_eq!(asked.moves.as_deref(), Some(&[][..]));

    page.play("d2", "d4");
    let (title, _) = page.banner().expect("the guess being judged");
    assert_eq!(title, "d4…", "waits for the engine");
    page.engine_says(&[("e2e4", 30.), ("d2d4", 25.), ("c2c4", 10.)]);
    let (title, detail) = page.banner().expect("the guess scored");
    assert_eq!(title, "Played e4");
    assert_eq!(detail, "Your d4: As good as the best move · 4 points");
    assert_eq!(page.score(), "4 points · 0 of 1 matched");

    page.after(REPLY);
    let asked = page.searched();
    assert_eq!(asked.moves.as_ref().map(Vec::len), Some(2));
    page.engine_says(&[("d2d4", 40.), ("b1c3", 35.)]);
    let asked = page.searched();
    assert_eq!(asked.lines, 1, "the move played");
    assert_eq!(asked.moves.as_ref().map(Vec::len), Some(3));
    page.engine_says(&[("b8c6", 38.)]);
    page.play("h2", "h3");
    let asked = page.searched();
    assert_eq!(
        asked
            .moves
            .as_ref()
            .and_then(|moves| moves.last())
            .map(String::as_str),
        Some("h2h3")
    );
    page.engine_says(&[("d7d5", -20.)]);
    let (title, detail) = page.banner().expect("the guess scored");
    assert_eq!(title, "Played Nf3");
    assert!(detail.starts_with("Your h3:"), "{detail}");
    assert!(
        page.script.count::<calls::StopAnalysis>() > 0,
        "each look stops"
    );
}

#[gpui_kit::test]
fn a_famous_game_is_guessed_as_its_winner(cx: &mut gpui_kit::TestAppContext) {
    let mut page = guess(cx, false);
    page.click(("guess-classic", 0usize));
    assert!(!page.shows("guess-start"));
    let classic = crate::classics::CLASSICS[0].pgn;
    let side = crate::classics::winner(classic);
    let stored = page.read_with(|_, cx| crate::prefs::get(cx).guess_side);
    let expected = if side == shakmaty::Color::White {
        "white"
    } else {
        "black"
    };
    assert_eq!(stored.map(|color| json!(color)), Some(json!(expected)));
}

fn lichess_game(id: &str, color: &str) -> LichessGame {
    serde_json::from_value(serde_json::json!({
        "id": id, "account": "Alice", "createdAt": 0, "lastMoveAt": 0, "rated": true,
        "speed": "blitz", "perf": "blitz", "status": "mate", "color": color,
        "opponent": "bob", "moves": "e4 e5",
    }))
    .expect("a Lichess game")
}

#[gpui_kit::test]
fn a_players_game_is_found_and_guessed_as_them(cx: &mut gpui_kit::TestAppContext) {
    let mut page = guess(cx, false);
    page.script
        .on::<calls::RecentGames>(|call| {
            Ok(match call.username.as_str() {
                "alice" => vec![
                    lichess_game("guessed1", "black"),
                    lichess_game("guessed2", "white"),
                ],
                _ => Vec::new(),
            })
        })
        .on::<calls::ExportGame>(|call| match call.id.as_str() {
            "guessed1" => Ok(GAME.to_string()),
            _ => Err(kchess_contracts::CoreError::new(
                kchess_contracts::said::Said::data("Lichess is down"),
            )),
        });

    page.click_label("Lichess username");
    page.type_text("x");
    page.press("enter");
    assert_eq!(
        page.label("guess-find-error").as_deref(),
        Some("Lichess usernames are 2–30 letters, digits, - or _")
    );

    page.press("backspace");
    page.type_text("nobody");
    page.press("enter");
    assert_eq!(page.script.calls::<calls::RecentGames>().len(), 1);
    assert!(!page.shows(("guess-player-game", 0usize)), "no games");
    assert!(!page.shows("guess-find-error"));

    page.press("secondary-a");
    page.type_text("alice");
    page.press("enter");
    let asked = page.script.calls::<calls::RecentGames>();
    assert_eq!(asked.last().expect("asked")[0], "alice");
    assert!(page.shows(("guess-player-game", 1usize)));

    page.click(("guess-player-game", 1usize));
    assert!(
        page.label("guess-find-error").is_some(),
        "the game would not come"
    );
    assert!(page.shows("guess-start"));

    page.click(("guess-player-game", 0usize));
    assert!(!page.shows("guess-start"), "guessing the game");
    let stored = page.read_with(|_, cx| crate::prefs::get(cx).guess_side);
    assert_eq!(
        stored.map(|color| json!(color)),
        Some(json!("black")),
        "as Alice played it"
    );
}

fn database(id: &str, name: &str) -> DatabaseInfo {
    DatabaseInfo {
        id: id.into(),
        name: name.into(),
        source: DatabaseSource::Imported,
        games: 2,
        bytes: 2048,
        updated_at: 0,
        index_depth: 0,
        attribution: None,
        player: None,
        lichess_rating: None,
    }
}

fn row(id: u64, white: &str, black: &str) -> GameDbRow {
    GameDbRow {
        id,
        white: white.into(),
        black: black.into(),
        white_elo: None,
        black_elo: None,
        result: GameResult::BlackWins,
        event: None,
        site: None,
        date: None,
        round: None,
        eco: None,
        opening: None,
        plies: 4,
    }
}

#[gpui_kit::test]
fn a_game_from_your_databases_is_guessed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = guess(cx, false);
    page.script
        .answer::<calls::GameDbStatus>(GameDbStatus {
            databases: vec![database("tata", "Tata Steel")],
            busy: false,
        })
        .on::<calls::GameDbGames>(|call| {
            let games = match call.query.player.as_deref() {
                None => vec![row(1, "Carlsen", "Gukesh"), row(2, "Gukesh", "Carlsen")],
                Some("Gukesh") => vec![row(1, "Carlsen", "Gukesh")],
                Some(_) => {
                    return Err(kchess_contracts::CoreError::new(
                        kchess_contracts::said::Said::data("the database is locked"),
                    ));
                }
            };
            Ok(GameDbPage {
                total: games.len() as u64,
                games,
                offset: 0,
            })
        })
        .answer::<calls::GameDbGame>(GAME.to_string());
    let script = page.script.clone();
    page.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::GameDb]));
    assert!(page.shows("guess-databases"));
    assert!(page.shows(("guess-db-game", 1usize)));
    let asked = page.script.calls::<calls::GameDbGames>();
    assert_eq!(asked.last().expect("asked")[0]["database"], "tata");

    page.click_label("Player");
    page.type_text("Nobody");
    assert!(page.shows("guess-db-error"));
    for _ in 0.."Nobody".len() {
        page.press("backspace");
    }
    page.type_text("Gukesh");
    assert!(!page.shows("guess-db-error"));
    assert!(page.shows(("guess-db-game", 0usize)));
    assert!(!page.shows(("guess-db-game", 1usize)));
    page.click(("guess-db-game", 0usize));
    assert!(!page.shows("guess-start"));
    let stored = page.read_with(|_, cx| crate::prefs::get(cx).guess_side);
    assert_eq!(
        stored.map(|color| json!(color)),
        Some(json!("black")),
        "as Gukesh played it"
    );
}

#[gpui_kit::test]
fn a_spoken_move_makes_a_guess(cx: &mut gpui_kit::TestAppContext) {
    let mut page = guess(cx, false);
    page.start_typed("1. e4 e5 2. Nf3 Nc6 *");
    assert!(page.shows(("guess-voice", 0usize)));
    let drill = page.read(|page| page.guess()).expect("the guess drill");
    for text in ["e four", "confirm"] {
        let drill = drill.clone();
        page.in_window(move |_, cx| drill.update(cx, |guess, cx| guess.hear_for_test(text, cx)));
    }
    let (title, _) = page.banner().expect("the guess scored");
    assert_eq!(title, "e4 ✓");
}
