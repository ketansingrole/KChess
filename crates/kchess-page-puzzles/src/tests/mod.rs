mod choices;
mod rush;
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
