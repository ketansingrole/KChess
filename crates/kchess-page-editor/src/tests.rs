use gpui_kit::KeyBinding;
use gpui_kit::component::input::{Redo, Undo};
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::test::TestWindowExt as _;
use kchess_domain::variant::{Setup, Variant};
use kchess_ui_board::testing::{Opened, PageWindow, RecordingBoard, Started};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use shakmaty::{Color, Square};

use super::{Action, EditorPage};

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const EMPTY_FEN: &str = "8/8/8/8/8/8/8/8 w - - 0 1";

struct Editor {
    driver: PageWindow<EditorPage>,
    board: RecordingBoard,
}

impl std::ops::Deref for Editor {
    type Target = PageWindow<EditorPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Editor {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn open(cx: &mut gpui_kit::TestAppContext) -> Editor {
    let (mut app, script) = Started::scripted(cx);
    let board = app.with_window(|_, cx| {
        let board = RecordingBoard::install(cx);
        let bind = |keys: &str, action: Box<dyn gpui_kit::Action>, cx: &gpui_kit::App| {
            KeyBinding::load(keys, action, None, false, None, cx).expect("a binding")
        };
        let bindings = [
            bind("secondary-z", Box::new(Undo), cx),
            bind("shift-secondary-z", Box::new(Redo), cx),
        ];
        cx.bind_keys(bindings);
        board
    });
    let size = gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1100.));
    let driver = PageWindow::open(app, script, size, EditorPage::new);
    let mut editor = Editor { driver, board };
    editor.wait_for_fen(START_FEN);
    editor
}

impl Editor {
    fn status(&mut self) -> Option<String> {
        self.label("status-banner")
    }

    fn wait_for_fen(&mut self, expected: &str) {
        let shown = self.drawn(|window, _| {
            window
                .try_find_by_label("FEN")
                .and_then(|fen| fen.value().map(str::to_string))
        });
        assert_eq!(shown.as_deref(), Some(expected));
        assert_eq!(self.read(|page| page.fen()), expected);
    }

    fn type_fen(&mut self, fen: &str) {
        self.click_label("FEN");
        self.press("secondary-a");
        self.type_text(fen);
        self.press("enter");
    }

    fn set_board(&mut self, name: &str) {
        self.click_label("Set the board");
        self.type_text(name);
        self.press("enter");
    }

    fn act(&mut self, action: Action) {
        self.on_page(|page, window, cx| page.act(action, window, cx));
    }
}

const ALL_ACTIONS: [Action; 7] = [
    Action::StartPosition,
    Action::ClearBoard,
    Action::Flip,
    Action::CopyFen,
    Action::Analyse,
    Action::PlayStockfish,
    Action::PlayFriend,
];

#[gpui_kit::test]
fn a_typed_fen_sets_the_board_and_the_fen_is_copied(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.type_fen("bad-fen");
    assert_eq!(
        editor
            .read(|page| page.fen_error.as_ref().map(kchess_ui::text::said))
            .as_deref(),
        Some("That is not a valid FEN")
    );
    assert_eq!(editor.read(|page| page.fen()), START_FEN);
    assert_eq!(editor.status(), None, "a legal position has no banner");

    let ending = "4k3/8/8/8/8/8/4P3/4K3 b - - 0 1";
    editor.type_fen(ending);
    editor.wait_for_fen(ending);
    assert_eq!(editor.read(|page| page.fen_error.clone()), None);
    assert_eq!(editor.selected(("editor-turn", 1usize)), Some(true));

    editor.click("copy-fen");
    let copied = editor
        .app
        .cx()
        .read_from_clipboard()
        .and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(ending));
}

#[gpui_kit::test]
fn an_illegal_position_is_refused(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    let crowded = "rnbqkbnr/pppppppp/8/8/3q4/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    editor.type_fen(crowded);
    editor.wait_for_fen(crowded);
    assert_eq!(editor.status().as_deref(), Some("Not a legal position yet"));
    for action in ["analyse-position", "play-stockfish", "play-friend"] {
        assert!(!editor.enabled(action), "{action} needs a legal position");
    }
    assert_eq!(
        editor.read_with(|page, cx| page.actions(cx)),
        ALL_ACTIONS[..4]
    );
    for action in [Action::Analyse, Action::PlayStockfish, Action::PlayFriend] {
        editor.act(action);
    }
    assert!(editor.board.opened().is_empty());
    assert!(editor.opened().is_empty(), "{:?}", editor.opened());

    editor.act(Action::ClearBoard);
    assert_eq!(editor.status().as_deref(), Some("Not a legal position yet"));
    editor.act(Action::StartPosition);
    assert_eq!(editor.status(), None);
    assert_eq!(editor.read_with(|page, cx| page.actions(cx)), ALL_ACTIONS);
}

#[gpui_kit::test]
fn the_position_is_analysed_and_played_through_links(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    let ending = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
    editor.type_fen(ending);
    editor.wait_for_fen(ending);
    editor.click("flip-board");
    editor.click("analyse-position");
    editor.click("play-stockfish");
    editor.click("play-friend");
    let setup = Setup::standard_at(ending);
    let links = [
        format!("Computer:{:?}", Link::PlayComputerFrom(setup.clone())),
        format!("Local:{:?}", Link::PlayFriendFrom(setup.clone())),
    ];
    let analysed = Opened::Setup {
        setup: setup.clone(),
        orientation: Color::Black,
    };
    assert_eq!(*editor.board.opened(), [analysed]);
    assert_eq!(editor.opened(), links);

    editor.shell.opened.borrow_mut().clear();
    for action in [Action::Analyse, Action::PlayStockfish, Action::PlayFriend] {
        editor.act(action);
    }
    assert_eq!(editor.board.opened().len(), 2);
    assert_eq!(editor.opened(), links);
}

#[gpui_kit::test]
fn a_variant_position_is_played_in_its_variant(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.click_label("Choose a variant");
    for _ in 0..6 {
        editor.press("down");
    }
    editor.press("enter");
    assert_eq!(editor.read(|page| page.variant), Variant::Horde);
    editor.set_board("Starting position");
    let horde = "rnbqkbnr/pppppppp/8/1PP2PP1/PPPPPPPP/PPPPPPPP/PPPPPPPP/PPPPPPPP w kq - 0 1";
    editor.wait_for_fen(horde);
    assert_eq!(editor.status(), None, "Horde's start is legal");
    editor.click("play-stockfish");
    editor.click("play-friend");
    let setup = Setup {
        variant: Variant::Horde,
        fen: horde.into(),
    };
    assert_eq!(
        editor.opened(),
        [
            format!("Computer:{:?}", Link::PlayComputerFrom(setup.clone())),
            format!("Local:{:?}", Link::PlayFriendFrom(setup)),
        ]
    );

    editor.type_fen("rnb1kbnr/ppp1pppp/8/q7/8/2N5/PPPP1PPP/R1BQKBNR[Pp] w KQkq - 2 4");
    editor.wait_for_fen("rnb1kbnr/ppp1pppp/8/q7/8/2N5/PPPP1PPP/R1BQKBNR[Pp] w KQkq - 0 1");
    assert_eq!(editor.status(), None, "a legal position has no banner");
    assert_eq!(
        editor.read(|page| page.game_setup()).variant,
        Variant::Crazyhouse
    );
}

#[gpui_kit::test]
fn the_editor_undoes_and_redoes_its_changes(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.set_board("Empty board");
    editor.wait_for_fen(EMPTY_FEN);
    editor.click(("editor-turn", 1usize));
    editor.wait_for_fen("8/8/8/8/8/8/8/8 b - - 0 1");
    editor.click("move-pieces-White");
    editor.press("secondary-z");
    editor.wait_for_fen(EMPTY_FEN);
    editor.press("secondary-z");
    editor.wait_for_fen(START_FEN);
    editor.press("secondary-z");
    editor.wait_for_fen(START_FEN);
    editor.press("shift-secondary-z");
    editor.wait_for_fen(EMPTY_FEN);
    editor.act(Action::StartPosition);
    editor.wait_for_fen(START_FEN);
    editor.press("shift-secondary-z");
    editor.wait_for_fen(START_FEN);
    editor.press("secondary-z");
    editor.wait_for_fen(EMPTY_FEN);
}

#[gpui_kit::test]
fn a_picture_read_from_the_wrong_side_is_turned_around(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    assert!(!editor.visible("editor-turn-around"));
    editor.on_page(|page, window, cx| {
        page.set_picture_position(
            "1k6/8/8/8/8/8/1P6/R3K2R w KQ - 0 1",
            Color::White,
            vec![Square::B2],
            window,
            cx,
        )
    });
    editor.wait_for_fen("1k6/8/8/8/8/8/1P6/R3K2R w KQ - 0 1");
    assert_eq!(
        editor.label("editor-turn-around").as_deref(),
        Some("Picture was from Black's side")
    );
    editor.click("editor-turn-around");
    editor.wait_for_fen("R2K3R/6P1/8/8/8/8/8/6k1 w - - 0 1");
    assert_eq!(editor.read(|page| page.marked().to_vec()), [Square::G7]);
    assert_eq!(
        editor.label("editor-turn-around").as_deref(),
        Some("Picture was from White's side")
    );
    editor.click("editor-turn-around");
    editor.wait_for_fen("1k6/8/8/8/8/8/1P6/R3K2R w KQ - 0 1");
    assert_eq!(editor.read(|page| page.marked().to_vec()), [Square::B2]);
    editor.set_board("Starting position");
    editor.wait_for_fen(START_FEN);
    assert!(!editor.visible("editor-turn-around"));
}

fn read_from_a_picture(editor: &mut Editor) {
    editor.on_page(|page, window, cx| {
        page.set_picture_position(PICTURE, Color::White, vec![Square::B2], window, cx)
    });
    editor.wait_for_fen(PICTURE);
}

const PICTURE: &str = "1k6/8/8/8/8/8/1P6/R3K2R w KQ - 0 1";

#[gpui_kit::test]
fn flipping_the_board_does_not_change_the_side_a_picture_was_read_from(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut editor = open(cx);
    read_from_a_picture(&mut editor);
    editor.act(Action::Flip);
    assert_eq!(
        editor.label("editor-turn-around").as_deref(),
        Some("Picture was from Black's side")
    );
    editor.click("editor-turn-around");
    editor.wait_for_fen("R2K3R/6P1/8/8/8/8/8/6k1 w - - 0 1");
    assert_eq!(
        editor.label("editor-turn-around").as_deref(),
        Some("Picture was from White's side")
    );
}

#[gpui_kit::test]
fn undoing_a_turned_picture_turns_the_board_and_its_marks_back(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    read_from_a_picture(&mut editor);
    editor.click("editor-turn-around");
    editor.wait_for_fen("R2K3R/6P1/8/8/8/8/8/6k1 w - - 0 1");
    let shown =
        |editor: &mut Editor| editor.read(|page| (page.orientation, page.marked().to_vec()));
    editor.press("secondary-z");
    editor.wait_for_fen(PICTURE);
    assert_eq!(shown(&mut editor), (Color::White, vec![Square::B2]));
    assert_eq!(
        editor.label("editor-turn-around").as_deref(),
        Some("Picture was from Black's side")
    );
    editor.press("shift-secondary-z");
    editor.wait_for_fen("R2K3R/6P1/8/8/8/8/8/6k1 w - - 0 1");
    assert_eq!(shown(&mut editor), (Color::Black, vec![Square::G7]));

    editor.press("secondary-z");
    editor.press("secondary-z");
    editor.wait_for_fen(START_FEN);
    assert!(!editor.visible("editor-turn-around"), "no picture yet");
}

#[gpui_kit::test]
fn the_editor_starts_from_the_standard_position(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    assert_eq!(editor.status(), None, "a legal position has no banner");
    assert!(editor.enabled("analyse-position"));
    assert_eq!(editor.selected(("editor-turn", 0usize)), Some(true));
    for key in ["K", "Q", "k", "q"] {
        assert_eq!(
            editor.checked(format!("castling-{key}")),
            Some(true),
            "{key}"
        );
    }
    assert!(editor.drawn(|window, _| window.try_find_by_label("En passant").is_none()));
    assert_eq!(editor.read_with(|page, cx| page.actions(cx)), ALL_ACTIONS);
}

#[gpui_kit::test]
fn pieces_are_placed_moved_and_cleared(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.set_board("Empty board");
    editor.wait_for_fen(EMPTY_FEN);
    for (piece, squares) in [
        ("spare-White-King", &["g1"][..]),
        ("spare-White-Rook", &["a1"]),
        ("spare-Black-King", &["g8"]),
        ("spare-Black-Pawn", &["f7", "g7", "h7"]),
    ] {
        editor.click(piece);
        for square in squares {
            editor.click_square(square, true);
        }
    }
    editor.wait_for_fen("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1");
    assert_eq!(editor.status(), None, "a legal position has no banner");

    editor.click("remove-pieces-White");
    editor.click_square("h7", true);
    editor.wait_for_fen("6k1/5pp1/8/8/8/8/8/R5K1 w - - 0 1");
    editor.click("move-pieces-White");
    editor.drag_square("a1", "a7", true);
    editor.wait_for_fen("6k1/R4pp1/8/8/8/8/8/6K1 w - - 0 1");

    editor.act(Action::ClearBoard);
    editor.wait_for_fen(EMPTY_FEN);
    editor.act(Action::StartPosition);
    editor.wait_for_fen(START_FEN);
}

#[gpui_kit::test]
fn a_spare_piece_is_a_named_button_that_is_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    let queen = editor.drawn(|window, _| window.find("spare-White-Queen"));
    assert_eq!(queen.role(), Some(gpui_kit::Role::Button));
    assert_eq!(queen.label(), Some("White queen"));
    assert_eq!(queen.selected(), Some(false));
    editor.click("spare-White-Queen");
    assert_eq!(editor.selected("spare-White-Queen"), Some(true));
    assert_eq!(editor.selected("spare-Black-Queen"), Some(false));
    assert_eq!(editor.selected("move-pieces-White"), Some(false));
}

#[gpui_kit::test]
fn the_side_to_move_and_castling_rights_show_in_the_fen(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.click(("editor-turn", 1usize));
    editor.wait_for_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1");
    assert_eq!(editor.selected(("editor-turn", 1usize)), Some(true));
    assert_eq!(editor.status(), None, "a legal position has no banner");
    editor.click("castling-K");
    editor.click("castling-q");
    editor.wait_for_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b Qk - 0 1");

    editor.set_board("Empty board");
    assert!(!editor.enabled("castling-K"));
    assert_eq!(editor.checked("castling-K"), Some(false));
}

#[gpui_kit::test]
fn chess960_castling_is_kept_and_a_moved_king_drops_its_own(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.drag_square("e1", "d1", true);
    editor.wait_for_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBK1BNR w kq - 0 1");
    assert!(editor.enabled("castling-Q"));
    assert_eq!(editor.checked("castling-Q"), Some(false));

    editor.type_fen("bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1");
    editor.wait_for_fen("bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w KQkq - 0 1");
    for key in ["K", "Q", "k", "q"] {
        assert_eq!(
            editor.checked(format!("castling-{key}")),
            Some(true),
            "{key}"
        );
    }
    assert_eq!(editor.status(), None, "a legal position has no banner");
}

#[gpui_kit::test]
fn an_en_passant_square_is_kept_and_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    let passed = "rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 1";
    editor.type_fen(passed);
    editor.wait_for_fen(passed);
    assert_eq!(editor.read(|page| page.ep_squares.clone()), ["d6"]);

    editor.click_label("En passant");
    editor.press("up");
    editor.press("enter");
    editor.wait_for_fen("rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1");
    editor.click_label("En passant");
    editor.press("down");
    editor.press("enter");
    editor.wait_for_fen(passed);

    editor.click(("editor-turn", 1usize));
    editor.wait_for_fen("rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1");
    assert!(editor.read(|page| page.ep_squares.is_empty()));
    assert!(editor.drawn(|window, _| window.try_find_by_label("En passant").is_none()));
}

#[gpui_kit::test]
fn a_link_sets_up_its_position(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    let fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    editor.in_window(|window, cx| {
        super::edit_position(Setup::standard_at(fen), Color::Black, window, cx)
    });
    editor.wait_for_fen(fen);
    assert_eq!(editor.selected(("editor-turn", 1usize)), Some(true));
    assert_eq!(editor.read(|page| page.orientation), Color::Black);
    assert_eq!(
        editor.opened(),
        [format!(
            "Editor:{:?}",
            Link::EditPosition {
                setup: Setup::standard_at(fen),
                orientation: Color::Black,
            }
        )]
    );
}

#[gpui_kit::test]
fn set_the_board_sets_up_an_opening_and_an_endgame(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.set_board("Ruy Lopez");
    editor.wait_for_fen("r1bqkbnr/pppp1ppp/2n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 0 1");
    assert_eq!(editor.selected(("editor-turn", 1usize)), Some(true));
    assert_eq!(editor.status(), None, "a legal position has no banner");

    const LUCENA: &str = "1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1";
    editor.set_board("Lucena");
    editor.wait_for_fen(LUCENA);
    let shown = editor.drawn(|window, _| {
        window
            .try_find_by_label("Set the board")
            .and_then(|select| select.value().map(str::to_string))
    });
    assert_eq!(shown.as_deref(), Some("Set the board"));
    assert_eq!(editor.selected(("editor-turn", 0usize)), Some(true));
    assert_eq!(editor.checked("castling-K"), Some(false));
    editor.click("remove-pieces-White");
    editor.click_square("b7", true);
    editor.wait_for_fen("1K1k4/8/8/8/8/8/r7/2R5 w - - 0 1");
    editor.set_board("Lucena");
    editor.wait_for_fen(LUCENA);
}

#[gpui_kit::test]
fn the_squares_to_check_are_marked_until_changed(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.in_window(|window, cx| {
        super::edit_picture(
            "4k3/8/8/8/4P3/8/8/4K3 w - - 0 1",
            Color::White,
            vec![Square::E4, Square::A3],
            window,
            cx,
        )
    });
    editor.wait_for_fen("4k3/8/8/8/4P3/8/8/4K3 w - - 0 1");
    assert_eq!(editor.opened(), ["Editor"]);
    assert!(editor.visible("editor-marked"));
    editor.click("spare-White-Queen");
    editor.click_square("a3", true);
    editor.wait_for_fen("4k3/8/8/8/4P3/Q7/8/4K3 w - - 0 1");
    assert_eq!(editor.read(|page| page.marked().to_vec()), [Square::E4]);
    editor.set_board("Starting position");
    editor.wait_for_fen(START_FEN);
    assert!(editor.read(|page| page.marked().is_empty()));
    assert!(!editor.visible("editor-marked"));
}

#[gpui_kit::test]
fn the_letters_pick_a_piece_x_the_eraser_and_escape_the_pointer(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_board::board::EditTool;
    use shakmaty::{Color, Piece, Role};
    let mut editor = open(cx);
    editor.on_page(|page, window, cx| window.focus(&page.focus, cx));
    let tool = |editor: &mut Editor| editor.read(|page| page.tool);
    editor.press("q");
    assert_eq!(
        tool(&mut editor),
        EditTool::Place(Piece {
            color: Color::White,
            role: Role::Queen
        })
    );
    editor.press("shift-n");
    assert_eq!(
        tool(&mut editor),
        EditTool::Place(Piece {
            color: Color::Black,
            role: Role::Knight
        })
    );
    editor.press("x");
    assert_eq!(tool(&mut editor), EditTool::Trash);
    editor.press("escape");
    assert_eq!(tool(&mut editor), EditTool::Pointer);
}

#[gpui_kit::test]
fn a_piece_placed_by_voice_is_named_in_the_chosen_language(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui::text::{Language, use_language_on_this_thread};
    let mut editor = open(cx);
    use_language_on_this_thread(Some(Language::German));
    editor.on_page(|page, window, cx| {
        let heard = page.voice.hear_clearly("white knight f three");
        page.voice_heard(&heard, window, cx);
    });
    let said = editor.read(|page| page.voice.feedback.clone());
    use_language_on_this_thread(None);
    assert_eq!(said.as_deref(), Some("Weiß Springer auf F3"));
}
