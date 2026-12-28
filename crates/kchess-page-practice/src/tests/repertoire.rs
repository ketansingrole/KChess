use super::Practice;
use super::open;
use super::open_with;
use crate::Tab;
use crate::repertoire::RepertoireAction;
use kchess_contracts::calls;
use kchess_contracts::types::ClearedMisses;
use kchess_contracts::types::DatabaseInfo;
use kchess_contracts::types::DatabaseSource;
use kchess_contracts::types::GameDbRepertoireBuilt;
use kchess_contracts::types::GameDbRepertoireCheck;
use kchess_contracts::types::GameDbRepertoireGames;
use kchess_contracts::types::GameDbRepertoireGap;
use kchess_contracts::types::GameDbRepertoireMove;
use kchess_contracts::types::GameDbStatus;
use kchess_contracts::types::GameDbVerdict;
use kchess_contracts::types::Keyed;
use kchess_contracts::types::Library;
use kchess_contracts::types::ProfileArea;
use kchess_contracts::types::StudyCommandResult;
use kchess_ui_board::analysis::Open;
use kchess_ui_board::testing::RecordingBoard;
use kchess_ui_nav::link::Link;
use serde_json::json;
use std::time::Duration;

const REPLY: Duration = Duration::from_secs(2);

fn italian() -> Library {
    serde_json::from_value(json!({
        "studies": [{
            "id": "s1", "name": "Italian", "pgn": "", "updatedAt": 1,
            "chapters": [
                { "id": "c1", "name": "Main", "pgn": "1. e4 e5 2. Nf3 {Develops} Nc6 3. Bc4" },
                { "id": "c2", "name": "Other", "pgn": "1. d4 d5" },
            ],
        }],
        "games": [], "mistakes": [], "sessions": {}, "joinedTournaments": [],
        "repertoireMisses": {}, "repertoireSchedule": {},
    }))
    .expect("a library")
}

fn database(id: &str, source: DatabaseSource, player: Option<&str>) -> DatabaseInfo {
    DatabaseInfo {
        player: player.map(|username| {
            serde_json::from_value(json!({ "site": "lichess", "username": username }))
                .expect("a player's games")
        }),
        ..kchess_ui_app::fixtures::database(id, &format!("{id} games"), source, 10)
    }
}

fn list(page: &mut Practice, databases: Vec<DatabaseInfo>) {
    page.script.answer::<calls::GameDbStatus>(GameDbStatus {
        databases,
        busy: false,
    });
    let script = page.script.clone();
    page.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::GameDb]));
}

fn repertoire_core(script: &kchess_ui_app::scripted::Script) {
    script
        .answer::<calls::PracticeLibrary>(Library::default())
        .on::<calls::RecordRepertoireMiss>(|call| {
            let fen = (call.fen.as_str().to_string(), serde_json::Number::from(1));
            Ok(Keyed(vec![(
                call.key.as_str().to_string(),
                Keyed(vec![fen]),
            )]))
        })
        .answer::<calls::ReviewRepertoireLine>(Default::default())
        .answer::<calls::GameDbStatus>(GameDbStatus {
            databases: Vec::new(),
            busy: false,
        });
}

impl Practice {
    fn feedback_title(&mut self) -> String {
        self.banner().expect("feedback").0
    }

    fn train_main_chapter(&mut self) {
        self.in_window(|window, cx| {
            kchess_ui_nav::link::follow(Link::TrainStudy("s1".into()), window, cx);
            crate::prefs::set(
                cx,
                crate::prefs::ViewPreference::RepertoireChapter(Some(
                    serde_json::from_value(json!("c1")).expect("a chapter"),
                )),
            );
        });
    }
}

#[gpui_kit::test]
fn with_nothing_to_drill_a_repertoire_is_made_from_your_games(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Openings, repertoire_core);
    assert!(page.shows("browse-openings"));
    assert!(
        !page.shows("repertoire-from-games"),
        "no games to make one from"
    );
    page.click("browse-openings");
    page.click("open-studies");
    assert_eq!(page.opened()[..], ["Openings", "Studies"]);

    list(&mut page, vec![database("own", DatabaseSource::Own, None)]);
    page.script
        .answer::<calls::GameDbRepertoireBuild>(GameDbRepertoireBuilt {
            games: 0,
            moves: 0,
            pgn: String::new(),
        });
    page.click("repertoire-from-games");
    page.click_label("Your games as Black");
    let built = page.script.calls::<calls::GameDbRepertoireBuild>();
    assert_eq!(built[0][0], "black");
    assert_eq!(built[0][1], "own");
    assert_eq!(
        page.script.count::<calls::StudyCommand>(),
        0,
        "nothing to save"
    );

    let saved = italian().studies;
    page.script
        .answer::<calls::GameDbRepertoireBuild>(GameDbRepertoireBuilt {
            games: 12,
            moves: 5,
            pgn: "1. e4 e5 *".into(),
        })
        .answer::<calls::StudyCommand>(StudyCommandResult {
            id: Some("s1".into()),
            conflict: None,
            removed: None,
            studies: saved,
            order: None,
        });
    page.wait(Duration::from_secs(10));
    page.click("repertoire-from-games");
    page.click_label("Your games as White");
    let command = page.script.calls::<calls::StudyCommand>();
    assert_eq!(command.len(), 1);
    assert_eq!(command[0][0]["name"], "Your games as White");
    let prefs = page.read_with(|_, cx| crate::prefs::get(cx).clone());
    assert_eq!(
        prefs.repertoire_color.map(|color| json!(color)),
        Some(json!("white"))
    );
    assert_eq!(
        prefs.repertoire_study.as_ref().map(|study| json!(study)),
        Some(json!("s1"))
    );
    assert!(
        page.opened()
            .contains(&r#"Practice:TrainStudy("s1")"#.to_string())
    );
    assert!(page.shows("repertoire-panel"), "drilling the new study");
}

#[gpui_kit::test]
fn a_study_line_is_drilled_on_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, Tab::Openings, &italian(), |script| {
        repertoire_core(script);
        script
            .answer::<calls::ClearRepertoireMisses>(ClearedMisses {
                misses: Keyed::default(),
                removed: Keyed(vec![("fen".into(), serde_json::Number::from(1))]),
            })
            .on::<calls::RestoreRepertoireMisses>(|call| {
                let fen = ("fen".to_string(), serde_json::Number::from(1));
                Ok(Keyed(vec![(
                    call.key.as_str().to_string(),
                    Keyed(vec![fen]),
                )]))
            });
    });
    page.train_main_chapter();
    assert!(page.shows_label("Chapter"), "two chapters to choose from");
    assert_eq!(page.feedback_title(), "New line");
    assert_eq!(
        page.actions(),
        [
            crate::Action::Repertoire(RepertoireAction::ShowMove),
            crate::Action::Repertoire(RepertoireAction::Restart),
        ]
    );

    page.drag_square("e2", "e4", true);
    assert_eq!(page.feedback_title(), "e4 ✓");
    page.wait(REPLY);
    page.drag_square("d2", "d4", true);
    let (title, detail) = page.banner().expect("told");
    assert_eq!(title, "Not in your repertoire");
    assert_eq!(detail, "Expected Nf3");
    assert_eq!(page.script.count::<calls::RecordRepertoireMiss>(), 1);
    assert!(page.enabled("forget-mistakes"));

    page.click("show-move");
    page.drag_square("g1", "f3", true);
    assert_eq!(page.feedback_title(), "Nf3 ✓");
    page.wait(REPLY);
    page.drag_square("f1", "c4", true);
    assert_eq!(page.feedback_title(), "End of this line");
    let reviewed = page.script.calls::<calls::ReviewRepertoireLine>();
    assert_eq!(reviewed.len(), 1);
    assert_eq!(
        reviewed[0][2], false,
        "a line with a miss is answered wrong"
    );
    page.wait(REPLY);
    assert_eq!(page.feedback_title(), "New line");

    page.click("forget-mistakes");
    assert_eq!(page.script.count::<calls::ClearRepertoireMisses>(), 1);
    assert!(!page.enabled("forget-mistakes"), "forgotten");

    page.wait(Duration::from_secs(1));
    page.click("undo-forget-mistakes");
    assert_eq!(page.script.count::<calls::RestoreRepertoireMisses>(), 1);
    assert!(page.enabled("forget-mistakes"), "brought back");

    page.click("restart-line");
    assert_eq!(page.feedback_title(), "New line");
    page.click(("repertoire-color", 1usize));
    page.wait(REPLY);
    page.drag_square("e7", "e5", false);
    assert_eq!(page.feedback_title(), "e5 ✓");
}

fn due_italian() -> Library {
    let mut library = italian();
    let chapter = library.studies[0].chapters[0].clone();
    let roots = kchess_domain::training::repertoire_lines::study_roots(&[chapter]);
    let leaves = kchess_domain::training::repertoire_lines::leaves(&roots[0]);
    let line = kchess_domain::training::repertoire_lines::line_id(&roots[0], &leaves[0]);
    let card = json!({ "memory": { "stability": 1., "difficulty": 6. }, "reviewed": 0, "due": 0, "reps": 1, "lapses": 0 });
    library.repertoire_schedule =
        serde_json::from_value(json!({ "s1:white": { line: card } })).expect("a schedule");
    library
}

#[gpui_kit::test]
fn a_due_line_is_reviewed_first(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, Tab::Openings, &italian(), |script| {
        repertoire_core(script);
        script.answer::<calls::PracticeLibrary>(due_italian());
    });
    page.train_main_chapter();
    assert_eq!(page.label("repertoire-due").as_deref(), Some("1 line due"));
    assert_eq!(page.feedback_title(), "Line due for review");
    assert!(
        page.actions()
            .contains(&crate::Action::Repertoire(RepertoireAction::Review))
    );
    page.click("review-due");
    assert_eq!(page.feedback_title(), "Line due for review");
    for (from, to) in [("e2", "e4"), ("g1", "f3"), ("f1", "c4")] {
        page.drag_square(from, to, true);
        page.wait(Duration::from_millis(500));
    }
    let reviewed = page.script.calls::<calls::ReviewRepertoireLine>();
    assert_eq!(reviewed.len(), 1);
    assert_eq!(reviewed[0][2], true, "answered without a mistake");
    page.wait(REPLY);
    assert_eq!(page.feedback_title(), "Due lines reviewed");
    assert!(!page.enabled("review-due"));
}

#[gpui_kit::test]
fn an_opening_is_drilled_and_saved_as_a_study(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Openings, |script| {
        repertoire_core(script);
        script
            .fail::<calls::PositionLookup>("Lichess is unreachable")
            .answer::<calls::StudyCommand>(StudyCommandResult {
                id: Some("s2".into()),
                conflict: None,
                removed: None,
                studies: italian().studies,
                order: None,
            });
    });
    page.in_window(|window, cx| {
        let choice = kchess_contracts::types::OpeningChoice {
            name: "Sicilian Defense".into(),
            moves: vec!["e2e4".into(), "c7c5".into()],
        };
        kchess_ui_nav::link::follow(Link::TrainOpening(choice), window, cx);
    });
    let repertoire = page.read(|page| page.repertoire()).expect("the trainer");
    let drilled = page.read_with(|_, cx| repertoire.read(cx).drilled_opening().map(str::to_string));
    assert_eq!(drilled.as_deref(), Some("Sicilian Defense"));
    assert_eq!(
        page.script.count::<calls::PositionLookup>(),
        1,
        "stops at the failure"
    );
    page.drag_square("e2", "e4", true);
    assert_eq!(page.feedback_title(), "e4 ✓");
    page.wait(Duration::from_millis(500));
    assert_eq!(page.feedback_title(), "End of this line");

    page.click("save-opening");
    let saved = page.script.calls::<calls::StudyCommand>();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0][0]["name"], "Sicilian Defense");
    let studies = page.read_with(|_, cx| {
        cx.global::<crate::studies::StudyHandle>()
            .0
            .read(cx)
            .items()
            .len()
    });
    assert_eq!(studies, 1, "the study saved is listed");
}

#[gpui_kit::test]
fn an_opening_drill_goes_on_after_leaving_the_page_while_replies_load(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, Tab::Openings, |script| {
        repertoire_core(script);
        script.fail::<calls::PositionLookup>("Lichess is unreachable");
    });
    let hold = page.script.hold::<calls::PositionLookup>();
    page.in_window(|window, cx| {
        let choice = kchess_contracts::types::OpeningChoice {
            name: "Ruy Lopez".into(),
            moves: ["e2e4", "e7e5", "g1f3"].map(String::from).to_vec(),
        };
        kchess_ui_nav::link::follow(Link::TrainOpening(choice), window, cx);
    });
    assert_eq!(page.feedback_title(), "Loading popular replies…");
    assert!(!page.enabled("save-opening"));
    page.drag_square("e2", "e4", true);
    page.wait(REPLY);
    page.drag_square("g1", "f3", true);
    assert_eq!(page.feedback_title(), "Nf3 ✓");
    assert!(!page.enabled("show-move"), "nothing to play yet");

    page.click(("practice-tabs", 0usize));
    assert_ne!(page.tab(), Tab::Openings);
    hold.release();
    page.settle();
    page.in_window(|window, cx| crate::open_tab(Tab::Openings, window, cx));
    page.wait(Duration::from_millis(100));
    assert_eq!(page.tab(), Tab::Openings);
    assert_eq!(page.feedback_title(), "End of this line");
    assert!(page.enabled("save-opening"));
    assert_eq!(page.script.count::<calls::PositionLookup>(), 1);
    page.wait(REPLY);
    assert_eq!(page.feedback_title(), "New line");
    page.drag_square("e2", "e4", true);
    assert_eq!(page.feedback_title(), "e4 ✓");
}

fn below_the_board(page: &mut Practice) -> Vec<gpui_kit::Bounds<gpui_kit::Pixels>> {
    page.drawn(|window, _| {
        use gpui_kit::test::TestWindowExt as _;
        ["status-banner", "show-move", "restart-line", "save-opening"]
            .map(|id| window.find(id).bounds())
            .to_vec()
    })
}

fn sliding_piece(page: &mut Practice) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
    page.drawn(|window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find(("board-slide", 0usize))
            .map(|piece| piece.bounds())
    })
}

#[gpui_kit::test]
fn popular_replies_arriving_move_nothing_on_the_page_nor_a_sliding_piece(
    cx: &mut gpui_kit::TestAppContext,
) {
    for (answered, moves) in [
        (true, &["e2e4", "e7e5", "g1f3"][..]),
        (true, &["e2e4", "e7e5"]),
        (false, &["e2e4", "e7e5", "g1f3"]),
    ] {
        let mut page = open(cx, Tab::Openings, |script| {
            repertoire_core(script);
            if answered {
                script.on::<calls::PositionLookup>(|call| {
                    let moves = ["g1f3", "b8c6", "f1c4"].map(
                        |uci| json!({ "uci": uci, "san": uci, "white": 9, "draws": 9, "black": 9 }),
                    );
                    Ok(serde_json::from_value(json!({
                        "kind": call.kind, "fen": call.fen, "fetchedAt": 0, "moves": moves,
                        "cached": false, "stale": false,
                    }))
                    .expect("a lookup"))
                });
            } else {
                script.fail::<calls::PositionLookup>("Lichess is unreachable");
            }
        });
        let hold = page.script.hold::<calls::PositionLookup>();
        let choice = kchess_contracts::types::OpeningChoice {
            name: "King's Pawn".into(),
            moves: moves.iter().map(ToString::to_string).collect(),
        };
        page.in_window(|window, cx| {
            kchess_ui_nav::link::follow(Link::TrainOpening(choice), window, cx);
        });
        let started = below_the_board(&mut page);
        page.drag_square("e2", "e4", true);
        assert_eq!(below_the_board(&mut page), started, "the row changes place");
        for _ in 0..200 {
            if sliding_piece(&mut page).is_some() {
                break;
            }
            page.wait(Duration::from_millis(10));
        }
        page.wait(Duration::from_millis(50));
        let sliding = sliding_piece(&mut page).expect("the reply slides");
        while hold.waiting() > 0 {
            hold.release_one(hold.held() - 1);
            page.settle();
        }
        assert!(page.enabled("save-opening"), "the replies are here");
        assert_eq!(sliding_piece(&mut page), Some(sliding), "{moves:?}");
        assert_eq!(below_the_board(&mut page), started, "{answered} {moves:?}");
        page.wait(Duration::from_millis(50));
        let later = sliding_piece(&mut page).expect("it slides on");
        assert!(later.origin.y > sliding.origin.y);
        page.wait(Duration::from_secs(1));
        assert_eq!(sliding_piece(&mut page), None);
        page.drag_square("g1", "f3", true);
        assert_eq!(
            page.feedback_title(),
            if moves.len() == 3 && !answered {
                "End of this line"
            } else {
                "Nf3 ✓"
            }
        );
    }
}

#[gpui_kit::test]
fn popular_replies_arriving_before_the_first_move_change_only_what_is_said(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, Tab::Openings, |script| {
        repertoire_core(script);
        script.fail::<calls::PositionLookup>("Lichess is unreachable");
    });
    let hold = page.script.hold::<calls::PositionLookup>();
    page.in_window(|window, cx| {
        let choice = kchess_contracts::types::OpeningChoice {
            name: "Ruy Lopez".into(),
            moves: ["e2e4", "e7e5", "g1f3"].map(String::from).to_vec(),
        };
        kchess_ui_nav::link::follow(Link::TrainOpening(choice), window, cx);
    });
    assert_eq!(page.feedback_title(), "Loading popular replies…");
    let before = below_the_board(&mut page);
    hold.release();
    page.settle();
    assert_eq!(page.feedback_title(), "New line");
    assert_eq!(below_the_board(&mut page), before);
}

fn played(
    uci: &str,
    san: &str,
    games: u64,
    verdict: Option<GameDbVerdict>,
) -> GameDbRepertoireMove {
    GameDbRepertoireMove {
        uci: uci.into(),
        san: san.into(),
        games,
        white: games / 2,
        draws: games / 4,
        black: games / 4,
        rating: None,
        verdict,
    }
}

#[gpui_kit::test]
fn a_repertoire_is_checked_against_databases_and_games(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, Tab::Openings, &italian(), repertoire_core);
    let board = page.in_window(|_, cx| RecordingBoard::install(cx));
    page.train_main_chapter();
    list(
        &mut page,
        vec![
            database("own", DatabaseSource::Own, None),
            database("masters", DatabaseSource::Master, None),
            database("hikaru", DatabaseSource::Player, Some("Hikaru")),
        ],
    );
    page.script
        .on::<calls::GameDbRepertoire>(|call| {
            Ok(call
                .steps
                .iter()
                .map(|step| GameDbRepertoireCheck {
                    fen: step.fen.clone(),
                    games: 100,
                    moves: vec![
                        played("d2d4", "d4", 80, None),
                        played(&step.moves[0], "e4", 2, Some(GameDbVerdict::Rare)),
                    ],
                })
                .collect())
        })
        .answer::<calls::GameDbRepertoireGames>(GameDbRepertoireGames {
            games: 7,
            reached: 5,
            gaps: vec![GameDbRepertoireGap {
                step: 0,
                uci: "d2d4".into(),
                san: "d4".into(),
                yours: true,
                prepared: false,
                games: 2,
                won: 1,
                drawn: 1,
                lost: 0,
                last: Some("2024.05.01".into()),
            }],
        })
        .answer::<calls::GameDbRepertoirePlayer>(GameDbRepertoireGames {
            games: 0,
            reached: 0,
            gaps: Vec::new(),
        });

    page.click("repertoire-check");
    page.click_label("Against databases");
    let summary = page.label("repertoire-check-summary").expect("checked");
    assert_eq!(summary, "3 moves checked · 3 to look at");
    page.click(("repertoire-check-move", 0usize));
    assert_eq!(
        board.opened().last(),
        Some(&Open::Line(vec!["e2e4".into()]))
    );
    page.wait(Duration::from_secs(1));

    page.click("repertoire-check");
    page.click_label("Against databases");
    page.click(("repertoire-check-add", 0usize));
    assert_eq!(
        board.opened().last(),
        Some(&Open::StudyLine {
            study: "s1".into(),
            chapter: "c1".into(),
            moves: vec!["d2d4".into()],
        })
    );
    page.wait(Duration::from_secs(1));

    page.click("repertoire-check");
    page.click_label("Against your games");
    assert_eq!(
        page.label("repertoire-games-summary").as_deref(),
        Some("7 games as White · 5 in the repertoire · 2 left it")
    );
    page.click(("repertoire-games-move", 0usize));
    assert_eq!(
        board.opened().last(),
        Some(&Open::Line(vec!["d2d4".into()]))
    );
    page.wait(Duration::from_secs(1));

    page.click("repertoire-check");
    page.click_label("Against Hikaru");
    assert_eq!(
        page.label("repertoire-games-summary").as_deref(),
        Some("None of Hikaru's games as Black")
    );
    let asked = page.script.calls::<calls::GameDbRepertoirePlayer>();
    assert_eq!(asked[0][2], "hikaru");
}

#[gpui_kit::test]
fn a_repertoire_is_checked_against_players_at_a_rating(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, Tab::Openings, &italian(), repertoire_core);
    page.train_main_chapter();
    page.script.on::<calls::PositionLookup>(|call| {
        let first = call.fen.as_str().starts_with("rnbqkbnr/pppppppp/8/8/4P3/");
        let moves = if first {
            json!([
                { "uci": "c7c5", "san": "c5", "white": 30, "draws": 0, "black": 30 },
                { "uci": "e7e5", "san": "e5", "white": 20, "draws": 0, "black": 20 },
            ])
        } else {
            json!([])
        };
        Ok(serde_json::from_value(json!({
            "kind": "opening", "fetchedAt": 1, "fen": call.fen.as_str(), "moves": moves, "cached": false, "stale": false,
        }))
        .expect("a lookup"))
    });
    let ratings = |page: &Practice| -> Vec<serde_json::Value> {
        page.script
            .calls::<calls::PositionLookup>()
            .into_iter()
            .map(|args| args[2]["ratings"][0].clone())
            .collect()
    };

    page.click("repertoire-check");
    page.click_label("Against players at your rating");
    page.settle();
    assert!(ratings(&page).iter().all(|rating| rating == 1600));
    let summary = page.label("repertoire-rating-summary").expect("checked");
    assert!(summary.ends_with("1 move without an answer"), "{summary}");
    assert!(page.shows(("repertoire-rating-move", 0usize)));
    assert!(!page.shows(("repertoire-rating-move", 1usize)));

    let before = ratings(&page).len();
    page.click("repertoire-rating-2000");
    page.settle();
    assert!(ratings(&page)[before..].iter().all(|rating| rating == 2000));
    assert!(ratings(&page).len() > before);
}
