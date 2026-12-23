use std::time::Duration;

use super::{Board, open};
use kchess_contracts::CoreEvent;
use kchess_contracts::calls;
use kchess_contracts::types::{AnalysisReason, AnalysisUpdate, EngineLine};
use kchess_ui_board::live_game::Pause;

fn line(rank: u32, cp: f64, uci: &str) -> EngineLine {
    EngineLine {
        rank,
        depth: 24.,
        cp: Some(cp),
        mate: None,
        pv: vec![uci.to_string()],
    }
}

fn answer(board: &mut Board, lines: Vec<EngineLine>, reason: Option<AnalysisReason>) {
    let client = board.read(|page| page.deep_engine.started());
    let asked = board.script.calls::<calls::StartAnalysis>();
    let request = asked.last().expect("a search")[0].clone();
    let moves: Vec<String> = serde_json::from_value(request["moves"].clone()).expect("moves");
    let root = request["rootFen"].as_str().expect("a root").to_string();
    let error = (reason == Some(AnalysisReason::Failed))
        .then(|| kchess_contracts::said::Said::data("The engine stopped"));
    board.core_event(CoreEvent::Analysis(AnalysisUpdate {
        id: 100,
        fen: request["fen"].as_str().expect("a position").to_string(),
        depth: 24.,
        nps: None,
        lines,
        done: reason.is_some(),
        context: crate::game::tree::analysis_context(&root, &moves),
        client_id: client.map(|client| client as i64),
        reason,
        engine: "stockfish".into(),
        error,
        beside: false,
    }));
}

fn started(cx: &mut gpui_kit::TestAppContext) -> Board {
    let mut board = open(cx);
    board.more("Deep analysis…");
    assert_eq!(
        board.label("deep-analysis-estimate").as_deref(),
        Some("At most 11 positions in 3 min")
    );
    board.click_label("Length of the lines");
    board.press("up");
    board.press("up");
    board.press("enter");
    board.click("deep-analysis-start");
    board.after_animations();
    board
}

#[gpui_kit::test]
fn the_best_moves_of_each_position_grow_into_a_tree(cx: &mut gpui_kit::TestAppContext) {
    let mut board = started(cx);
    let asked = board.script.calls::<calls::StartAnalysis>();
    assert_eq!(asked.last().expect("a search")[0]["lines"], 2);
    assert_eq!(asked.last().expect("a search")[0]["infinite"], true);
    let both = vec![line(1, 30., "e2e4"), line(2, 25., "d2d4")];
    answer(&mut board, both, None);
    assert!(!board.pgn().contains("e4"), "its time is not up");
    board.wait(Duration::from_secs(16));
    assert!(board.pgn().contains("1. e4"), "{}", board.pgn());
    assert!(board.pgn().contains("1. d4"), "{}", board.pgn());
    let status = board.label("deep-analysis-status");
    assert!(
        status
            .as_deref()
            .is_some_and(|said| said.starts_with("1 position")),
        "{status:?}"
    );
    let done = Some(AnalysisReason::Completed);
    answer(&mut board, vec![line(1, 30., "e7e5")], done);
    answer(&mut board, vec![line(1, 25., "d7d5")], done);
    assert!(board.read(|page| page.deep.is_none()), "nothing left");
    let pgn = board.pgn();
    assert!(pgn.contains("e5") && pgn.contains("1. d4 "), "{pgn}");
    assert_eq!(board.san(), "", "the board stays where it was");
    board.more("Undo");
    assert!(!board.pgn().contains("e4"), "one step to take back");
}

#[gpui_kit::test]
fn a_live_game_pauses_it_and_stopping_keeps_what_was_found(cx: &mut gpui_kit::TestAppContext) {
    let mut board = started(cx);
    answer(
        &mut board,
        vec![line(1, 30., "e2e4")],
        Some(AnalysisReason::Completed),
    );
    let searches = board.script.count::<calls::StartAnalysis>();
    board.pause(Some(Pause::Unverified));
    assert_eq!(
        board.label("deep-analysis-status").as_deref(),
        Some("Paused")
    );
    board.wait(Duration::from_secs(60));
    assert_eq!(board.script.count::<calls::StartAnalysis>(), searches);
    board.pause(None);
    assert_eq!(board.script.count::<calls::StartAnalysis>(), searches + 1);
    board.click("deep-analysis-stop");
    assert!(board.read(|page| page.deep.is_none()));
    assert!(board.pgn().contains("1. e4"), "{}", board.pgn());
}

#[gpui_kit::test]
fn an_interrupted_search_is_asked_again_and_a_failed_one_ends_it(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut board = started(cx);
    let searches = board.script.count::<calls::StartAnalysis>();
    answer(&mut board, Vec::new(), Some(AnalysisReason::Interrupted));
    assert_eq!(board.script.count::<calls::StartAnalysis>(), searches);
    board.wait(Duration::from_secs(4));
    assert_eq!(board.script.count::<calls::StartAnalysis>(), searches + 1);
    let before = super::opens::notifications(&mut board);
    answer(&mut board, Vec::new(), Some(AnalysisReason::Failed));
    assert!(board.read(|page| page.deep.is_none()));
    assert_eq!(super::opens::notifications(&mut board), before + 1);
    let said = board.read_with(|_, cx| kchess_ui::notice::spoken(cx));
    assert!(said.contains("The engine stopped"), "{said}");
}
