use super::AFTER_E4;
use kchess_contracts::calls;
use kchess_contracts::types::ChapterInput;
use kchess_contracts::types::MistakeGame;
use kchess_contracts::types::{
    AnalysisSession, Library, SessionDocument, Study, StudyChapter, StudyCommandResult,
};
use kchess_domain::variant::Setup;
use kchess_domain::variant::Variant;
use kchess_ui_board::analysis::{Open, Opening};

use super::{Board, GAME, open, open_board};
fn send(board: &mut Board, open: Open) {
    board.in_window(move |window, cx| kchess_ui_board::analysis::open(open, window, cx));
    board.after_animations();
}

fn pgn(text: &str) -> Open {
    Open::Pgn {
        pgn: text.into(),
        opening: Opening::default(),
        unreadable: true,
    }
}
#[gpui_kit::test]
fn a_game_sent_replaces_unsaved_moves_only_once_allowed(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    send(&mut board, pgn(GAME));
    assert!(board.pgn().contains("Develops"));
    assert_eq!(board.opened(), ["Analysis"]);
    board.drag_square("d2", "d4", true);
    send(&mut board, pgn("1. c4 *"));
    assert!(board.dialog_open(), "asked first");
    board.press("escape");
    board.after_animations();
    assert!(!board.pgn().contains("c4"), "kept: {}", board.pgn());
    send(&mut board, pgn("1. c4 *"));
    board.click("replace-analysis-discard");
    board.after_animations();
    assert!(board.pgn().contains("1. c4"), "{}", board.pgn());
}
#[gpui_kit::test]
fn a_study_line_and_a_new_study_open(cx: &mut gpui_kit::TestAppContext) {
    let study = Study {
        id: "s".into(),
        name: "Openings".into(),
        pgn: String::new(),
        chapters: vec![StudyChapter {
            id: "c".into(),
            name: "Italian".into(),
            pgn: "1. e4 e5 *".into(),
        }],
        updated_at: 0.into(),
        cloud: None,
    };
    let library = Library {
        studies: vec![study.clone()],
        ..Library::default()
    };
    let mut board = open_board(cx, library, move |script| {
        script.on::<calls::StudyCommand>(move |call| {
            let mut made = study.clone();
            made.id = "new".into();
            if let kchess_contracts::types::StudyCommandFields::Save { name, .. } =
                call.command.into_inner()
            {
                made.name = name;
            }
            Ok(StudyCommandResult {
                id: Some("new".into()),
                conflict: None,
                removed: None,
                studies: vec![study.clone(), made],
                order: None,
            })
        });
    });
    send(
        &mut board,
        Open::StudyLine {
            study: "s".into(),
            chapter: "c".into(),
            moves: vec!["e2e4".into(), "e7e5".into(), "g1f3".into()],
        },
    );
    assert_eq!(board.read(|page| page.study_id().to_string()), "s");
    assert_eq!(board.san(), "Nf3", "the line, its last move added");
    send(&mut board, Open::NewStudy("Endgames".into()));
    assert_eq!(board.read(|page| page.study_id().to_string()), "new");
    assert_eq!(board.san(), "");
    let saved = board.script.calls::<calls::StudyCommand>();
    assert!(
        saved.iter().any(|call| call[0]["name"] == "Endgames"),
        "{saved:?}"
    );
}
#[gpui_kit::test]
fn the_board_reopens_as_it_was_left(cx: &mut gpui_kit::TestAppContext) {
    let board = open_board(cx, Default::default(), |script| {
        script.answer::<calls::Session>(Some(SessionDocument::Analysis(AnalysisSession {
            pgn: GAME.into(),
            path: "e2e4 e7e5".into(),
            orientation: shakmaty::Color::Black,
            study: String::new(),
            chapter: String::new(),
        })));
    });
    let mut board = board;
    board.settle();
    assert!(board.pgn().contains("Develops"));
    assert_eq!(board.san(), "e5");
    assert_eq!(
        board.read(|page| page.orientation_for_test()),
        shakmaty::Color::Black
    );
}

fn replace(board: &mut Board, open: Open) {
    send(board, open);
    if board.dialog_open() {
        board.click("replace-analysis-discard");
        board.after_animations();
    }
}

pub(super) fn notifications(board: &mut Board) -> usize {
    use gpui_kit::component::WindowExt as _;
    board.drawn(|window, cx| window.notifications(cx).len())
}

#[gpui_kit::test]
fn an_unreadable_game_is_said_so(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    send(&mut board, pgn(GAME));
    let before = notifications(&mut board);
    replace(&mut board, pgn("1. e4 e5 2. Ke3 *"));
    assert_eq!(notifications(&mut board), before + 1);
    assert!(board.pgn().contains("Develops"));
}

#[gpui_kit::test]
fn a_line_or_a_position_opens(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    send(&mut board, Open::Line(vec!["d2d4".into(), "d7d5".into()]));
    assert_eq!(board.san(), "d5");
    replace(
        &mut board,
        Open::Setup {
            setup: Setup {
                variant: Variant::Standard,
                fen: AFTER_E4.into(),
            },
            orientation: shakmaty::Color::Black,
        },
    );
    assert_eq!(board.fen(), AFTER_E4);
    assert_eq!(
        board.read(|page| page.orientation_for_test()),
        shakmaty::Color::Black
    );
    replace(&mut board, Open::Position(None));
    assert_eq!(board.fen(), crate::game::STANDARD_FEN);
    replace(&mut board, Open::Import(AFTER_E4.into()));
    assert_eq!(board.fen(), AFTER_E4, "imported as pasted");
}

#[gpui_kit::test]
fn a_lichess_game_is_fetched_and_opened(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.script.answer::<calls::ExportGame>(GAME.into());
    send(
        &mut board,
        Open::Exported {
            id: "abcdefgh".into(),
            white: "Ann".into(),
            black: "Bob".into(),
            orientation: shakmaty::Color::Black,
        },
    );
    assert!(board.pgn().contains("Develops"));
    assert_eq!(
        board.read(|page| page.player_name(shakmaty::Color::White)),
        "Ann"
    );
    assert_eq!(
        board.read(|page| page.orientation_for_test()),
        shakmaty::Color::Black
    );

    board
        .script
        .fail::<calls::ExportGame>("Lichess could not be reached");
    let before = notifications(&mut board);
    let link = kchess_domain::links::game_link("https://lichess.org/ijklmnop").expect("a link");
    board.in_window(move |window, cx| crate::open_linked(&link, window, cx));
    board.after_animations();
    assert_eq!(notifications(&mut board), before + 1);
    assert!(board.pgn().contains("Develops"), "the board keeps its game");
}

#[gpui_kit::test]
fn a_lichess_chapter_opens(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board
        .script
        .answer::<calls::LichessStudyChapter>(ChapterInput {
            name: "Najdorf".into(),
            pgn: "1. e4 c5 2. Nf3 d6 *".into(),
        });
    board.in_window(|window, cx| crate::open_study("abcdefgh", "", window, cx));
    board.after_animations();
    assert!(board.pgn().contains("d6"), "{}", board.pgn());
}

#[gpui_kit::test]
fn a_reviewed_game_opens_to_practise(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    let moves: Vec<String> = ["e2e4", "e7e5", "g1f3", "b8c6"].map(String::from).to_vec();
    let key = kchess_domain::records::review::review_key(crate::game::STANDARD_FEN, &moves, None);
    let item = kchess_contracts::types::Drill {
        id: format!("{key}:2"),
        fen: "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2".into(),
        solution: vec!["f1c4".into()],
        judgment: "mistake".into(),
        due_at: 0.into(),
        streak: 0.into(),
        attempts: 0.into(),
        variant: None,
        tactic: None,
    };
    let game = MistakeGame {
        key,
        fen: crate::game::STANDARD_FEN.into(),
        moves,
        white: Some("Ann".into()),
        black: Some("Bob".into()),
        player: Some(shakmaty::Color::White),
        game_id: None,
        account: None,
        played_at: 0.,
    };
    send(
        &mut board,
        Open::Practise {
            game,
            items: vec![item],
        },
    );
    assert!(board.read(|page| page.practice.is_some()));
    assert_eq!(board.san(), "e5", "at the position before the mistake");
    assert!(board.shows("practice-hint"));
}

#[gpui_kit::test]
fn a_reviewed_crazyhouse_game_opens_to_practise(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    let start = kchess_domain::rules::make_fen(&kchess_domain::rules::default_position(
        shakmaty::variant::Variant::Crazyhouse,
    ));
    let moves: Vec<String> = ["e2e4", "d7d5", "e4d5", "d8d5", "P@e4", "d5e4"]
        .map(String::from)
        .to_vec();
    let variant = Some(Variant::Crazyhouse);
    let key = kchess_domain::records::review::review_key(&start, &moves, variant);
    let positions = kchess_domain::replay::replay_positions_in(Variant::Crazyhouse, &start, &moves);
    let item = kchess_contracts::types::Drill {
        id: format!("{key}:4"),
        fen: positions[4].fen.clone(),
        solution: vec!["b1c3".into()],
        judgment: "mistake".into(),
        due_at: 0.into(),
        streak: 0.into(),
        attempts: 0.into(),
        variant,
        tactic: None,
    };
    let game = MistakeGame {
        key,
        fen: start,
        moves: moves.clone(),
        white: None,
        black: None,
        player: Some(shakmaty::Color::White),
        game_id: None,
        account: None,
        played_at: 0.,
    };
    send(
        &mut board,
        Open::Practise {
            game,
            items: vec![item],
        },
    );
    assert_eq!(board.read(|page| page.mainline()), moves);
    assert!(board.read(|page| page.practice.is_some()));
    assert_eq!(board.san(), "Qxd5", "at the position before the mistake");
}
