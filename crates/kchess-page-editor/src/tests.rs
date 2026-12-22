use gpui_kit::KeyBinding;
use gpui_kit::component::input::{Redo, Undo};
use gpui_kit::test::TestQueryExt as _;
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
