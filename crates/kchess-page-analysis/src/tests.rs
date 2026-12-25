mod engine;
mod links;
mod panel_window;
mod practice;
mod review;
use kchess_ui_board::analysis::Open;
use kchess_ui_board::live_game::Pause;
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

mod deep_analysis;
mod editing;
mod import;
mod lookups;
mod moves_in_view;
mod opens;
mod questions;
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

    pub(crate) fn fen(&mut self) -> String {
        self.read(|page| page.shown_fen())
    }

    pub(crate) fn core_event(&mut self, event: kchess_contracts::CoreEvent) {
        self.in_window(move |_, cx| {
            let events = cx.global::<kchess_ui_app::core::AppCore>().events.clone();
            events.update(cx, |_, cx| {
                cx.emit(kchess_ui_app::core::ClientEvent::Event(event))
            });
        });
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

#[gpui_kit::test]
fn a_position_from_another_page_is_shown(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, shell) = analysis(cx);
    app.with_window(|window, cx| {
        kchess_ui_board::analysis::open(Open::Position(Some(AFTER_E4.into())), window, cx)
    });
    app.cx().run_until_parked();
    let shown = app.with_window(|_, cx| page.read(cx).shown_fen());
    assert_eq!(shown, AFTER_E4);
    assert_eq!(*shell.opened.borrow(), ["Analysis"]);
}

#[gpui_kit::test]
fn the_engine_says_why_the_live_game_holds_it_back(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, _shell) = analysis(cx);
    let ready = |app: &mut Started| app.with_window(|_, cx| page.read(cx).engine_ready());
    assert!(ready(&mut app), "Stockfish is found");
    let pause = |app: &mut Started, pause: Option<Pause>| {
        app.with_window(|_, cx| {
            kchess_ui_board::live_game::handle(cx).update(cx, |live, cx| live.set(pause, false, cx))
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| page.read(cx).engine_text(cx))
    };
    let held = pause(&mut app, Some(Pause::Unverified));
    assert!(held.contains(Pause::Unverified.text()), "{held}");
    let lent = pause(&mut app, None);
    assert!(!lent.contains(Pause::Unverified.text()), "{lent}");
}

#[gpui_kit::test]
fn headers_and_positions_load_with_the_board(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, _shell) = analysis(cx);
    app.with_window(|_, cx| {
        page.update(cx, |page, cx| {
            let game = format!("[White \"Ann\"]\n[Black \"Bob\"]\n\n{GAME}");
            assert!(page.load_pgn(&game, cx));
            assert_eq!(page.header("White"), "Ann");
            assert_eq!(page.players().as_deref(), Some("Ann – Bob"));
            page.set_header("White", "Cleo", cx);
            assert_eq!(page.header("White"), "Cleo");
            page.load(Some(AFTER_E4), cx);
            assert_eq!(page.shown_fen(), AFTER_E4);
            assert!(!page.pgn().contains("Cleo"), "another board");
            page.load_line(&["e2e4".into(), "e7e5".into(), "g1f3".into()], cx);
            assert_eq!(page.node().san, "Nf3");
        })
    });
}

fn review_of(key: String) -> kchess_contracts::types::StoredReview {
    use kchess_contracts::types::{ReviewEval, ReviewSource, StoredReview};
    let eval = |cp: f64, best: &str| {
        Some(ReviewEval {
            cp: Some(cp),
            best: Some(best.to_string()),
            ..ReviewEval::default()
        })
    };
    StoredReview {
        key,
        fen: kchess_ui_board::game::STANDARD_FEN.into(),
        moves: ["e2e4", "e7e5", "g1f3", "b8c6"].map(String::from).to_vec(),
        source: ReviewSource::Local,
        engine: None,
        evals: vec![
            eval(30., "e2e4"),
            eval(30., "e7e5"),
            eval(40., "g1f3"),
            eval(-300., "b8c6"),
            eval(-310., "f1b5"),
        ],
        depth: 20,
        complete: true,
        updated_at: 0,
        game_id: None,
        judgments: None,
        accuracy: None,
        variant: None,
        rest: Default::default(),
    }
}

fn shown(app: &mut Started, page: &Entity<AnalysisPage>) -> Vec<String> {
    use gpui_kit::test::TestQueryExt as _;
    app.draw(page, |window| {
        window
            .elements()
            .iter()
            .filter_map(|element| element.label().map(str::to_string))
            .filter(|label| !label.contains(", "))
            .collect()
    })
}

fn show_tool(app: &mut Started, tool: &str) {
    app.with_window(|_, cx| {
        kchess_ui_app::prefs::set(
            cx,
            kchess_ui_nav::page::ViewPreference::AnalysisTool(Some(
                serde_json::from_value(serde_json::json!(tool)).expect("a tool"),
            )),
        )
    });
}

#[gpui_kit::test]
fn the_move_list_shows_the_moves_variations_and_comments(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, _shell) = analysis(cx);
    app.with_window(|_, cx| page.update(cx, |page, cx| assert!(page.load_pgn(GAME, cx))));
    let labels = shown(&mut app, &page);
    for label in [
        "e4",
        "e5",
        "c5",
        "Nf3",
        "Develops",
        "Nc6",
        "Add a comment",
        "Save as study",
    ] {
        assert!(
            labels.iter().any(|shown| shown == label),
            "{label}: {labels:?}"
        );
    }
    app.with_window(|_, cx| {
        page.update(cx, |page, cx| {
            page.show_line(&["e2e4".into(), "c7c5".into()], cx);
            let at = page.path.clone();
            page.remove(&at, cx);
            assert_eq!(page.node().san, "e4");
        })
    });
    let labels = shown(&mut app, &page);
    assert!(!labels.iter().any(|shown| shown == "c5"), "{labels:?}");
}

#[gpui_kit::test]
fn each_tool_shows_its_panel(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, _shell) = analysis(cx);
    app.with_window(|_, cx| page.update(cx, |page, cx| assert!(page.load_pgn(GAME, cx))));
    show_tool(&mut app, "review");
    let labels = shown(&mut app, &page);
    assert!(
        labels.iter().any(|shown| shown == "Review game"),
        "{labels:?}"
    );
    show_tool(&mut app, "explorer");
    let labels = shown(&mut app, &page);
    for label in ["Lichess", "Masters", "Tablebase", "Look up this position"] {
        assert!(
            labels.iter().any(|shown| shown == label),
            "{label}: {labels:?}"
        );
    }
}

#[gpui_kit::test]
fn a_finished_review_offers_its_mistakes_to_practise(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, _shell, script) = scripted_analysis(cx);
    app.with_window(|_, cx| page.update(cx, |page, cx| assert!(page.load_pgn(GAME, cx))));
    script.fail::<calls::ReviewRequest>("The engine is busy");
    app.with_window(|_, cx| page.update(cx, |page, cx| page.request_review(cx)));
    app.cx().run_until_parked();
    app.with_window(|_, cx| {
        let page = page.read(cx);
        assert_eq!(
            page.review
                .request_error
                .as_ref()
                .map(ToString::to_string)
                .as_deref(),
            Some("The engine is busy")
        );
        assert!(page.finished_review(cx).is_none());
    });
    let key = app.with_window(|_, cx| page.read(cx).mainline_key());
    script.answer::<calls::ReviewRequest>(Some(review_of(key)));
    app.with_window(|_, cx| page.update(cx, |page, cx| page.request_review(cx)));
    app.cx().run_until_parked();
    let asked = script.calls::<calls::ReviewRequest>();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(
        asked[1][0]["moves"],
        serde_json::json!(["e2e4", "e7e5", "g1f3", "b8c6"])
    );
    let (review, _) = app
        .with_window(|_, cx| page.read(cx).finished_review(cx))
        .expect("the review is kept");
    assert!(review.complete);
    let labels = shown(&mut app, &page);
    assert!(
        labels.iter().any(|shown| shown == "Practice mistakes"),
        "{labels:?}"
    );
}

fn review_answered_on_the_next_game(
    cx: &mut gpui_kit::TestAppContext,
    answer: Result<Option<kchess_contracts::types::StoredReview>, &str>,
) -> (Option<String>, String, String) {
    let (mut app, page, _shell, script) = scripted_analysis(cx);
    script.answer::<calls::ReviewGet>(None);
    match answer {
        Ok(stored) => script.answer::<calls::ReviewRequest>(stored),
        Err(message) => script.fail::<calls::ReviewRequest>(message),
    };
    let held = script.hold::<calls::ReviewRequest>();
    let first = app.with_window(|_, cx| {
        page.update(cx, |page, cx| {
            assert!(page.load_pgn("1. e4 e5 2. Nf3 *", cx));
            page.request_review(cx);
            let first = page.mainline_key();
            assert!(page.load_pgn("1. d4 d5 2. c4 *", cx));
            first
        })
    });
    app.cx().run_until_parked();
    held.release_one(0);
    app.cx().run_until_parked();
    app.with_window(|_, cx| {
        let page = page.read(cx);
        (
            page.review.request_error.as_ref().map(ToString::to_string),
            page.review.shown.clone(),
            first,
        )
    })
}

#[gpui_kit::test]
fn a_failed_review_of_the_game_before_is_not_shown(cx: &mut gpui_kit::TestAppContext) {
    let (error, _, _) = review_answered_on_the_next_game(cx, Err("Lichess could not be reached"));
    assert_eq!(error, None);
}

#[gpui_kit::test]
fn a_review_of_the_game_before_is_not_shown(cx: &mut gpui_kit::TestAppContext) {
    let (_, shown, first) = review_answered_on_the_next_game(cx, Ok(None));
    assert_ne!(shown, first);
}
