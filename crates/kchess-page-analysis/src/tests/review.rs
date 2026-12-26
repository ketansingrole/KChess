use super::Board;
use super::open_board;
use super::review_of;
use crate::game::STANDARD_FEN;
use kchess_contracts::calls;
use kchess_contracts::types::Drill;
use kchess_contracts::types::MistakesAdded;

const PLAYED: &str = "1. e4 e5 2. Nf3 Nc6 *";

fn key() -> String {
    kchess_domain::records::review::review_key(
        STANDARD_FEN,
        &["e2e4", "e7e5", "g1f3", "b8c6"],
        None,
    )
}

fn reviewed(cx: &mut gpui_kit::TestAppContext) -> Board {
    let mut board = open_board(cx, Default::default(), |script| {
        script.answer::<calls::ReviewGet>(Some(review_of(key())));
    });
    board.load(PLAYED);
    show_review(&mut board);
    board
}

fn show_review(board: &mut Board) {
    board.in_window(|_, cx| {
        crate::prefs::set(
            cx,
            kchess_ui_nav::page::ViewPreference::AnalysisTool(Some(
                kchess_contracts::types::AnalysisTool::Review,
            )),
        )
    });
}

fn blunder() -> Drill {
    Drill {
        id: format!("{}:2", key()),
        fen: "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2".into(),
        solution: vec!["f1c4".into()],
        judgment: "blunder".into(),
        due_at: 0.into(),
        streak: 0.into(),
        attempts: 0.into(),
        variant: None,
        tactic: None,
    }
}

#[gpui_kit::test]
fn a_stored_review_is_shown_and_its_counts_go_to_the_moves(cx: &mut gpui_kit::TestAppContext) {
    let mut board = reviewed(cx);
    assert!(board.read_with(|page, cx| page.finished_review(cx).is_some()));
    let asked = board.script.calls::<calls::ReviewGet>();
    assert_eq!(
        asked.last().expect("looked up")[1],
        serde_json::json!(["e2e4", "e7e5", "g1f3", "b8c6"])
    );
    let labels = board.labels();
    assert!(
        labels.iter().any(|label| label == "Next Blunders: 1"),
        "{labels:?}"
    );
    assert!(!board.shows("review-start"), "nothing more to review");
    board.click("count-blunder-White");
    assert_eq!(board.san(), "Nf3", "White's blunder");

    board.click("count-blunder-Black");
    assert_eq!(board.san(), "Nf3");
}

#[gpui_kit::test]
fn the_chart_takes_the_board_to_a_move(cx: &mut gpui_kit::TestAppContext) {
    let mut board = reviewed(cx);
    board.click_label("Evaluation chart");
    assert_eq!(board.san(), "e5");
}

#[gpui_kit::test]
fn a_review_is_asked_for_and_stopped(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open_board(cx, Default::default(), |script| {
        script
            .answer::<calls::ReviewRequest>(None)
            .answer::<calls::ReviewCancel>(());
    });
    board.load(PLAYED);
    show_review(&mut board);
    assert_eq!(board.label("review-start").as_deref(), Some("Review game"));
    board.click("review-start");
    let asked = board.script.calls::<calls::ReviewRequest>();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0][0]["fen"], STANDARD_FEN);
    assert!(board.shows("review-stop"), "waiting for another review");
    assert!(!board.shows("review-start"));
    board.click("review-stop");
    let cancelled = board.script.calls::<calls::ReviewCancel>();
    assert_eq!(cancelled, [vec![serde_json::json!(key())]]);
    assert!(board.shows("review-start"), "it can be asked for again");
}

#[gpui_kit::test]
fn the_review_waits_for_moves_and_for_engine_help(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_board::live_game::Pause;
    let mut board = open_board(cx, Default::default(), |_| {});
    show_review(&mut board);
    assert!(!board.shows("review-start"), "nothing to review");
    board.load(PLAYED);
    assert!(board.shows("review-start"));
    board.pause(Some(Pause::LiveGame));
    assert!(!board.shows("review-start"), "held back");
    assert!(!board.shows("assistance-check-again"));
    board.pause(Some(Pause::Unverified));
    assert!(board.shows("assistance-check-again"));
    board.pause(None);
    assert!(board.shows("review-start"));
}

#[gpui_kit::test]
fn a_reviews_mistakes_are_practised(cx: &mut gpui_kit::TestAppContext) {
    let mut board = reviewed(cx);
    board
        .script
        .answer::<calls::AddMistakes>(MistakesAdded {
            added: 1,
            items: vec![blunder()],
        })
        .answer::<calls::AnswerMistake>(vec![blunder()]);
    board.click("practice-review-mistakes");
    let added = board.script.calls::<calls::AddMistakes>();
    assert_eq!(added.len(), 1, "only White made mistakes: {added:?}");
    assert_eq!(added[0][0], serde_json::json!(key()));
    assert!(board.read(|page| page.practice.is_some()));
    assert_eq!(board.san(), "e5", "the position before the blunder");
    assert!(board.shows("practice-hint"));

    let squares = |board: &mut Board| {
        shakmaty::Square::ALL.map(|square| board.label(("square", usize::from(square))))
    };
    let before = squares(&mut board);
    assert_eq!(
        before[usize::from(shakmaty::Square::D2)].as_deref(),
        Some("d2, white pawn")
    );
    board.drag_square("d2", "d4", true);
    assert_eq!(board.san(), "e5", "a wrong move goes back off the board");
    assert_eq!(
        squares(&mut board),
        before,
        "the piece is back on its square"
    );
    assert!(board.read(|page| {
        page.practice
            .as_ref()
            .is_some_and(|p| p.status == crate::practice::Status::Wrong)
    }));

    board.click("practice-hint");
    let hint = board.read(|page| page.practice_shapes().and_then(|shapes| shapes.hint));
    assert_eq!(hint, Some(shakmaty::Square::F1), "the piece to move");

    board.click("practice-solution");
    assert_eq!(board.san(), "Bc4", "the best move played");
    let answered = board.script.calls::<calls::AnswerMistake>();
    assert_eq!(answered.last().expect("answered")[1], false, "not found");
    assert_eq!(board.label("practice-next").as_deref(), Some("Finish"));
    board.click("practice-next");
    assert!(board.shows("practice-again"));

    board.click("practice-again");
    assert_eq!(board.san(), "e5", "back at the first position");
    board.drag_square("f1", "c4", true);
    assert_eq!(board.san(), "Bc4");
    let answered = board.script.calls::<calls::AnswerMistake>();
    assert_eq!(answered.last().expect("answered")[1], true, "found unaided");
    board.click("practice-next");
    board.click("practice-done");
    assert!(board.read(|page| page.practice.is_none()));
}

#[gpui_kit::test]
fn a_review_with_nothing_to_practise_says_so(cx: &mut gpui_kit::TestAppContext) {
    let mut board = reviewed(cx);
    board.script.answer::<calls::AddMistakes>(MistakesAdded {
        added: 0,
        items: Vec::new(),
    });
    board.click("practice-review-mistakes");
    assert!(board.read(|page| page.practice.is_none()));
    assert_eq!(
        board
            .read(|page| page
                .review
                .practice_feedback
                .as_ref()
                .map(kchess_ui::text::said))
            .as_deref(),
        Some("No verified mistakes to practice")
    );
}

#[gpui_kit::test]
fn practice_is_skipped_and_stopped(cx: &mut gpui_kit::TestAppContext) {
    let mut board = reviewed(cx);
    board.script.answer::<calls::AddMistakes>(MistakesAdded {
        added: 1,
        items: vec![blunder()],
    });
    board.click("practice-review-mistakes");

    board.click("analysis-start");
    assert!(board.shows("practice-back"));
    board.click("practice-back");
    assert_eq!(board.san(), "e5");
    board.click("practice-skip");
    assert!(board.shows("practice-again"), "the only position skipped");
    board.click("stop-practice");
    assert!(board.read(|page| page.practice.is_none()));
}

fn practising(cx: &mut gpui_kit::TestAppContext) -> Board {
    let mut board = reviewed(cx);
    board.script.answer::<calls::AddMistakes>(MistakesAdded {
        added: 1,
        items: vec![blunder()],
    });
    board.click("practice-review-mistakes");
    assert!(board.read(|page| page.practice.is_some()));
    board.script.answer::<calls::ReviewGet>(None);
    board
}

#[gpui_kit::test]
fn practice_stops_when_its_position_is_deleted(cx: &mut gpui_kit::TestAppContext) {
    let mut board = practising(cx);
    board.press("delete");
    assert!(board.read(|page| page.practice.is_none()));
}

#[gpui_kit::test]
fn practice_stops_when_another_game_is_loaded(cx: &mut gpui_kit::TestAppContext) {
    let mut board = practising(cx);
    board.load("1. d4 d5 2. c4 e6 3. Nc3 Nf6 *");
    assert!(board.read(|page| page.practice.is_none()));
}

fn chance(uci: &str, san: &str, share: f64) -> kchess_contracts::types::HumanChance {
    kchess_contracts::types::HumanChance {
        uci: uci.into(),
        san: san.into(),
        share,
    }
}

fn reviewed_with_people(
    cx: &mut gpui_kit::TestAppContext,
    pgn: &str,
    chances: Option<Vec<kchess_contracts::types::HumanChance>>,
) -> Board {
    let mut review = review_of(key());
    if let Some(eval) = review.evals[2].as_mut() {
        eval.best = Some("f1c4".into());
    }
    let mut board = open_board(cx, Default::default(), move |script| {
        script
            .answer::<calls::ReviewGet>(Some(review))
            .answer::<calls::HumanChances>(chances);
    });
    board.load(pgn);
    show_review(&mut board);
    board.click("count-blunder-White");
    board
}

const RATED: &str = "[WhiteElo \"1480\"]\n[BlackElo \"1500\"]\n\n1. e4 e5 2. Nf3 Nc6 *";

#[gpui_kit::test]
fn a_mistake_says_how_many_players_of_that_rating_find_the_move(cx: &mut gpui_kit::TestAppContext) {
    let board = &mut reviewed_with_people(
        cx,
        RATED,
        Some(vec![
            chance("g1f3", "Nf3", 0.714),
            chance("f1c4", "Bc4", 0.002),
        ]),
    );
    assert_eq!(
        board.label("review-people").as_deref(),
        Some("Players rated 1480: <1% find Bc4, 71% play Nf3")
    );
    let asked = board.script.calls::<calls::HumanChances>();
    assert_eq!(asked.len(), 1, "asked once for the move: {asked:?}");
    assert_eq!(asked[0][1], serde_json::json!(1480));
    board.pause(Some(kchess_ui_board::live_game::Pause::LiveGame));
    assert!(!board.shows("review-people"), "no help during a live game");
}

#[gpui_kit::test]
fn a_mistake_says_nothing_of_people_without_the_model_or_a_rating(
    cx: &mut gpui_kit::TestAppContext,
) {
    let board = &mut reviewed_with_people(cx, RATED, None);
    assert_eq!(board.san(), "Nf3");
    assert_eq!(board.script.count::<calls::HumanChances>(), 1);
    assert!(!board.shows("review-people"));
}

#[gpui_kit::test]
fn an_unrated_game_asks_nothing_of_people(cx: &mut gpui_kit::TestAppContext) {
    let board = &mut reviewed_with_people(cx, PLAYED, Some(vec![]));
    assert_eq!(board.san(), "Nf3");
    assert_eq!(board.script.count::<calls::HumanChances>(), 0);
}
