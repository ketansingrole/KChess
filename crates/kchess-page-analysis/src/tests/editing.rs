use super::{Board, GAME, open};
use crate::game::tree::path_of;

#[gpui_kit::test]
fn the_copies_reach_the_clipboard(cx: &mut gpui_kit::TestAppContext) {
    let mut board: Board = open(cx);
    board.load(GAME);
    board.click("analysis-forward");
    let clipboard = |board: &mut Board| {
        board.read_with(|_, cx| {
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .unwrap_or_default()
        })
    };
    board.more("Copy FEN");
    assert_eq!(clipboard(&mut board), super::AFTER_E4);
    board.more("Copy PGN");
    assert!(clipboard(&mut board).contains("Develops"));
    board.click("analysis-end");
    board.more("Copy line");
    let line = clipboard(&mut board);
    assert!(line.contains("Nc6") && !line.contains("c5"), "{line}");
}

fn path(moves: &[&str]) -> String {
    let moves: Vec<String> = moves.iter().map(|uci| (*uci).to_string()).collect();
    path_of(&moves)
}

#[gpui_kit::test]
fn the_step_buttons_walk_the_main_line(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load(GAME);
    assert_eq!(board.disabled("analysis-back"), Some(true), "at the start");
    assert_eq!(board.disabled("analysis-start"), Some(true));
    board.click("analysis-forward");
    assert_eq!(board.san(), "e4");
    board.click("analysis-end");
    assert_eq!(board.san(), "Nc6");
    assert_eq!(board.disabled("analysis-forward"), Some(true), "at the end");
    assert_eq!(board.disabled("analysis-end"), Some(true));
    board.click("analysis-back");
    assert_eq!(board.san(), "Nf3");
    board.click("analysis-start");
    assert_eq!(board.san(), "");
    board.click("analysis-flip");
    assert_eq!(
        board.read(|page| page.orientation_for_test()),
        shakmaty::Color::Black
    );
}

#[gpui_kit::test]
fn the_keys_step_through_the_tree(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load(GAME);
    board.on_page(|page, window, cx| window.focus(&page.focus, cx));
    board.press("right");
    assert_eq!(board.san(), "e4");
    board.press("right");
    board.press("left");
    board.press("shift-right");
    assert_eq!(board.san(), "c5", "into the variation");
    board.press("right");
    assert_eq!(board.san(), "Nf3", "along the variation");
    board.press("shift-left");
    assert_eq!(board.san(), "e4", "back where it branched off");
    board.press("end");
    assert_eq!(board.san(), "Nc6");
    board.press("home");
    assert_eq!(board.san(), "");
    board.press("f");
    board.press("end");
    board.press("delete");
    assert_eq!(board.san(), "Nf3", "the last move deleted");
    assert!(!board.pgn().contains("Nc6"));
}

#[gpui_kit::test]
fn a_move_or_comment_clicked_is_shown(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load(GAME);
    let sidelined = path(&["e2e4", "c7c5", "g1f3"]);
    board.click(format!("tree-{sidelined}"));
    assert_eq!(board.read(|page| page.path.clone()), sidelined);
    assert_eq!(board.san(), "Nf3");
    let commented = path(&["e2e4", "e7e5", "g1f3"]);
    board.click(format!("comment-{commented}"));
    assert_eq!(board.read(|page| page.path.clone()), commented);
    board.click(format!("tree-{}", path(&["e2e4"])));
    assert_eq!(board.san(), "e4");
}

#[gpui_kit::test]
fn the_more_menu_edits_the_tree_and_takes_edits_back(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load(GAME);
    board.click("analysis-forward");
    board.drag_square("e7", "e5", true);
    assert_eq!(board.san(), "e5", "the game's move followed");
    board.click("analysis-back");
    board.drag_square("d7", "d5", true);
    assert_eq!(board.san(), "d5", "a new variation");
    let played = board.act(|page, cx| page.play("e1e8", cx));
    assert!(!played, "an illegal move is refused");
    assert_eq!(board.san(), "d5");
    assert!(board.pgn().contains("1. e4 e5"), "{}", board.pgn());
    board.more("Make main line");
    assert!(board.pgn().contains("1. e4 d5"), "{}", board.pgn());
    board.more("Undo");
    assert!(board.pgn().contains("1. e4 e5"), "{}", board.pgn());
    board.more("Redo");
    assert!(board.pgn().contains("1. e4 d5"), "{}", board.pgn());
    board.more("Delete from here");
    assert_eq!(board.san(), "e4");
    assert!(!board.pgn().contains("d5"), "{}", board.pgn());

    board.click("undo-delete-moves");
    assert!(board.pgn().contains("d5"), "{}", board.pgn());
    board.more("New analysis");
    assert!(!board.pgn().contains("e4"), "{}", board.pgn());
    assert_eq!(board.san(), "");
}

#[gpui_kit::test]
fn a_comment_and_an_annotation_are_written_on_the_move(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load(GAME);
    board.click("analysis-forward");
    board.click("add-comment");
    assert!(board.read(|page| page.notes.editing));
    board.click_label("Comment on 1. e4");
    board.type_text("Best by test");
    assert!(
        board.pgn().contains("e4 { Best by test }"),
        "{}",
        board.pgn()
    );
    assert!(board.shows_label("Best by test"), "listed under the move");
    let at = path(&["e2e4"]);
    board.click("glyph-1");
    assert_eq!(board.read(|page| page.glyph_of(&at)), Some(1));
    assert_eq!(board.checked("glyph-1"), Some(true));

    assert_eq!(board.label("board-badge").as_deref(), Some("!"));
    board.click("glyph-3");
    assert_eq!(board.read(|page| page.glyph_of(&at)), Some(3), "replaced");
    assert_eq!(board.checked("glyph-1"), Some(false));
    assert_eq!(board.label("board-badge").as_deref(), Some("!!"));
    assert!(board.pgn().contains("e4 $3"), "{}", board.pgn());
    board.click("glyph-3");
    assert_eq!(board.read(|page| page.glyph_of(&at)), None, "taken off");
    assert!(!board.shows("board-badge"));

    for _ in 0..3 {
        board.more("Undo");
    }
    assert!(
        board.pgn().contains("e4 { Best by test }"),
        "{}",
        board.pgn()
    );
    board.more("Undo");
    assert!(!board.pgn().contains("Best by test"), "{}", board.pgn());
}

#[gpui_kit::test]
fn the_number_keys_mark_the_move_shown(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load(GAME);
    board.on_page(|page, window, cx| window.focus(&page.focus, cx));
    board.press("4");
    board.press("right");
    let at = board.read(|page| page.path.clone());
    board.press("4");
    assert_eq!(board.read(|page| page.glyph_of(&at)), Some(4));
    board.press("1");
    assert_eq!(board.read(|page| page.glyph_of(&at)), Some(1), "replaced");
    board.press("1");
    assert_eq!(board.read(|page| page.glyph_of(&at)), None, "unmarked");
}

#[gpui_kit::test]
fn promote_variation_moves_a_line_up_one_level(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load("1. e4 e5 (1... c5 2. Nf3 (2. Nc3) d6) *");
    board.on_page(|page, _, cx| {
        page.path = path(&["e2e4", "c7c5", "b1c3"]);
        cx.notify();
    });
    board.more("Promote variation");
    assert!(
        board
            .pgn()
            .contains("1. e4 e5 ( 1... c5 2. Nc3 ( 2. Nf3 d6 ) )"),
        "{}",
        board.pgn()
    );
    board.more("Promote variation");
    assert!(
        board.pgn().contains("1. e4 c5 ( 1... e5 ) 2. Nc3"),
        "{}",
        board.pgn()
    );
}

#[gpui_kit::test]
fn drawings_belong_to_the_move_they_are_drawn_on(cx: &mut gpui_kit::TestAppContext) {
    use crate::board::{BoardEvent, Drawn};
    use shakmaty::Square;
    let mut board = open(cx);
    board.load("1. e4 { Centre [%cal Gg1f3] } e5 *");
    let shown = |board: &mut Board| {
        board.read_with(|page, cx| {
            page.board
                .read(cx)
                .drawn_shapes()
                .iter()
                .map(|d| (d.from, d.to, d.brush))
                .collect::<Vec<_>>()
        })
    };
    board.act(|page, cx| page.go_to(&path(&["e2e4"]), cx));
    assert_eq!(shown(&mut board), [(Square::G1, Square::F3, "green")]);
    board.act(|page, cx| {
        let circle = Drawn {
            from: Square::D5,
            to: Square::D5,
            brush: "red",
        };
        page.board
            .update(cx, |_, cx| cx.emit(BoardEvent::Drew(vec![circle])));
    });
    assert!(
        board.pgn().contains("{ Centre [%csl Rd5] }"),
        "{}",
        board.pgn()
    );
    board.act(|page, cx| page.go_to(&path(&["e2e4", "e7e5"]), cx));
    assert_eq!(shown(&mut board), []);
    board.act(|page, cx| page.go_to(&path(&["e2e4"]), cx));
    assert_eq!(shown(&mut board), [(Square::D5, Square::D5, "red")]);
}

#[gpui_kit::test]
fn a_symbol_is_written_beside_the_mark_on_a_move(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load(GAME);
    let knight = path(&["e2e4", "e7e5", "g1f3"]);
    board.click(format!("tree-{knight}"));
    board.on_page(|page, window, cx| page.focus_notes(window, cx));
    board.click("glyph-1");
    board.click("more-symbols");
    board.click_label("±  White is better");
    assert!(board.pgn().contains("Nf3 $1 $16"), "{}", board.pgn());
    assert!(board.shows(format!("symbol-16-{knight}")));
    board.click("more-symbols");
    board.click_label("⩲  White is slightly better");
    assert!(board.pgn().contains("Nf3 $1 $14"), "{}", board.pgn());
    board.click("more-symbols");
    board.click_label("⩲  White is slightly better");
    assert!(!board.pgn().contains("$14"), "taken off: {}", board.pgn());
}
