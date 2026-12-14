use std::rc::Rc;

use gpui_kit::{AppContext as _, Entity};
use kchess_contracts::calls;
use kchess_contracts::types::{EngineManaged, EngineStatus};
use kchess_ui_board::testing::Started;
use kchess_ui_nav::page::PageView as _;
use kchess_ui_nav::shell::Navigator;
use kchess_ui_nav::testing::OnlyPage;

use crate::AnalysisPage;

const AFTER_E4: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";

fn analysis(cx: &mut gpui_kit::TestAppContext) -> (Started, Entity<AnalysisPage>, Rc<OnlyPage>) {
    let (app, page, shell, _) = scripted_analysis(cx);
    (app, page, shell)
}

fn scripted_analysis(
    cx: &mut gpui_kit::TestAppContext,
) -> (
    Started,
    Entity<AnalysisPage>,
    Rc<OnlyPage>,
    kchess_ui_app::scripted::Script,
) {
    let (mut app, script) = Started::scripted(cx);
    script
        .answer::<calls::Session>(None)
        .answer::<calls::EngineStatus>(EngineStatus {
            ready: true,
            path: String::new(),
            bundled: true,
            managed: EngineManaged {
                installed: false,
                path: String::new(),
                version: None,
                bytes: 0,
            },
            can_download: false,
            identity: Some("stockfish".into()),
        });
    let (page, shell) = app.with_window(|window, cx| {
        let library = kchess_contracts::types::Library::default();
        kchess_ui_app::played::init(&library, cx);
        kchess_ui_app::studies::init(&library, cx);
        kchess_ui_app::reviews::init(cx);
        kchess_ui_app::lichess_engines::init(cx);
        kchess_ui_board::ai::init(cx);
        let page = cx.new(|cx| AnalysisPage::create(window, cx));
        let shell = Rc::new(OnlyPage::of(page.clone()));
        cx.set_global(Navigator(shell.clone()));
        crate::init(cx);
        AnalysisPage::shown(&page, false, window, cx);
        (page, shell)
    });
    app.cx().run_until_parked();
    (app, page, shell, script)
}

const GAME: &str = "1. e4 e5 (1... c5 2. Nf3) 2. Nf3 {Develops} Nc6 *";

#[gpui_kit::test]
fn a_game_is_stepped_through_and_its_variations_edited(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, _shell) = analysis(cx);
    app.with_window(|window, cx| {
        page.update(cx, |page, cx| {
            assert!(page.load_pgn(GAME, cx));
            assert_eq!(page.path, "");
            page.forward(cx);
            assert_eq!(page.node().san, "e4");
            page.forward(cx);
            assert_eq!(page.node().san, "e5");
            page.back(cx);
            page.enter_variation(cx);
            assert_eq!(page.node().san, "c5", "the variation");
            page.forward(cx);
            assert_eq!(page.node().san, "Nf3");
            page.exit_variation(cx);
            assert_eq!(page.node().san, "e4", "where it branched off");
            page.go_to_end(cx);
            assert_eq!(page.node().san, "Nc6");
            page.go_to_start(cx);
            page.forward(cx);
            assert!(page.play("e7e5", cx), "the move there is followed");
            assert_eq!(page.node().san, "e5");
            page.back(cx);
            assert!(page.play("e7e6", cx), "a new move");
            assert!(!page.play("e1e8", cx), "an illegal one is refused");
            assert_eq!(page.node().san, "e6");
            page.promote(cx);
            assert!(page.pgn().contains("1. e4 e6"), "{}", page.pgn());
            assert!(page.can_undo());
            page.undo(window, cx);
            assert!(page.pgn().contains("1. e4 e5"), "{}", page.pgn());
            assert!(page.can_redo());
            page.redo(window, cx);
            assert!(page.pgn().contains("1. e4 e6"), "{}", page.pgn());
            page.delete_from_here(window, cx);
            assert_eq!(page.node().san, "e4", "back where the line was cut");
            assert!(!page.pgn().contains("e6"), "{}", page.pgn());
            page.flip(cx);
            assert_eq!(page.orientation_for_test(), shakmaty::Color::Black);
            assert!(page.pgn().contains("Develops"), "the comment stays");
        })
    });
}

#[gpui_kit::test]
fn a_moves_notes_and_annotation_are_kept(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, _shell) = analysis(cx);
    app.with_window(|window, cx| {
        page.update(cx, |page, cx| {
            assert!(page.load_pgn(GAME, cx));
            page.show_line(&["e2e4".into(), "e7e5".into(), "g1f3".into()], cx);
            page.sync_notes(window, cx);
            assert_eq!(page.notes.field.read(cx).value().to_string(), "Develops");
            page.focus_notes(window, cx);
            assert!(page.notes.editing);
            page.notes
                .field
                .update(cx, |field, cx| field.set_value("Attacks e5", window, cx));
            page.write_comment(cx);
            assert!(page.pgn().contains("Nf3 { Attacks e5 }"), "{}", page.pgn());
            let path = page.path.clone();
            page.toggle_glyph(&path, 1, cx);
            assert_eq!(page.glyph_of(&path), Some(1));
            page.toggle_glyph(&path, 2, cx);
            assert_eq!(page.glyph_of(&path), Some(2), "replaced");
            page.toggle_glyph(&path, 2, cx);
            assert_eq!(page.glyph_of(&path), None, "taken off");
        })
    });
}

mod editing;
mod import;
mod lookups;
mod opens;
mod reconnect;
mod study;

pub(crate) struct Board(kchess_ui_board::testing::PageWindow<AnalysisPage>);

impl Board {
    pub(crate) fn act<R>(
        &mut self,
        work: impl FnOnce(&mut AnalysisPage, &mut gpui_kit::Context<AnalysisPage>) -> R,
    ) -> R {
        self.on_page(|page, _, cx| work(page, cx))
    }

    pub(crate) fn pgn(&mut self) -> String {
        self.read(|page| page.pgn())
    }

    pub(crate) fn san(&mut self) -> String {
        self.read(|page| page.node().san.clone())
    }

    pub(crate) fn load(&mut self, pgn: &str) {
        let pgn = pgn.to_string();
        self.act(move |page, cx| assert!(page.load_pgn(&pgn, cx), "{pgn}"));
    }

    pub(crate) fn dialog_open(&mut self) -> bool {
        use gpui_kit::component::WindowExt as _;
        self.drawn(|window, cx| window.has_active_dialog(cx))
    }

    pub(crate) fn after_animations(&mut self) {
        self.wait(std::time::Duration::from_secs(1));
    }

    pub(crate) fn more(&mut self, item: &str) {
        self.click("analysis-more");
        self.click_label(item);
        self.after_animations();
    }

    pub(crate) fn labels(&mut self) -> Vec<String> {
        use gpui_kit::test::TestQueryExt as _;
        self.drawn(|window, _| {
            window
                .elements()
                .iter()
                .filter_map(|element| element.label().map(str::to_string))
                .collect()
        })
    }
}

impl std::ops::Deref for Board {
    type Target = kchess_ui_board::testing::PageWindow<AnalysisPage>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Board {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

fn stockfish(ready: bool) -> EngineStatus {
    EngineStatus {
        ready,
        path: String::new(),
        bundled: true,
        managed: EngineManaged {
            installed: false,
            path: String::new(),
            version: None,
            bytes: 0,
        },
        can_download: false,
        identity: ready.then(|| "stockfish".into()),
    }
}

pub(crate) fn open_board(
    cx: &mut gpui_kit::TestAppContext,
    library: kchess_contracts::types::Library,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Board {
    let (mut app, scripted) = Started::scripted(cx);
    scripted
        .answer::<calls::Session>(None)
        .answer::<calls::EngineStatus>(stockfish(true))
        .answer::<calls::Mistakes>(Vec::new())
        .answer::<calls::SetViewPreference>(())
        .answer::<calls::StartAnalysis>(1)
        .answer::<calls::StopAnalysis>(())
        .answer::<calls::CloudEval>(None)
        .answer::<calls::ReviewGet>(None);
    script(&scripted);
    app.with_window(|_, cx| {
        kchess_ui_app::played::init(&library, cx);
        kchess_ui_app::studies::init(&library, cx);
        kchess_ui_app::reviews::init(cx);
        kchess_ui_app::lichess_engines::init(cx);
        kchess_ui_board::ai::init(cx);
        crate::init(cx);
    });
    app.cx().run_until_parked();
    let size = gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.));
    let driver = kchess_ui_board::testing::PageWindow::open(app, scripted, size, |window, cx| {
        AnalysisPage::create(window, cx)
    });
    let mut board = Board(driver);
    board.show();
    board
}

pub(crate) fn open(cx: &mut gpui_kit::TestAppContext) -> Board {
    open_board(cx, Default::default(), |_| {})
}
