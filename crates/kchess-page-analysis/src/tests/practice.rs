use super::Board;
use super::open_board;
use kchess_contracts::calls;
use kchess_contracts::types::BestLine;
use kchess_domain::training::guess::Eval;

fn ruy_lopez(moves: &[String]) -> String {
    ["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6", "b5a4"]
        .get(moves.len())
        .copied()
        .unwrap_or("e1g1")
        .to_string()
}

fn after_e5(cx: &mut gpui_kit::TestAppContext) -> Board {
    let mut board = open_board(cx, Default::default(), |script| {
        script.on::<calls::BestLine>(|call| {
            Ok(BestLine {
                uci: ruy_lopez(call.moves.as_slice()),
                score: Some(Eval::Cp(30)),
            })
        });
    });
    board.load("1. e4 e5 *");
    board.click("analysis-end");
    board
}

fn status(board: &mut Board) -> Option<String> {
    board.label("practice-status")
}

#[gpui_kit::test]
fn your_move_is_rated_and_the_computer_replies(cx: &mut gpui_kit::TestAppContext) {
    let mut board = after_e5(cx);
    board.more("Practice with the computer");
    assert!(board.read(|page| page.computer.is_some()));
    assert_eq!(status(&mut board).as_deref(), Some("Your move"));
    let asked = board.script.calls::<calls::BestLine>();
    assert_eq!(asked[0][0], serde_json::json!(["e2e4", "e7e5"]));

    board.drag_square("g1", "f3", true);
    assert_eq!(board.san(), "Nc6", "the computer's reply");
    assert!(board.pgn().contains("2. Nf3 Nc6"), "{}", board.pgn());
    let rated = board.label("practice-rating").unwrap_or_default();
    assert!(rated.starts_with("Nf3"), "{rated}");
    assert_eq!(status(&mut board).as_deref(), Some("Your move"));
    let (moves, _) = board
        .read(|page| page.computer_practice_for_test())
        .expect("practising");
    assert_eq!(moves.len(), 4);

    board.click("stop-computer-practice");
    assert!(board.read(|page| page.computer.is_none()));
    assert!(board.pgn().contains("Nc6"), "the moves stay");
}

#[gpui_kit::test]
fn a_move_is_taken_back_and_a_hint_given(cx: &mut gpui_kit::TestAppContext) {
    let mut board = after_e5(cx);
    board.more("Practice with the computer");
    assert_eq!(
        board.disabled("computer-practice-takeback"),
        Some(true),
        "nothing yet"
    );
    board.drag_square("g1", "f3", true);
    assert_eq!(board.san(), "Nc6");
    board.click("computer-practice-takeback");
    assert_eq!(board.san(), "e5", "back before your move");
    assert_eq!(status(&mut board).as_deref(), Some("Your move"));

    board.click("computer-practice-hint");
    let badge = board.read_with(|page, cx| {
        page.computer_shapes(cx.global::<crate::theme::Palette>().dark)
            .and_then(|(_, hint)| hint)
    });
    assert_eq!(badge, Some(shakmaty::Square::G1), "the knight to move");

    board.click("analysis-start");
    assert!(board.shows("practice-back-to-game"));
    board.click("practice-back-to-game");
    assert_eq!(board.san(), "e5");
}

#[gpui_kit::test]
fn a_failed_search_is_said(cx: &mut gpui_kit::TestAppContext) {
    let mut board = after_e5(cx);
    board.script.fail::<calls::BestLine>("The engine stopped");
    board.more("Practice with the computer");
    assert_eq!(status(&mut board).as_deref(), Some("The engine stopped"));
    assert_eq!(board.disabled("computer-practice-hint"), Some(true));
}

#[gpui_kit::test]
fn another_game_ends_practice(cx: &mut gpui_kit::TestAppContext) {
    let mut board = after_e5(cx);
    board.click("analysis-flip");
    board.more("Practice with the computer");
    assert_eq!(
        board.read(|page| page.orientation_for_test()),
        shakmaty::Color::White,
        "your side, White, at the bottom"
    );
    board.load("1. d4 *");
    assert!(board.read(|page| page.computer.is_none()));
    assert_eq!(
        board.read(|page| page.orientation_for_test()),
        shakmaty::Color::Black,
        "the side the board had"
    );
}

#[gpui_kit::test]
fn another_game_with_the_same_first_moves_ends_practice(cx: &mut gpui_kit::TestAppContext) {
    for from_the_start in [true, false] {
        let mut board = after_e5(cx);
        if from_the_start {
            board.click("analysis-start");
        }
        board.click("analysis-flip");
        board.more("Practice with the computer");
        assert!(board.read(|page| page.computer.is_some()));
        board.load("1. e4 e5 2. Bc4 *");
        assert!(board.read(|page| page.computer.is_none()));
        assert_eq!(
            board.read(|page| page.orientation_for_test()),
            shakmaty::Color::Black,
            "the side the board had"
        );
    }
}

#[gpui_kit::test]
fn a_position_opened_during_practice_keeps_its_side(cx: &mut gpui_kit::TestAppContext) {
    let mut board = after_e5(cx);
    board.click("analysis-start");
    board.more("Practice with the computer");
    let setup = kchess_domain::variant::Setup::standard_at(super::AFTER_E4);
    board.act(|page, cx| page.analyse_setup(&setup, shakmaty::Color::Black, cx));
    assert!(board.read(|page| page.computer.is_none()));
    assert_eq!(
        board.read(|page| page.orientation_for_test()),
        shakmaty::Color::Black
    );
}
