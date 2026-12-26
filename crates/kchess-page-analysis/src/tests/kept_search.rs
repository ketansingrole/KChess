use super::Board;
use super::open;
use kchess_contracts::CoreEvent;
use kchess_contracts::calls;
use kchess_contracts::types::AnalysisReason;
use kchess_contracts::types::AnalysisUpdate;
use kchess_contracts::types::EngineLine;

fn report(board: &mut Board, client: Option<u64>, reason: Option<AnalysisReason>) {
    let (fen, context) = board.read(|page| page.engine_target());
    let failed = reason == Some(AnalysisReason::Failed);
    let update = AnalysisUpdate {
        id: 100,
        fen,
        depth: 24.,
        nps: None,
        lines: ["d2d4", "f1b5", "f1c4"]
            .into_iter()
            .zip(1..)
            .map(|(uci, rank)| EngineLine {
                rank,
                depth: 24.,
                cp: Some(30.),
                mate: None,
                pv: vec![uci.into()],
            })
            .collect(),
        done: reason.is_some(),
        context,
        client_id: client.map(|client| client as i64),
        reason,
        engine: "stockfish".into(),
        error: failed.then(|| kchess_contracts::said::Said::data("The engine stopped")),
        beside: false,
    };
    board.core_event(CoreEvent::Analysis(update));
}

fn searching(cx: &mut gpui_kit::TestAppContext) -> (Board, Option<u64>) {
    let mut board = open(cx);
    board.load("1. e4 e5 2. Nf3 Nc6 *");
    board.act(|page, cx| page.go_to_end(cx));
    board.settle();
    let (client, _) = board.read(|page| page.engine_search());
    report(&mut board, client, None);
    (board, client)
}

fn write_note(board: &mut Board, text: &str) {
    let text = text.to_string();
    board.on_page(move |page, window, cx| {
        page.notes
            .field
            .update(cx, |field, cx| field.set_value(text, window, cx));
        page.write_comment(cx);
    });
    board.settle();
}

#[gpui_kit::test]
fn annotating_a_position_keeps_its_search_running(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, client) = searching(cx);
    let started = board.script.count::<calls::StartAnalysis>();
    let stopped = board.script.count::<calls::StopAnalysis>();
    let note = "White attacks e5 here";
    for end in 1..=note.len() {
        write_note(&mut board, &note[..end]);
    }
    board.act(|page, cx| {
        let drawn = |to| crate::board::Drawn {
            from: shakmaty::Square::F3,
            to,
            brush: "green",
        };
        page.save_drawn(&[drawn(shakmaty::Square::E5)], cx);
        page.save_drawn(
            &[drawn(shakmaty::Square::E5), drawn(shakmaty::Square::G5)],
            cx,
        );
        let path = page.path.clone();
        page.toggle_glyph(&path, 1, cx);
        page.toggle_symbol(&path, 14, cx);
        page.set_header("White", "Cleo", cx);
    });
    board.on_page(|page, window, cx| page.undo(window, cx));
    board.settle();
    assert!(board.pgn().contains(note), "{}", board.pgn());
    assert_eq!(board.script.count::<calls::StartAnalysis>(), started);
    assert_eq!(board.script.count::<calls::StopAnalysis>(), stopped);
    assert_eq!(board.read(|page| page.engine_search()), (client, true));
    assert_eq!(
        board.read_with(|page, cx| page.engine_status(cx)),
        "Depth 24/26…",
        "what it found is still shown"
    );
    report(&mut board, client, Some(AnalysisReason::Completed));
    write_note(&mut board, "Finished");
    assert_eq!(
        board.script.count::<calls::StartAnalysis>(),
        started,
        "a finished search is not made again"
    );
}

#[gpui_kit::test]
fn a_search_that_ended_early_starts_again_while_annotating(cx: &mut gpui_kit::TestAppContext) {
    for reason in [AnalysisReason::Failed, AnalysisReason::Interrupted] {
        let (mut board, client) = searching(cx);
        let started = board.script.count::<calls::StartAnalysis>();
        write_note(&mut board, "W");
        report(&mut board, client, Some(reason));
        write_note(&mut board, "Wh");
        assert_eq!(board.script.count::<calls::StartAnalysis>(), started + 1);
        write_note(&mut board, "Whi");
        assert_eq!(
            board.script.count::<calls::StartAnalysis>(),
            started + 1,
            "the new search is kept"
        );
    }
}

#[gpui_kit::test]
fn what_changes_the_search_still_starts_a_new_one(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, _) = searching(cx);
    let mut started = board.script.count::<calls::StartAnalysis>();
    let mut again = |board: &mut Board, times: usize, why: &str| {
        board.settle();
        started += times;
        assert_eq!(
            board.script.count::<calls::StartAnalysis>(),
            started,
            "{why}"
        );
    };
    board.act(|page, cx| page.back(cx));
    again(&mut board, 1, "another position");
    board.act(|page, cx| page.forward(cx));
    again(&mut board, 1, "the position before");
    board.act(|page, cx| {
        page.back(cx);
        page.forward(cx);
    });
    again(&mut board, 1, "away and back at once");
    board.act(|page, cx| {
        page.toggle_engine(cx);
        page.toggle_engine(cx);
    });
    again(&mut board, 1, "the engine switched off and on");
    board.on_page(|page, window, cx| page.set_lines(5, window, cx));
    again(&mut board, 1, "another number of lines");
    board.in_window(|_, cx| {
        crate::settings::change(cx, |settings| {
            settings.core.engine_path = "/engines/other".into();
        })
    });
    again(&mut board, 1, "another engine in Settings");
    board.pause(Some(kchess_ui_board::live_game::Pause::LiveGame));
    again(&mut board, 0, "help held back");
    board.pause(None);
    again(&mut board, 1, "help lent again");
    let game = board.pgn();
    board.load(&game);
    again(&mut board, 1, "another game");
}
