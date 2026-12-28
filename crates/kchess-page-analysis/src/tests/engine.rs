use super::Board;
use super::open;
use super::open_board;
use kchess_contracts::CoreEvent;
use kchess_contracts::calls;
use kchess_contracts::types::AnalysisReason;
use kchess_contracts::types::AnalysisUpdate;
use kchess_contracts::types::CloudEval;
use kchess_contracts::types::CloudLine;
use kchess_contracts::types::EngineLine;
use kchess_ui_app::fixtures::engine_status;
use kchess_ui_nav::page::PageView as _;

use crate::AnalysisPage;

fn line(rank: u32, cp: f64, pv: &[&str]) -> EngineLine {
    EngineLine {
        rank,
        depth: 20.,
        cp: Some(cp),
        mate: None,
        pv: pv.iter().map(|uci| (*uci).to_string()).collect(),
    }
}

fn answer(board: &mut Board, lines: Vec<EngineLine>, done: bool, error: Option<&str>) {
    let (client, _) = board.read(|page| page.engine_search());
    let (fen, context) = board.read(|page| page.engine_target());
    let update = AnalysisUpdate {
        id: 100,
        fen,
        depth: 20.,
        nps: None,
        lines,
        done,
        context,
        client_id: client.map(|client| client as i64),
        reason: done.then_some(AnalysisReason::Completed),
        engine: "stockfish".into(),
        error: error.map(kchess_contracts::said::Said::data),
        beside: false,
    };
    board.core_event(CoreEvent::Analysis(update));
}

#[gpui_kit::test]
fn the_engines_lines_are_shown_and_played(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    let asked = board.script.calls::<calls::StartAnalysis>();
    let request = &asked.last().expect("a search")[0];
    assert_eq!(request["fen"], crate::game::STANDARD_FEN);
    assert_eq!(request["lines"], 3, "three lines unless chosen");
    answer(
        &mut board,
        vec![
            line(1, 30., &["e2e4", "e7e5", "g1f3"]),
            line(2, 20., &["d2d4", "d7d5"]),
        ],
        true,
        None,
    );
    assert_eq!(
        board.read_with(|page, cx| page.engine_status(cx)),
        "Depth 20/26"
    );
    assert!(board.shows("pv-1-1"), "the second line, to its second move");
    assert!(!board.shows("pv-1-2"));
    board.click("pv-0-1");
    assert_eq!(board.san(), "e5", "played to the move pressed");
    let asked = board.script.calls::<calls::StartAnalysis>();
    let after = &asked.last().expect("a search")[0];
    assert_eq!(after["moves"], serde_json::json!(["e2e4", "e7e5"]));
    board.click("analysis-start");
    answer(
        &mut board,
        vec![line(1, 25., &["d2d4", "d7d5"])],
        true,
        None,
    );
    board.click("pv-0-0");
    assert_eq!(board.san(), "d4", "the line's first move");
}

#[gpui_kit::test]
fn space_plays_the_best_move_but_not_the_threat(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.on_page(|page, window, cx| window.focus(&page.focus, cx));
    answer(
        &mut board,
        vec![line(1, 30., &["e2e4", "e7e5"])],
        true,
        None,
    );
    board.press("space");
    assert_eq!(board.san(), "e4");
    board.press("x");
    assert!(board.read(|page| page.threat));
    let status = board.read_with(|page, cx| page.engine_status(cx));
    assert!(status.starts_with("Threat"), "{status}");
    answer(&mut board, vec![line(1, 30., &["d2d4"])], true, None);
    board.press("space");
    assert_eq!(board.san(), "e4", "the threat's move is not played");
    board.press("x");
    assert!(!board.read(|page| page.threat));
}

#[gpui_kit::test]
fn the_engine_switch_turns_analysis_off_and_on(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    let started = board.script.count::<calls::StartAnalysis>();
    board.click("engine-on");
    assert_eq!(
        board.read_with(|page, cx| page.engine_status(cx)),
        "Engine off"
    );
    let stops = board.script.calls::<calls::StopAnalysis>();
    assert_eq!(
        stops.last().expect("a stop")[0],
        true,
        "the engine released"
    );
    let kept = board.read_with(|_, cx| crate::prefs::get(cx).analysis_engine);
    assert_eq!(kept, Some(false), "kept for next time");
    board.click("engine-on");
    assert!(board.script.count::<calls::StartAnalysis>() > started);
    assert_ne!(
        board.read_with(|page, cx| page.engine_status(cx)),
        "Engine off"
    );
}

#[gpui_kit::test]
fn leaving_the_board_stops_its_search_and_keeps_the_engine_for_the_return(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut board = open(cx);
    let started = board.script.count::<calls::StartAnalysis>();
    let page = board.page.clone();
    board.in_window(move |window, cx| AnalysisPage::hidden(&page, window, cx));
    let stops = board.script.calls::<calls::StopAnalysis>();
    assert_eq!(stops.len(), 1, "the search stopped");
    assert_ne!(stops[0][0], true, "the engine kept");
    let page = board.page.clone();
    board.in_window(move |window, cx| AnalysisPage::shown(&page, true, window, cx));
    assert!(board.script.count::<calls::StartAnalysis>() > started);
}

#[gpui_kit::test]
fn without_stockfish_the_panel_says_where_to_set_it_up(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open_board(cx, Default::default(), |script| {
        script.answer::<calls::EngineStatus>(engine_status(false));
    });
    assert_eq!(
        board.read_with(|page, cx| page.engine_status(cx)),
        "Stockfish isn't set up"
    );
    assert_eq!(board.script.count::<calls::StartAnalysis>(), 0);
    assert_eq!(board.disabled("engine-on"), Some(true));
    board.click("engine-setup-choose");
    assert!(
        board.opened().contains(&"Settings:Engine".to_string()),
        "{:?}",
        board.opened()
    );
}

#[gpui_kit::test]
fn a_failed_search_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    answer(
        &mut board,
        Vec::new(),
        true,
        Some("The engine stopped responding"),
    );
    assert_eq!(
        board.read_with(|page, cx| page.engine_status(cx)),
        "The engine stopped responding"
    );
    assert!(!board.shows("pv-0-0"), "no line");
}

#[gpui_kit::test]
fn a_finished_game_is_not_searched(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load("1. f3 e5 2. g4 Qh4# 0-1");
    let started = board.script.count::<calls::StartAnalysis>();
    board.click("analysis-end");
    assert_eq!(board.script.count::<calls::StartAnalysis>(), started);
    let status = board.read_with(|page, cx| page.engine_status(cx));
    assert!(status.contains("mate"), "{status}");
}

#[gpui_kit::test]
fn the_cloud_evaluation_is_asked_for_and_played(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    let cloud = CloudEval {
        fen: crate::game::STANDARD_FEN.into(),
        depth: 40,
        knodes: 85_400,
        lines: vec![CloudLine {
            rank: 1,
            depth: 40,
            cp: Some(25),
            mate: None,
            pv: vec!["d2d4".into(), "d7d5".into()],
        }],
    };
    board.script.answer::<calls::CloudEval>(Some(cloud));
    board.click("engine-settings-button");
    board.click("cloud");
    board.wait(std::time::Duration::from_secs(1));
    let asked = board.script.calls::<calls::CloudEval>();
    assert_eq!(asked.last().expect("asked")[0], crate::game::STANDARD_FEN);
    board.press("escape");
    assert!(board.shows_label("Play d4"), "{:?}", board.labels());
    board.click("cloud-play");

    assert_eq!(board.san(), "d4");
    assert!(!board.pgn().contains("d5"), "{}", board.pgn());

    board
        .script
        .fail::<calls::CloudEval>("Lichess could not be reached");
    board.click("analysis-back");
    board.wait(std::time::Duration::from_secs(1));
    assert_eq!(
        board
            .read(|page| page.cloud.error().map(ToString::to_string))
            .as_deref(),
        Some("Lichess could not be reached")
    );
    assert!(!board.shows("cloud-play"));
}

fn settings(board: &mut Board) {
    if !board.shows("infinite") {
        board.click("engine-settings-button");
    }
}

#[gpui_kit::test]
fn the_engine_settings_change_the_search(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    answer(
        &mut board,
        vec![line(1, 30., &["e2e4", "e7e5"])],
        false,
        None,
    );
    let arrows =
        |board: &mut Board| board.read_with(|page, cx| page.board.read(cx).state().arrows.len());
    assert_eq!(arrows(&mut board), 1, "the best move's arrow");
    board.click("engine-settings-button");
    board.click_label("Engine lines");
    board.press("down");
    board.press("enter");
    let prefs = board.read_with(|_, cx| crate::prefs::get(cx).clone());
    assert_eq!(prefs.analysis_lines, Some(4));
    let asked = board.script.calls::<calls::StartAnalysis>();
    assert_eq!(asked.last().expect("a search")[0]["lines"], 4);

    settings(&mut board);
    board.click("infinite");
    let asked = board.script.calls::<calls::StartAnalysis>();
    assert_eq!(asked.last().expect("a search")[0]["infinite"], true);
    assert_eq!(
        board.read_with(|_, cx| crate::prefs::get(cx).analysis_infinite),
        Some(true)
    );

    answer(
        &mut board,
        vec![line(1, 30., &["e2e4", "e7e5"])],
        false,
        None,
    );
    settings(&mut board);
    board.click("arrows");
    assert_eq!(arrows(&mut board), 0, "no arrows");
    assert_eq!(
        board.read_with(|_, cx| crate::prefs::get(cx).analysis_arrows),
        Some(false)
    );
}

#[gpui_kit::test]
fn a_second_engine_is_shown_beside_the_first(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    assert!(!board.shows("second-engine-status"));
    board.in_window(|_, cx| {
        crate::settings::change(cx, |settings| {
            settings.core.second_engine_path = "/engines/Berserk 13".into();
        })
    });
    board.settle();
    let asked = board.script.calls::<calls::StartAnalysis>();
    assert_eq!(asked.last().expect("a search")[0]["beside"], true);
    answer(&mut board, vec![line(1, 30., &["e2e4"])], false, None);
    let (client, _) = board.read(|page| page.engine_search());
    let (fen, context) = board.read(|page| page.engine_target());
    board.core_event(CoreEvent::Analysis(AnalysisUpdate {
        id: 100,
        fen,
        depth: 18.,
        nps: None,
        lines: vec![line(1, -40., &["d2d4", "d7d5"])],
        done: false,
        context,
        client_id: client.map(|client| client as i64),
        reason: None,
        engine: "berserk".into(),
        error: None,
        beside: true,
    }));
    assert_eq!(
        board.label("second-engine-name").as_deref(),
        Some("Berserk 13")
    );
    assert_eq!(board.label("second-engine-score").as_deref(), Some("−0.4"));
    board.click("second-pv-0-0");
    assert_eq!(board.san(), "d4", "its move is played");

    board.click("engine-settings-button");
    board.click("second-engine-choice");
    board.click_label("Off");
    let asked = board.script.calls::<calls::StartAnalysis>();
    assert_ne!(asked.last().expect("a search")[0]["beside"], true);
}

const ONE_REPLY: &str = "4k3/8/8/8/8/8/3PP2P/r3K3 w - - 0 1";

fn waiting_rows(board: &mut Board) -> usize {
    (0..5usize)
        .filter(|row| board.shows(("pv-pending", *row)))
        .count()
}

fn at_one_reply(board: &mut Board) {
    board.on_page(|page, window, cx| page.import_text(ONE_REPLY.into(), window, cx));
    board.settle();
    assert_eq!(board.read(|page| page.node().fen.clone()), ONE_REPLY);
}

#[gpui_kit::test]
fn no_more_lines_are_awaited_than_the_position_has_moves(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    assert_eq!(waiting_rows(&mut board), 3);
    at_one_reply(&mut board);
    assert_eq!(waiting_rows(&mut board), 1);
    answer(&mut board, vec![line(1, -900., &["e1f2"])], false, None);
    assert_eq!(waiting_rows(&mut board), 0, "still searching, deeper");
}

#[gpui_kit::test]
fn nothing_is_awaited_once_the_search_is_over(cx: &mut gpui_kit::TestAppContext) {
    let height = |board: &mut Board| {
        use gpui_kit::test::TestWindowExt as _;
        board.drawn(|window, _| window.find("engine-lines").bounds().size.height)
    };
    let mut board = open(cx);
    let searching = height(&mut board);
    answer(&mut board, vec![line(1, 30., &["e2e4"])], false, None);
    assert_eq!(waiting_rows(&mut board), 2);
    answer(&mut board, vec![line(1, 30., &["e2e4"])], true, None);
    assert_eq!(waiting_rows(&mut board), 0);
    assert_eq!(height(&mut board), searching);
    answer(&mut board, Vec::new(), false, Some("The engine stopped"));
    assert_eq!(waiting_rows(&mut board), 0);
    assert_eq!(height(&mut board), searching);
}

#[gpui_kit::test]
fn the_second_engine_awaits_only_lines_that_can_come(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.in_window(|_, cx| {
        crate::settings::change(cx, |settings| {
            settings.core.second_engine_path = "/engines/Berserk 13".into();
        })
    });
    board.settle();
    let awaited = |board: &mut Board| {
        let label = kchess_ui::text::board::LINE_STILL_CALCULATING.text();
        let labels = board.labels();
        labels.iter().filter(|shown| **shown == *label).count()
    };
    let best = || vec![line(1, -900., &["e1f2"])];
    assert_eq!(awaited(&mut board), 6, "three from each engine");
    at_one_reply(&mut board);
    assert_eq!(awaited(&mut board), 2, "one from each");
    answer(&mut board, best(), true, None);
    assert_eq!(awaited(&mut board), 1, "the second engine's");

    let (client, _) = board.read(|page| page.engine_search());
    let (fen, context) = board.read(|page| page.engine_target());
    board.core_event(CoreEvent::Analysis(AnalysisUpdate {
        id: 101,
        fen,
        depth: 1.,
        nps: None,
        lines: Vec::new(),
        done: true,
        context,
        client_id: client.map(|client| client as i64),
        reason: Some(AnalysisReason::Completed),
        engine: "berserk".into(),
        error: None,
        beside: true,
    }));
    assert_eq!(awaited(&mut board), 0, "nothing searches");
}
