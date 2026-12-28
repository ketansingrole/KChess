use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AppContext as _, Pixels};
use kchess_contracts::calls;
use kchess_contracts::types::{AnalysisRequestFields, AnalysisUpdate};
use kchess_domain::records::context::analysis_context;
use kchess_domain::variant::Setup;
use kchess_ui_app::fixtures::engine_status;
use kchess_ui_board::analysis::Open;
use kchess_ui_board::live_game::Pause;
use kchess_ui_board::testing::{PageWindow, RecordingBoard, Started};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use shakmaty::Color;

use super::testing::{BACK_RANK, ENDING, ITALIAN, book};
use super::{BooksPage, diagram_id};

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

struct Books {
    driver: PageWindow<BooksPage>,
    board: RecordingBoard,
    folder: tempfile::TempDir,
}

impl std::ops::Deref for Books {
    type Target = PageWindow<BooksPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Books {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

fn open(cx: &mut gpui_kit::TestAppContext) -> Books {
    let (mut app, script) = Started::scripted(cx);
    script
        .answer::<calls::EngineStatus>(engine_status(true))
        .answer::<calls::StartAnalysis>(1)
        .answer::<calls::StopAnalysis>(());
    let board = app.with_window(|_, cx| RecordingBoard::install(cx));
    let driver = PageWindow::open(app, script, size(), BooksPage::new).with_next_frame();
    let mut books = Books {
        driver,
        board,
        folder: tempfile::tempdir().expect("a folder"),
    };
    books.show();
    books
}

impl Books {
    fn reopen(&mut self) {
        let page = self.page.clone();
        self.in_window(move |window, cx| BooksPage::hidden(&page, window, cx));
        self.driver.reopen(Some(size()), BooksPage::new);
        self.show();
    }

    fn write(&self, name: &str, pages: &[&[&str]]) -> std::path::PathBuf {
        let path = self.folder.path().join(name);
        std::fs::write(&path, book(pages)).expect("the book written");
        path
    }

    fn wait_for(&mut self, what: &str, mut ready: impl FnMut(&mut gpui_kit::Window) -> bool) {
        for _ in 0..20 {
            if self.drawn(|window, _| ready(window)) {
                return;
            }
        }
        panic!("{what} never came");
    }

    fn wait_for_label(&mut self, label: &str) {
        let named = label.to_string();
        self.wait_for(&format!("{label:?} shown"), move |window| {
            window.try_find_by_label(&named).is_some()
        });
    }

    fn choose_file(&mut self, path: Option<&std::path::Path>) {
        self.app.cx().run_until_parked();
        assert!(self.app.cx().did_prompt_for_paths(), "no open dialog");
        let chosen = path.map(|path| vec![path.to_path_buf()]);
        self.app.cx().simulate_path_prompt_response(move |_| chosen);
        self.app.cx().run_until_parked();
    }

    fn open_book(&mut self, path: &std::path::Path) {
        self.click("books-open-empty");
        self.choose_file(Some(path));
    }

    fn close(&mut self) {
        self.on_page(|page, window, cx| page.step(-1, window, cx));
    }

    fn fen(&mut self) -> String {
        self.drawn(|_, _| ());
        self.read_with(|page, cx| page.board_fen(cx))
    }

    fn wait_for_fen(&mut self, fen: &str) {
        for _ in 0..20 {
            if self.fen() == fen {
                return;
            }
        }
        assert_eq!(self.fen(), fen);
    }

    fn wait_for_placement(&mut self, fen: &str) {
        let placement = |fen: &str| fen.split(' ').next().unwrap_or_default().to_string();
        for _ in 0..20 {
            if placement(&self.fen()) == placement(fen) {
                return;
            }
        }
        assert_eq!(placement(&self.fen()), placement(fen));
    }

    fn page_read(&mut self) -> usize {
        self.read(|page| page.page)
    }

    fn problem(&mut self) -> Option<String> {
        self.read(|page| page.problem.as_ref().map(ToString::to_string))
    }

    fn open_book_buttons(&mut self) -> usize {
        self.drawn(|window, _| {
            window
                .elements()
                .into_iter()
                .filter(|e| e.visible() && e.label() == Some("Open book"))
                .count()
        })
    }

    fn engine_says(&mut self) -> String {
        let page = self.page.clone();
        self.app.cx().update(|cx| {
            page.update(cx, |page, cx| {
                let on = page.engine_on(cx);
                page.engine_status(on, page.ended(), cx).to_string()
            })
        })
    }

    fn waiting_rows(&mut self) -> usize {
        (0..5usize)
            .filter(|row| self.shows(("pv-pending", *row)))
            .count()
    }

    fn engine_fails(&mut self, error: &str) {
        let asked = self.script.calls::<calls::StartAnalysis>();
        let asked: AnalysisRequestFields =
            serde_json::from_value(asked.last().expect("a search")[0].clone()).expect("a request");
        let root = asked.root_fen.as_deref().unwrap_or(&asked.fen);
        let update = AnalysisUpdate {
            id: 1,
            context: analysis_context(root, asked.moves.as_deref().unwrap_or_default()),
            fen: asked.fen,
            depth: 1.,
            nps: None,
            lines: Vec::new(),
            done: true,
            client_id: asked.client_id.and_then(|client| client.try_into().ok()),
            reason: None,
            engine: "stockfish".into(),
            error: Some(kchess_contracts::said::Said::data(error)),
            beside: false,
        };
        let page = self.page.clone();
        self.app
            .cx()
            .update(|cx| page.update(cx, |page, cx| page.engine_update(&update, cx)));
    }

    fn searches(&self) -> Vec<String> {
        self.script
            .calls::<calls::StartAnalysis>()
            .into_iter()
            .filter_map(|args| {
                args.first()
                    .and_then(|request| request.get("fen"))
                    .and_then(|fen| fen.as_str())
                    .map(str::to_string)
            })
            .collect()
    }
}

#[gpui_kit::test]
fn a_book_s_diagrams_are_set_up_on_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let path = books.write("Tactics.pdf", &[&[ITALIAN, ENDING], &[], &[BACK_RANK]]);
    books.open_book(&path);
    books.wait_for_label("Diagram 2 on page 1");

    books.click(diagram_id(0, 0));
    books.wait_for_fen(ITALIAN);

    books.drag_square("h5", "f7", true);
    books.wait_for_fen("r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 0 1");

    let side = books.drawn(|window, _| window.find_by_label("Black to move").disabled());
    assert_eq!(side, Some(true));
    books.click("books-take-back");
    books.wait_for_fen(ITALIAN);

    books.click("books-next-diagram");
    books.wait_for_fen(ENDING);
    books.click("books-side");
    books.wait_for_fen("8/5k2/8/3K4/8/8/4P3/8 b - - 0 1");

    books.click("books-next-diagram");
    books.wait_for_fen(BACK_RANK);
    assert_eq!(books.page_read(), 2);

    books.click("books-previous-diagram");
    books.wait_for_fen(ENDING);
    assert_eq!(books.page_read(), 0);
    books.click("books-next-diagram");
    books.wait_for_fen(BACK_RANK);
    assert_eq!(books.page_read(), 2);

    books.reopen();
    books.wait_for_label("Diagram 1 on page 3");
    assert_eq!(books.page_read(), 2);
    books.wait_for_fen(BACK_RANK);
    books.click(diagram_id(2, 0));
    books.wait_for_fen(BACK_RANK);

    books.drag_square("g1", "f1", true);
    let after_king = "6k1/5ppp/8/8/8/8/5PPP/3R1K2 b - - 1 1";
    books.wait_for_fen(after_king);
    books.drag_square("g8", "f8", true);
    books.wait_for_fen("5k2/5ppp/8/8/8/8/5PPP/3R1K2 w - - 2 2");
    let selected = books.drawn(|window, _| window.find(("move", 1usize)).selected());
    assert_eq!(selected, Some(true));
    books.click(("move", 0usize));
    books.wait_for_fen(after_king);
    assert!(!books.shows(("move", 1usize)));

    books.click("books-restart");
    books.wait_for_fen(BACK_RANK);
    assert!(!books.shows(("move", 0usize)));
}

#[gpui_kit::test]
fn a_diagram_that_is_no_chess_position_is_stepped_past(cx: &mut gpui_kit::TestAppContext) {
    const WITHOUT_A_KING: &str = "6k1/pp3ppp/8/3p4/3P4/8/PP3PPP/8 w - - 0 1";
    const ANOTHER_WITHOUT_A_KING: &str = "6k1/p4ppp/8/8/8/8/P4PPP/8 w - - 0 1";
    let mut books = open(cx);
    let path = books.write(
        "Structures.pdf",
        &[
            &[ITALIAN, WITHOUT_A_KING],
            &[ANOTHER_WITHOUT_A_KING],
            &[BACK_RANK],
        ],
    );
    books.open_book(&path);
    books.wait_for_label("Diagram 2 on page 1");
    books.click(diagram_id(0, 0));
    books.wait_for_fen(ITALIAN);
    for (step, placement) in [
        ("books-next-diagram", WITHOUT_A_KING),
        ("books-next-diagram", ANOTHER_WITHOUT_A_KING),
        ("books-next-diagram", BACK_RANK),
        ("books-previous-diagram", ANOTHER_WITHOUT_A_KING),
        ("books-previous-diagram", WITHOUT_A_KING),
        ("books-previous-diagram", ITALIAN),
    ] {
        books.click(step);
        books.wait_for_placement(placement);
    }
}

#[gpui_kit::test]
fn a_file_that_is_no_book_is_refused(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let path = books.folder.path().join("notes.pdf");
    std::fs::write(&path, b"Not a PDF at all").expect("the file written");
    books.open_book(&path);
    assert_eq!(
        books.problem().as_deref(),
        Some("That file is not a PDF KChess can read")
    );
    assert!(books.shows("books-problem"));
    assert!(books.shows("books-open-empty"));
}

#[gpui_kit::test]
fn a_diagram_goes_on_to_the_editor_and_the_analysis_board(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let path = books.write("Tactics.pdf", &[&[ITALIAN]]);
    books.open_book(&path);
    books.wait_for_label("Diagram 1 on page 1");
    books.click(diagram_id(0, 0));
    books.wait_for_fen(ITALIAN);

    books.click("books-edit");
    assert_eq!(
        books.opened(),
        [format!(
            "Editor:{:?}",
            Link::EditPosition {
                setup: Setup::standard_at(ITALIAN),
                orientation: Color::White,
            }
        )]
    );

    let mate = "r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 0 1";
    books.drag_square("h5", "f7", true);
    books.wait_for_fen(mate);
    books.click("books-flip");
    books.click("books-analyse");
    assert_eq!(
        *books.board.opened(),
        [Open::Setup {
            setup: Setup::standard_at(mate),
            orientation: Color::Black,
        }]
    );
}

#[gpui_kit::test]
fn closed_books_are_listed_to_go_on_with(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let tactics = books.write("Tactics.pdf", &[&[ITALIAN]]);
    let endings = books.write("Endings.pdf", &[&[], &[ENDING]]);
    books.open_book(&tactics);
    books.wait_for_label("Diagram 1 on page 1");
    books.click(diagram_id(0, 0));
    books.wait_for_fen(ITALIAN);

    assert_eq!(books.open_book_buttons(), 0, "an open book's toolbar");
    books.close();
    books.click("books-add");
    books.choose_file(Some(&endings));
    books.wait_for_label("Diagram 1 on page 2");
    books.click("books-next-diagram");
    books.wait_for_fen(ENDING);

    books.close();
    books.wait_for_label("Continue Endings");
    books.wait_for_label("Continue Tactics");
    let first = books.drawn(|window, _| {
        let at = |label: &str| window.find_by_label(label).bounds().origin.x;
        at("Continue Endings") < at("Continue Tactics")
    });
    assert!(first, "the latest book first");
    books.wait_for_fen(START_FEN);

    assert_eq!(books.open_book_buttons(), 1, "the shelf");
    books.click("books-add");
    books.choose_file(None);

    books.click_label("Continue Tactics");
    books.wait_for_fen(ITALIAN);
    books.close();
    books.click_label("Continue Endings");
    books.wait_for_fen(ENDING);
    assert_eq!(books.page_read(), 1);

    let moved = books.folder.path().join("Tactics, moved.pdf");
    std::fs::rename(&tactics, &moved).expect("the file moved");
    books.close();
    books.wait_for_label("Locate Tactics");
    books.click_label("Locate Tactics");
    books.choose_file(Some(&moved));
    books.wait_for_fen(ITALIAN);

    books.close();
    books.wait_for_label("Continue Endings");
    books.click_label("Actions for Endings");
    books.click_label("Remove from list");
    assert!(!books.shows_label("Continue Endings"));
    books.wait_for_label("Continue Tactics, moved");
    let kept: Vec<String> = books.read_with(|_, cx| {
        crate::prefs::get(cx)
            .books
            .iter()
            .flatten()
            .map(|book| book.path.clone())
            .collect()
    });
    assert_eq!(kept, [moved.to_string_lossy().into_owned()]);
}

#[gpui_kit::test]
fn a_live_game_started_on_screen_stops_the_engine_at_once(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let path = books.write("Tactics.pdf", &[&[ITALIAN]]);
    books.open_book(&path);
    books.wait_for_label("Diagram 1 on page 1");
    books.click(diagram_id(0, 0));
    books.wait_for_fen(ITALIAN);
    books.click("books-engine");
    assert_eq!(books.searches(), [ITALIAN]);
    assert_eq!(books.waiting_rows(), 3);
    books.engine_fails("The engine stopped");
    assert_eq!(books.waiting_rows(), 0, "nothing searches");
    let stops = books.script.count::<calls::StopAnalysis>();

    books.pause(Some(Pause::LiveGame));
    assert!(
        books.script.count::<calls::StopAnalysis>() > stops,
        "the search stops when the game starts"
    );
    assert_eq!(books.engine_says(), "Paused during your game");
    assert!(
        books.read_with(|page, cx| !page.engine_active(cx)),
        "the engine follows the board no more, so no arrows are drawn"
    );

    books.pause(None);
    assert_eq!(
        books.searches(),
        [ITALIAN, ITALIAN],
        "searched again after the game"
    );
}

impl Books {
    fn step_until(&mut self, what: &str, ready: impl Fn(&BooksPage) -> bool) {
        for _ in 0..10_000 {
            if self.read(|page| ready(page)) {
                return;
            }
            self.app.cx().executor().tick();
        }
        panic!("{what} never came");
    }

    fn page_shown_before_its_diagrams(&mut self, at: usize) {
        self.step_until("the page alone", |page| page.drawn.contains_key(&at));
        assert!(self.read(|page| page.diagrams(at).is_none()));
    }

    fn sheet(&mut self, at: usize) -> Option<gpui_kit::Bounds<Pixels>> {
        self.driver
            .app
            .cx()
            .update_window(self.driver.window.into(), |_, window, cx| {
                window.render_frame(cx);
                window
                    .try_find(("book-page", at))
                    .map(|sheet| sheet.bounds())
            })
            .expect("the window")
    }

    fn start_opening(&mut self, path: &std::path::Path) {
        let path = path.to_path_buf();
        self.update(move |books, window, cx| books.open(path, 0, None, window, cx));
    }

    fn press_now(&mut self, id: &'static str) {
        self.driver
            .app
            .cx()
            .update_window(self.driver.window.into(), |_, window, cx| {
                window.render_frame(cx);
                window.click(id, cx);
            })
            .expect("the window");
    }
}

#[gpui_kit::test]
fn a_page_is_shown_before_its_diagrams_and_stays_put_when_they_come(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut books = open(cx);
    let path = books.write("Tactics.pdf", &[&[ITALIAN, ENDING], &[BACK_RANK]]);
    books.start_opening(&path);
    books.page_shown_before_its_diagrams(0);
    let alone = books.sheet(0);
    assert!(alone.is_some());
    books.update(|page, window, cx| page.choose(0, 0, window, cx));
    assert!(books.read(|page| page.reading.is_none()));

    books.step_until("the diagrams", |page| page.diagrams(0).is_some());
    assert_eq!(books.read(|page| page.diagrams(0).map(<[_]>::len)), Some(2));
    assert_eq!(books.sheet(0), alone);
    books.click(diagram_id(0, 0));
    books.wait_for_fen(ITALIAN);
}

#[gpui_kit::test]
fn the_page_being_read_is_drawn_and_searched_before_its_neighbours(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut books = open(cx);
    let pages: Vec<&[&str]> = vec![&[ENDING]; 12];
    let path = books.write("Endings.pdf", &pages);
    books.open_book(&path);
    books.update(|page, window, cx| page.go_to(9, window, cx));
    books.step_until("a search", |page| page.finding.is_some());
    assert_eq!(
        books.read(|page| page.finding.as_ref().map(|(at, _)| *at)),
        Some(9)
    );
    books.step_until("the page's diagrams", |page| page.diagrams(9).is_some());
    for neighbour in [8, 10, 11] {
        assert!(books.read(|page| page.diagrams(neighbour).is_none()));
    }
    books.settle();
    for neighbour in [8, 10, 11] {
        assert!(books.read(|page| page.diagrams(neighbour).is_some()));
    }
}

#[gpui_kit::test]
fn diagrams_found_for_a_page_left_or_a_book_closed_are_dropped(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let mut pages: Vec<&[&str]> = vec![&[]; 24];
    pages[0] = &[ITALIAN, ENDING];
    pages[20] = &[BACK_RANK];
    let path = books.write("Long.pdf", &pages);
    books.start_opening(&path);
    books.page_shown_before_its_diagrams(0);
    for page in [6, 12, 20] {
        books.update(|books, window, cx| books.go_to(page, window, cx));
        assert!(books.read(|page| page.finding.is_none()));
        books.step_until("the page", |books| books.drawn.contains_key(&page));
    }
    books.settle();
    assert_eq!(books.page_read(), 20);
    assert!(books.read(|page| !page.drawn.contains_key(&0)));
    assert_eq!(
        books.read(|page| page.diagrams(20).map(<[_]>::len)),
        Some(1)
    );

    books.update(|books, window, cx| books.go_to(0, window, cx));
    books.page_shown_before_its_diagrams(0);
    books.close();
    assert!(books.read(|page| page.finding.is_none() && page.drawn.is_empty()));
    assert_eq!(books.fen(), START_FEN);

    let other = books.write("Other.pdf", &[&[BACK_RANK]]);
    books.start_opening(&other);
    books.settle();
    assert_eq!(books.read(|page| page.diagrams(0).map(<[_]>::len)), Some(1));
}

#[gpui_kit::test]
fn next_diagram_pressed_before_any_is_found_waits_for_the_first(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let path = books.write("Tactics.pdf", &[&[], &[BACK_RANK, ENDING]]);
    books.start_opening(&path);
    books.page_shown_before_its_diagrams(0);
    books.press_now("books-next-diagram");
    assert!(books.read(|page| page.then.is_some()));
    books.wait_for_fen(BACK_RANK);
    assert_eq!(books.page_read(), 1);
}

#[gpui_kit::test]
fn the_diagram_left_open_waits_for_its_page_to_be_searched(cx: &mut gpui_kit::TestAppContext) {
    let mut books = open(cx);
    let path = books.write("Tactics.pdf", &[&[ITALIAN, ENDING]]);
    books.open_book(&path);
    books.click(diagram_id(0, 1));
    books.wait_for_fen(ENDING);
    books.close();
    assert_eq!(books.fen(), START_FEN);

    books.start_opening(&path);
    books.page_shown_before_its_diagrams(0);
    assert_eq!(books.read(|page| page.restore), Some((0, 1)));
    books.wait_for_fen(ENDING);
}
