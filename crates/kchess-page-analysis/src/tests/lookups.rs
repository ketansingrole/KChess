use kchess_contracts::types::GameDbNovelty;
use kchess_contracts::types::{
    DatabaseInfo, DatabaseSource, GameDbFoundGame, GameDbOpeningLine, GameDbOpeningReport,
    GameDbOpeningTrends, GameDbPlan, GameDbRatingBand, GameDbRow, GameDbSaved, GameDbSimilarGame,
    GameDbStatus, GameDbTally, GameDbTheme, GameDbThemeCount, GameDbYear, GameResult, NoveltyMove,
    ProfileArea,
};
use kchess_contracts::types::{PositionLookup, PositionLookupKind, SavedLookup};
use kchess_contracts::{ErrorKind, calls};
use kchess_ui_app::fixtures::database;
use std::time::Duration;

use super::{Board, GAME, open_board};

fn tata() -> DatabaseInfo {
    database("tata", "Tata Steel", DatabaseSource::Imported, 3)
}

pub(super) fn with_databases(
    cx: &mut gpui_kit::TestAppContext,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Board {
    let mut board = open_board(cx, Default::default(), |core| {
        core.answer::<calls::GameDbStatus>(GameDbStatus {
            databases: vec![tata()],
            busy: false,
        });
        script(core);
    });
    let core = board.script.clone();
    board.in_window(move |_, cx| core.changed_elsewhere(cx, vec![ProfileArea::GameDb]));
    board
}

fn moved(san: &str, uci: &str, games: u64) -> NoveltyMove {
    NoveltyMove {
        san: san.into(),
        uci: uci.into(),
        games,
    }
}

fn report() -> GameDbOpeningReport {
    GameDbOpeningReport {
        white: 5,
        draws: 4,
        black: 3,
        lines: vec![GameDbOpeningLine {
            moves: vec![
                moved("e4", "e2e4", 8),
                moved("c5", "c7c5", 6),
                moved("Nf3", "g1f3", 5),
            ],
            white: 3,
            draws: 2,
            black: 1,
        }],
        best: vec![GameDbFoundGame {
            database: "tata".into(),
            game: GameDbRow {
                id: 7,
                white: "Carlsen, Magnus".into(),
                black: "Gukesh D".into(),
                white_elo: Some(2830),
                black_elo: Some(2794),
                result: GameResult::WhiteWins,
                event: Some("Tata Steel".into()),
                site: None,
                date: Some("2024.01.20".into()),
                round: None,
                eco: None,
                opening: None,
                plies: 4,
            },
        }],
    }
}

#[gpui_kit::test]
fn a_reported_game_opens_and_is_saved_back(cx: &mut gpui_kit::TestAppContext) {
    let mut board = with_databases(cx, |core| {
        core.answer::<calls::GameDbOpeningReport>(report())
            .answer::<calls::GameDbGame>(
                "[White \"Carlsen, Magnus\"]\n[Black \"Gukesh D\"]\n\n1. e4 c5 2. Nf3 d6 1-0"
                    .into(),
            )
            .answer::<calls::GameDbReplaceGame>(GameDbSaved {
                database: tata(),
                game: 8,
            });
    });
    board.more("Opening report");
    board.click_label("Carlsen, Magnus against Gukesh D, 1-0");
    board.after_animations();
    let read = board.script.calls::<calls::GameDbGame>();
    assert_eq!(
        read,
        [vec![serde_json::json!("tata"), serde_json::json!(7)]]
    );
    assert!(board.pgn().contains("d6"), "{}", board.pgn());
    let from = board.read(|page| page.database_game().cloned());
    assert_eq!(
        from.map(|game| (game.database, game.game)),
        Some(("tata".into(), 7))
    );

    board.click("analysis-end");
    board.drag_square("d2", "d4", true);
    board.click("study-actions");
    board.click_label("Save changes to Tata Steel");
    board.after_animations();
    let replaced = board.script.calls::<calls::GameDbReplaceGame>();
    assert_eq!(replaced.len(), 1, "{replaced:?}");
    assert_eq!(replaced[0][0], "tata");
    assert_eq!(replaced[0][1], 7);
    assert!(
        replaced[0][2]
            .as_str()
            .is_some_and(|pgn| pgn.contains("d4"))
    );
    let now = board.read(|page| page.database_game().cloned());
    assert_eq!(
        now.map(|game| game.game),
        Some(8),
        "the game saved in its place"
    );
}

#[gpui_kit::test]
fn the_game_is_saved_to_a_database(cx: &mut gpui_kit::TestAppContext) {
    let mut board = with_databases(cx, |core| {
        core.answer::<calls::GameDbAddGames>(GameDbSaved {
            database: tata(),
            game: 4,
        });
    });
    board.load(GAME);
    board.click("study-actions");
    board.click_label("Save to database…");
    assert!(board.dialog_open());
    board.click("target-confirm");
    board.after_animations();
    let added = board.script.calls::<calls::GameDbAddGames>();
    assert_eq!(added.len(), 1, "{added:?}");
    assert!(
        added[0][0]
            .as_str()
            .is_some_and(|pgn| pgn.contains("Develops"))
    );
    let saved = board.read(|page| page.database_game().cloned());
    assert_eq!(
        saved.map(|game| (game.database, game.game)),
        Some(("tata".into(), 4))
    );
}

#[gpui_kit::test]
fn the_novelty_waits_for_engine_help_and_databases(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_board::live_game::Pause;
    let mut board = with_databases(cx, |core| {
        core.answer::<calls::GameDbNovelty>(GameDbNovelty {
            ply: Some(0),
            games: 0,
            played: Vec::new(),
        });
    });
    board.pause(Some(Pause::LiveGame));
    board.load(GAME);
    board.wait(Duration::from_secs(1));
    assert_eq!(board.script.count::<calls::GameDbNovelty>(), 0);
    board.pause(None);
    board.wait(Duration::from_secs(1));
    assert_eq!(
        board.script.count::<calls::GameDbNovelty>(),
        1,
        "asked once lent"
    );
    assert!(board.shows_label("e4, novelty"));
    board.pause(Some(Pause::LiveGame));
    assert!(!board.shows_label("e4, novelty"), "hidden again");
}

#[gpui_kit::test]
fn the_novelty_is_not_asked_without_a_database(cx: &mut gpui_kit::TestAppContext) {
    let mut bare = open_board(cx, Default::default(), |_| {});
    bare.load(GAME);
    bare.wait(Duration::from_secs(1));
    assert_eq!(
        bare.script.count::<calls::GameDbNovelty>(),
        0,
        "no database"
    );
}

#[gpui_kit::test]
fn the_opening_report_plays_its_lines(cx: &mut gpui_kit::TestAppContext) {
    let mut board = with_databases(cx, |core| {
        core.answer::<calls::GameDbOpeningReport>(report());
    });
    board.more("Opening report");
    assert!(board.dialog_open());
    let asked = board.script.calls::<calls::GameDbOpeningReport>();
    assert_eq!(asked, [vec![serde_json::json!(crate::game::STANDARD_FEN)]]);
    assert_eq!(board.label("opening-games").as_deref(), Some("12 games"));
    assert!(
        board.shows_label("Play 1. e4 c5 2. Nf3"),
        "{:?}",
        board.labels()
    );
    board.click(("opening-line", 0usize));
    board.after_animations();
    assert!(!board.dialog_open());
    assert_eq!(board.san(), "Nf3", "the line played to its end");
    assert!(board.pgn().contains("1. e4 c5 2. Nf3"), "{}", board.pgn());
}

#[gpui_kit::test]
fn an_empty_or_failed_report_offers_nothing(cx: &mut gpui_kit::TestAppContext) {
    let mut board = with_databases(cx, |core| {
        core.answer::<calls::GameDbOpeningReport>(GameDbOpeningReport::default());
    });
    board.more("Opening report");
    assert!(board.dialog_open());
    assert!(!board.shows("opening-games"));
    assert!(!board.shows(("opening-line", 0usize)));
    board.press("escape");
    board.after_animations();
    board
        .script
        .fail::<calls::GameDbOpeningReport>("The database is locked");
    board.more("Opening report");
    assert!(board.dialog_open());
    assert!(!board.shows("opening-games"));
}

#[gpui_kit::test]
fn without_databases_there_is_no_opening_report(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open_board(cx, Default::default(), |_| {});
    board.click("analysis-more");
    assert!(board.shows_label("Copy FEN"), "the menu is open");
    assert!(!board.shows_label("Opening report"));
    assert!(!board.shows_label("Games with this position"));
}

fn year(year: i32, white: u64) -> GameDbYear {
    GameDbYear {
        year,
        tally: GameDbTally {
            white,
            draws: 1,
            black: 0,
        },
    }
}

fn trends() -> GameDbOpeningTrends {
    GameDbOpeningTrends {
        years: vec![year(2019, 4), year(2022, 6)],
        ratings: vec![GameDbRatingBand {
            from: Some(2600),
            to: None,
            tally: GameDbTally {
                white: 5,
                draws: 4,
                black: 3,
            },
        }],
        first: report().best,
        followed: 12,
        plans: vec![GameDbPlan {
            side: shakmaty::Color::White,
            san: "Nf3".into(),
            games: 9,
        }],
        themes: vec![GameDbThemeCount {
            theme: GameDbTheme::KingAttack,
            games: 3,
        }],
    }
}

#[gpui_kit::test]
fn the_opening_report_follows_the_opening_through_the_years(cx: &mut gpui_kit::TestAppContext) {
    let mut board = with_databases(cx, |core| {
        core.answer::<calls::GameDbOpeningReport>(report())
            .answer::<calls::GameDbOpeningTrends>(trends())
            .answer::<calls::GameDbGame>("1. e4 c5 2. Nf3 d6 1-0".into());
    });
    board.more("Opening report");
    assert_eq!(
        board.label(("opening-rating", 0usize)).as_deref(),
        Some("2,600 and over: 12 games")
    );
    let plan = board.label(("opening-white-plan", 0usize));
    assert_eq!(plan.as_deref(), Some("Nf3, in 75% of the games"));
    assert!(
        board.shows(("opening-theme", 0usize)),
        "{:?}",
        board.labels()
    );
    board.click(("opening-first", 0usize));
    board.after_animations();
    assert!(board.pgn().contains("d6"), "{}", board.pgn());
}

#[gpui_kit::test]
fn similar_games_open_where_they_come_closest(cx: &mut gpui_kit::TestAppContext) {
    let similar = GameDbSimilarGame {
        found: report().best.remove(0),
        percent: 84,
        ply: 3,
        fen: super::AFTER_E4.into(),
    };
    let mut board = with_databases(cx, |core| {
        core.answer::<calls::GameDbSimilar>(vec![similar])
            .answer::<calls::GameDbGame>("1. e4 c5 2. Nf3 d6 1-0".into());
    });
    board.more("Similar games");
    let label = board.label(("similar-game", 0usize)).unwrap_or_default();
    assert!(label.starts_with("84%"), "{label}");
    board.click(("similar-game", 0usize));
    board.after_animations();
    assert_eq!(board.san(), "Nf3", "three half-moves in");
}

const MOVES: (&str, usize) = ("analysis-tools", 0);
const EXPLORER: (&str, usize) = ("analysis-tools", 2);

fn no_games() -> PositionLookup {
    PositionLookup {
        saved: SavedLookup {
            kind: PositionLookupKind::Opening,
            fen: crate::game::STANDARD_FEN.into(),
            fetched_at: 0,
            total: Some(0),
            opening: None,
            category: None,
            dtz: None,
            games: None,
            moves: Vec::new(),
        },
        cached: false,
        stale: false,
        message: None,
    }
}

#[gpui_kit::test]
fn a_position_left_unanswered_is_looked_up_once_lichess_answers_again(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut board = super::open(cx);
    board
        .script
        .fail_as::<calls::PositionLookup>(ErrorKind::Offline);
    board.click(EXPLORER);
    board.click("explorer-lookup");
    let asked = board.script.count::<calls::PositionLookup>();
    board.click(MOVES);
    assert!(!board.waits_for_lichess(), "the explorer is not shown");
    board.click(EXPLORER);
    board.when_lichess_answers_again(|script| {
        script.answer::<calls::PositionLookup>(no_games());
    });
    assert_eq!(board.script.count::<calls::PositionLookup>(), asked + 1);
    assert!(!board.waits_for_lichess(), "the position was looked up");
}

#[gpui_kit::test]
fn a_lookup_refused_or_left_behind_is_not_made_again(cx: &mut gpui_kit::TestAppContext) {
    let mut board = super::open(cx);
    board.click(EXPLORER);
    for kind in [
        ErrorKind::RateLimited,
        ErrorKind::Login,
        ErrorKind::Withheld,
    ] {
        board.script.fail_as::<calls::PositionLookup>(kind);
        board.click("explorer-lookup");
        assert!(!board.waits_for_lichess(), "{kind:?}");
    }
    board
        .script
        .fail_as::<calls::PositionLookup>(ErrorKind::Offline);
    board.click("explorer-lookup");
    assert!(board.waits_for_lichess());
    board.on_page(|page, _, cx| assert!(page.play_for_test("e2e4", cx)));
    assert!(!board.waits_for_lichess(), "another position is shown");
}

#[gpui_kit::test]
fn the_cloud_is_asked_again_once_lichess_answers_again(cx: &mut gpui_kit::TestAppContext) {
    let mut board = super::open(cx);
    board.script.fail_as::<calls::CloudEval>(ErrorKind::Offline);
    board.click("engine-settings-button");
    board.click("cloud");
    board.wait(Duration::from_secs(1));
    board.press("escape");
    let asked = board.script.count::<calls::CloudEval>();
    board.when_lichess_answers_again(|script| {
        script.answer::<calls::CloudEval>(None);
    });
    board.wait(Duration::from_secs(1));
    assert_eq!(board.script.count::<calls::CloudEval>(), asked + 1);
    assert!(board.read(|page| page.cloud.error().is_none()));
}
