mod tabs;
use super::PuzzleStatus;
use super::panel::coach_allowed;
use crate::widgets;
use crate::widgets::format_bytes;
use kchess_ui_board::analysis::Analysis;
use kchess_ui_board::analysis::AnalysisBoard;
use kchess_ui_board::analysis::Open;
use kchess_ui_board::analysis::Saving;
use kchess_ui_board::analysis::Shown;
use std::cell::RefCell;
use std::rc::Rc;
mod choices;
mod rush;
mod sets;
mod train;

use gpui_kit::Pixels;
use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, AppData, Puzzle, PuzzleDbStatus, PuzzleDraw, PuzzleProgress, Reply,
};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::page::PageTab as _;
use serde_json::{Value, json};

use super::train::as_contract;
use super::{PuzzlesPage, Tab};
use kchess_contracts::types::LocalLadderQuery;

pub(super) struct Page {
    driver: PageWindow<PuzzlesPage>,
}

impl std::ops::Deref for Page {
    type Target = PageWindow<PuzzlesPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Page {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

pub(super) fn mate_in_one(id: &str) -> Puzzle {
    puzzle(
        id,
        "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
        &["h5f7"],
    )
}

pub(super) fn two_movers(id: &str) -> Puzzle {
    puzzle(
        id,
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        &["e2e4", "e7e5", "g1f3"],
    )
}

pub(super) fn puzzle(id: &str, fen: &str, solution: &[&str]) -> Puzzle {
    serde_json::from_value(json!({
        "id": id, "fen": fen, "solution": solution, "rating": 1500,
        "themes": ["mateIn1", "short"],
    }))
    .expect("a puzzle")
}

pub(super) fn drawn(puzzle: Puzzle) -> Reply<PuzzleDraw> {
    Reply::Done(PuzzleDraw {
        puzzle: Some(puzzle),
        glicko: None,
    })
}

pub(super) fn data(accounts: &[&str]) -> AppData {
    AppData {
        settings: kchess_contracts::defaults::default_settings().core(),
        accounts: accounts
            .iter()
            .map(|username| Account {
                username: (*username).into(),
                connected: true,
                last_synced_at: None,
                synced_play_time: None,
                game_alerts: true,
            })
            .collect(),
        game_count: 0,
    }
}

pub(super) fn database(installed: bool) -> PuzzleDbStatus {
    PuzzleDbStatus {
        installed,
        count: if installed { 100_000 } else { 0 },
        bytes: if installed { 96 * 1024 * 1024 } else { 0 },
        imported_at: None,
        busy: false,
    }
}

pub(super) fn open(
    cx: &mut gpui_kit::TestAppContext,
    tab: Tab,
    script: impl FnOnce(&Script),
) -> Page {
    let (mut app, core) = Started::scripted(cx);
    core.answer::<calls::SetViewPreference>(())
        .answer::<calls::LoadData>(data(&[]))
        .answer::<calls::PuzzleDbStatus>(database(false))
        .answer::<calls::PuzzleProgress>(PuzzleProgress::default())
        .answer::<calls::RecordPuzzleAttempt>(PuzzleProgress::default());
    script(&core);
    app.with_window(|_, cx| {
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
        kchess_ui_board::ai::init(cx);
        crate::puzzle_db::init(cx);
        tab.store(cx);
    });
    app.cx().run_until_parked();
    let mut driver = PageWindow::open(app, core, size(), PuzzlesPage::new);
    driver.show();
    Page { driver }
}

pub(super) fn args<C: kchess_contracts::calls::CoreCall>(page: &Page) -> Vec<Value> {
    page.script
        .calls::<C>()
        .into_iter()
        .map(|mut args| args.remove(0))
        .collect()
}

#[test]
fn the_sessions_whole_floats_reach_the_core_as_integers() {
    let ladder: LocalLadderQuery =
        as_contract(&serde_json::json!({ "from": 600.0, "to": 1800.0, "count": 30.0 }))
            .expect("a ladder");
    assert_eq!((ladder.from, ladder.to, ladder.count), (600, 1800, 30));
    assert!(as_contract::<LocalLadderQuery>(&serde_json::json!({ "from": "x" })).is_err());
}

#[derive(Clone, Default)]
pub(super) struct Board(Rc<RefCell<Vec<String>>>);

impl Board {
    pub(super) fn set(page: &mut Page) -> Rc<RefCell<Vec<String>>> {
        let board = Board::default();
        let opened = board.0.clone();
        page.in_window(move |_, cx| cx.set_global(Analysis(Rc::new(board))));
        opened
    }
}

impl AnalysisBoard for Board {
    fn open(&self, open: Open, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        let opened = match open {
            Open::Puzzle {
                puzzle,
                wrong_moves,
            } => format!("puzzle {} {}", puzzle.id, wrong_moves.len()),
            _ => "something else".to_string(),
        };
        self.0.borrow_mut().push(opened);
    }

    fn shown(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Shown> {
        None
    }

    fn save_study(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Saving> {
        None
    }
}

#[test]
fn a_rated_attempt_has_no_coach_until_it_is_over() {
    assert!(!coach_allowed(true, PuzzleStatus::Playing));
    for over in [
        PuzzleStatus::Solved,
        PuzzleStatus::Failed,
        PuzzleStatus::Revealed,
    ] {
        assert!(coach_allowed(true, over));
    }
    assert!(coach_allowed(false, PuzzleStatus::Playing));
}

#[test]
fn sizes_and_counts_read_plainly() {
    assert_eq!(format_bytes(0.), "0 B");
    assert_eq!(format_bytes(1536.), "1.5 KB");
    assert_eq!(format_bytes(300. * 1024. * 1024.), "300 MB");
    assert_eq!(widgets::format_count(100_000.), "100,000");
    assert_eq!(widgets::format_count(999.), "999");
}

#[gpui_kit::test]
fn other_pages_open_puzzles_at_what_they_asked(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    let mut app = kchess_ui_board::testing::Started::new(cx);
    let shell = app.with_window(|window, cx| {
        crate::puzzle_db::init(cx);
        let page = cx.new(|cx| super::PuzzlesPage::new(window, cx));
        let shell = std::rc::Rc::new(kchess_ui_nav::testing::OnlyPage::of(page));
        cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
        shell
    });
    let tab_and_angle = |app: &mut kchess_ui_board::testing::Started| {
        app.with_window(|_, cx| {
            (
                Tab::stored(cx),
                crate::prefs::get(cx)
                    .puzzle_angle
                    .clone()
                    .unwrap_or_default(),
            )
        })
    };
    app.with_window(|window, cx| {
        Tab::Rush.store(cx);
        super::open_puzzle("abcde".into(), window, cx);
    });
    assert_eq!(tab_and_angle(&mut app).0, Tab::Daily);
    app.with_window(|window, cx| {
        Tab::Rush.store(cx);
        let link = kchess_ui_nav::link::Link::OpeningPuzzles("Sicilian Defense".into());
        kchess_ui_nav::link::follow(link, window, cx);
    });
    let opening = kchess_domain::training::openings::opening_key("Sicilian Defense");
    assert_eq!(tab_and_angle(&mut app), (Tab::Train, opening));
    app.with_window(|window, cx| {
        Tab::Rush.store(cx);
        super::train_theme("fork".into(), window, cx);
    });
    app.cx().run_until_parked();
    assert_eq!(tab_and_angle(&mut app), (Tab::Train, "fork".to_string()));
    assert_eq!(
        *shell.opened.borrow(),
        ["Puzzles", r#"Puzzles:OpeningPuzzles("Sicilian Defense")"#]
    );
}

#[gpui_kit::test]
fn each_tab_is_a_place_to_go(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_nav::page::PageView as _;
    let places = cx.read(|cx| super::PuzzlesPage::places(cx).len());
    assert_eq!(places, Tab::ALL.len());
}
