use super::{Board, GAME, open};
use crate::game::tree::path_of;
use kchess_contracts::calls;

fn ask(board: &mut Board, moves: &[&str], question: &str, hint: &str) {
    let moves: Vec<String> = moves.iter().map(|uci| (*uci).to_string()).collect();
    let path = path_of(&moves);
    board.on_page(move |page, window, cx| page.open_question(&path, window, cx));
    board.after_animations();
    board.click_label("Question");
    board.type_text(question);
    board.click_label("First hint");
    board.type_text(hint);
    board.click("question-save");
    board.after_animations();
}

fn asked(cx: &mut gpui_kit::TestAppContext) -> Board {
    let mut board = open(cx);
    board.load(GAME);
    ask(
        &mut board,
        &["e2e4", "e7e5"],
        "How does Black answer?",
        "The centre",
    );
    ask(&mut board, &["e2e4", "e7e5", "g1f3"], "", "");
    board
}

#[gpui_kit::test]
fn a_question_is_written_into_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut board = asked(cx);
    let pgn = board.pgn();
    assert!(
        pgn.contains(r#"[%tqu "En","How does Black answer?","The centre","","e7e5","",10]"#),
        "{pgn}"
    );
    assert!(board.shows("question-e2e4"), "marked on the move before it");
    let comment = board.read(|page| {
        page.root
            .node_at("e2e4")
            .comments
            .iter()
            .flatten()
            .map(|comment| kchess_domain::trainer::analysis_tree::comment_text(comment))
            .collect::<String>()
    });
    assert_eq!(comment, "", "the command is not read as a comment");

    board.on_page(|page, window, cx| page.open_question("e2e4 e7e5", window, cx));
    board.after_animations();
    board.click("question-remove");
    board.after_animations();
    assert!(!board.pgn().contains("How does Black"), "{}", board.pgn());
}

#[gpui_kit::test]
fn the_questions_are_answered_on_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut board = asked(cx);
    board.click("analysis-start");
    let searches = board.script.count::<calls::StartAnalysis>();
    board.more("Answer the questions");
    assert_eq!(board.san(), "e4", "the position the question is about");
    assert_eq!(
        board.label("quiz-question").as_deref(),
        Some("How does Black answer?")
    );
    assert!(!board.shows("analysis-sheet"), "the moves are hidden");
    assert_eq!(
        board.script.count::<calls::StartAnalysis>(),
        searches,
        "the engine does not tell"
    );
    let side = board.read(|page| page.orientation_for_test());
    assert_eq!(side, shakmaty::Color::Black);

    board.click("quiz-hint");
    assert_eq!(
        board.label(("quiz-hint-shown", 0usize)).as_deref(),
        Some("The centre")
    );
    board.drag_square("d7", "d5", false);
    assert_eq!(board.san(), "e4", "taken back");
    board.drag_square("e7", "e5", false);
    assert_eq!(board.san(), "e5");
    assert!(board.shows("analysis-sheet"), "shown again");

    board.click("quiz-next");
    assert_eq!(
        board.label("quiz-question").as_deref(),
        Some("Find the move")
    );
    board.click("quiz-solution");
    assert_eq!(board.san(), "Nf3");
    board.click("quiz-next");
    assert_eq!(
        board.label("quiz-points").as_deref(),
        Some("2 of 20 points"),
        "a hint and a wrong move each halve them"
    );
    board.click("quiz-done");
    assert!(board.read(|page| page.quiz.is_none()));
    assert!(!board.pgn().contains("d5"), "{}", board.pgn());
    let side = board.read(|page| page.orientation_for_test());
    assert_eq!(side, shakmaty::Color::White, "turned back");
}
