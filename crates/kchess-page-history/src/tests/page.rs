use std::sync::{Arc, Mutex};

use gpui_kit::Pixels;
use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, AppData, ChesscomAccount, GamePage, GamePageQuery, Keyed, Library, LichessGame,
    ProfileArea, Reply, ReviewSummary, UsageReport,
};
use kchess_ui_app::played::PlayedHandle;
use kchess_ui_board::testing::{Opened, PageWindow, RecordingBoard, Started};
use kchess_ui_nav::page::PageView as _;
use serde_json::json;

use super::PlayedGame;
use crate::{Action, HistoryPage};

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn played(
    id: &str,
    source: &str,
    (white, black): (&str, &str),
    result: &str,
    started: u64,
    moves: &[&str],
) -> PlayedGame {
    serde_json::from_value(json!({
        "id": id, "source": source, "white": white, "black": black, "result": result,
        "finished": true, "reason": if result == "*" { "Abandoned" } else { "Checkmate" },
        "startedAt": started, "updatedAt": started, "timeControl": "300+3", "moves": moves,
        "setup": { "variant": "standard", "fen": START },
    }))
    .expect("a played game")
}

const ITALIAN: [&str; 5] = ["e2e4", "e7e5", "g1f3", "b8c6", "f1c4"];
const SICILIAN: [&str; 2] = ["e2e4", "c7c5"];

fn computer_games() -> Vec<PlayedGame> {
    let mut on = played("on", "computer", ("You", "Stockfish 1"), "*", 10, &SICILIAN);
    on.finished = false;
    vec![
        played(
            "won",
            "computer",
            ("You", "Stockfish 5"),
            "1-0",
            50,
            &ITALIAN,
        ),
        played("lost", "computer", ("Komodo", "You"), "1-0", 40, &SICILIAN),
        played(
            "drawn",
            "computer",
            ("You", "Stockfish 3"),
            "1/2-1/2",
            30,
            &SICILIAN,
        ),
        played(
            "left",
            "computer",
            ("You", "Stockfish 8"),
            "*",
            20,
            &SICILIAN,
        ),
        on,
    ]
}

fn lichess(id: &str, account: &str, opponent: &str, winner: Option<&str>) -> LichessGame {
    let mut game = json!({
        "id": id, "account": account, "opponent": opponent, "color": "white",
        "createdAt": 0, "lastMoveAt": 0, "rated": true, "speed": "blitz", "perf": "blitz",
        "status": "mate", "moves": "e4 e5 Nf3 Nc6",
    });
    if let Some(winner) = winner {
        game["winner"] = json!(winner);
    }
    serde_json::from_value(game).expect("a Lichess game")
}

const LICHESS_PGN: &str = "[White \"alice\"]\n[Black \"bob\"]\n\n1. e4 e5 2. Nf3 Nc6 *";

fn account(username: &str, connected: bool) -> Account {
    Account {
        username: username.into(),
        connected,
        last_synced_at: None,
        synced_play_time: None,
        game_alerts: true,
    }
}

#[derive(Clone, Default)]
struct Core {
    accounts: Arc<Mutex<Vec<Account>>>,

    chesscom: Arc<Mutex<Vec<ChesscomAccount>>>,
    synced: Arc<Mutex<Vec<LichessGame>>>,

    total: Arc<Mutex<Option<i64>>>,
    pages: Arc<Mutex<Vec<GamePageQuery>>>,
}

impl Core {
    fn data(&self) -> AppData {
        AppData {
            settings: kchess_contracts::defaults::default_settings().core(),
            accounts: self.accounts.lock().expect("the accounts").clone(),
            game_count: self.synced.lock().expect("the games").len() as i64,
        }
    }

    fn page(&self, query: GamePageQuery) -> GamePage {
        self.pages.lock().expect("the pages").push(query);
        let games = self.synced.lock().expect("the games").clone();
        let total = self
            .total
            .lock()
            .expect("the total")
            .unwrap_or(games.len() as i64);
        GamePage { games, total }
    }
}

struct History {
    driver: PageWindow<HistoryPage>,
    board: RecordingBoard,
}

impl std::ops::Deref for History {
    type Target = PageWindow<HistoryPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for History {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

fn summary() -> ReviewSummary {
    serde_json::from_value(json!({
        "key": "k", "source": "local", "complete": true,
        "white": { "accuracy": 87, "inaccuracy": 0, "mistake": 0, "blunder": 1 },
        "black": { "accuracy": 60, "inaccuracy": 2, "mistake": 1, "blunder": 0 },
    }))
    .expect("a review summary")
}

fn open(
    cx: &mut gpui_kit::TestAppContext,
    games: Vec<PlayedGame>,
    accounts: Vec<Account>,
    synced: Vec<LichessGame>,
) -> History {
    let (mut app, script) = Started::scripted(cx);
    let core = Core::default();
    *core.accounts.lock().expect("the accounts") = accounts;
    *core.synced.lock().expect("the games") = synced;
    let (read, players, paged) = (core.clone(), core.clone(), core.clone());
    script
        .on::<calls::LoadData>(move |_| Ok(read.data()))
        .answer::<calls::Usage>(UsageReport::default())
        .on::<calls::ChesscomAccounts>(move |_| {
            Ok(players.chesscom.lock().expect("the players").clone())
        })
        .answer::<calls::LoginChecks>(Vec::new())
        .answer::<calls::AccountKid>(Reply::NeedsReconnect)
        .on::<calls::GamePage>(move |call| Ok(paged.page(call.query)))
        .on::<calls::ReviewSummaries>(|call| {
            let mut summaries = Keyed::default();
            if let Some(id) = call.ids.as_slice().first() {
                summaries.insert(id.clone(), summary());
            }
            Ok(summaries)
        })
        .answer::<calls::GamePgn>(Some(LICHESS_PGN.to_string()))
        .answer::<calls::SaveArchivedGame>(())
        .answer::<calls::RemoveArchivedGame>(())
        .answer::<calls::SetViewPreference>(());
    let board = app.with_window(|_, cx| {
        let board = RecordingBoard::install(cx);
        kchess_ui_app::played::init(
            &Library {
                games,
                ..Default::default()
            },
            cx,
        );
        script.changed_elsewhere(cx, vec![ProfileArea::Accounts]);
        board
    });
    app.cx().run_until_parked();
    let driver = PageWindow::open(app, script, size(), HistoryPage::new);
    let mut page = History { driver, board };
    page.show();
    page
}

impl History {
    fn listed(&mut self) -> Vec<String> {
        self.drawn(|window, _| {
            use gpui_kit::test::TestQueryExt as _;
            window
                .elements()
                .iter()
                .filter(|element| {
                    let last = format!("{:?}", element.path().last());
                    [
                        "history-row",
                        "lichess-game",
                        "history-bookmark",
                        "history-imported",
                    ]
                    .iter()
                    .any(|row| last.contains(&format!("\"{row}\"")))
                })
                .filter_map(|element| element.label().map(str::to_string))
                .collect()
        })
    }

    fn open_lichess(&mut self) -> Option<String> {
        self.read(|page| page.lichess.open.as_ref().map(|(game, _)| game.id.clone()))
    }

    fn message(&mut self) -> Option<String> {
        self.read(|page| page.message.as_ref().map(ToString::to_string))
    }

    fn played_ids(&mut self) -> Vec<String> {
        self.read_with(|_, cx| {
            cx.global::<PlayedHandle>()
                .0
                .read(cx)
                .games()
                .iter()
                .map(|game| game.id.clone())
                .collect()
        })
    }

    fn after_animations(&mut self) {
        self.wait(std::time::Duration::from_secs(1));
    }

    fn actions(&mut self) -> Vec<Action> {
        self.read_with(|page, cx| page.actions(cx))
    }
}

#[gpui_kit::test]
fn an_open_game_is_saved_as_pgn(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, computer_games(), Vec::new(), Vec::new());
    let folder = tempfile::tempdir().expect("a folder");
    let chosen = folder.path().join("won");
    page.click(("history-row", 0usize));
    page.click("export-open");
    page.app
        .cx()
        .simulate_new_path_selection(move |_| Some(chosen));
    page.settle();
    let saved = std::fs::read_to_string(folder.path().join("won.pgn")).expect("the file");
    assert!(saved.contains("[Black \"Stockfish 5\"]"), "{saved}");
    assert!(saved.contains("[TimeControl \"300+3\"]"), "{saved}");
    assert_eq!(page.message(), None, "a notice says so");
    page.after_animations();
    assert!(page.shows("show-in-folder"));

    let nowhere = folder.path().join("missing").join("won.pgn");
    page.click("export-open");
    page.app
        .cx()
        .simulate_new_path_selection(move |_| Some(nowhere));
    page.settle();
    let message = page.message().expect("a message");
    assert!(message.starts_with("Export failed: "), "{message}");

    page.click("next-game");
    assert_eq!(page.message(), None);
    page.on_page(|page, window, cx| page.act(Action::Export, window, cx));
    page.app.cx().simulate_new_path_selection(|_| None);
    page.settle();
    assert_eq!(page.message(), None, "cancelled");
}

#[gpui_kit::test]
fn a_game_is_deleted_and_undone(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, computer_games(), Vec::new(), Vec::new());
    page.click("actions-on");
    assert!(page.shows_label("Export PGN"));
    assert!(!page.shows_label("Delete"), "a game still on");
    page.press("escape");
    page.click("actions-lost");
    page.click_label("Delete");
    assert!(!page.listed().contains(&"Komodo vs You".to_string()));
    let removed = page.script.calls::<calls::RemoveArchivedGame>();
    assert_eq!(removed, [vec![json!("lost")]]);
    page.after_animations();
    page.click("undo-delete-game");
    assert_eq!(page.listed()[1], "Komodo vs You", "back in its place");
    assert_eq!(page.played_ids()[1], "lost");
    let saved = page.script.calls::<calls::SaveArchivedGame>();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0][0]["id"], json!("lost"));
}

#[gpui_kit::test]
fn a_failed_or_empty_page_says_so(cx: &mut gpui_kit::TestAppContext) {
    let synced = vec![lichess("synced01", "alice", "bob", Some("white"))];
    let mut page = open(cx, Vec::new(), vec![account("alice", false)], synced);
    page.script.fail::<calls::GamePage>("the library is locked");
    page.click_label("Online");
    let error = page.read(|page| page.lichess.loading.error());
    assert_eq!(error.as_deref(), Some("the library is locked"));
    assert!(page.listed().is_empty());
    assert!(!page.shows_label("Next page"), "nothing to page");

    page.script.answer::<calls::GamePage>(GamePage {
        games: Vec::new(),
        total: 0,
    });
    page.click(("lichess-result", 3usize));
    assert!(page.listed().is_empty());
    page.click("lichess-clear-empty");
    assert_eq!(page.read(|page| page.lichess.result), "all");
    let last = page.script.calls::<calls::GamePage>();
    assert_eq!(
        last.last().map(|call| call[0].get("result").cloned()),
        Some(None)
    );
}

#[gpui_kit::test]
fn a_synced_game_opens_steps_and_is_reviewed(cx: &mut gpui_kit::TestAppContext) {
    let synced = vec![
        lichess("synced01", "alice", "bob", Some("white")),
        lichess("synced02", "alice", "carol", Some("black")),
    ];
    let mut page = open(cx, Vec::new(), vec![account("alice", false)], synced);
    page.click_label("Online");
    page.click(("lichess-game", 0usize));
    assert_eq!(page.open_lichess().as_deref(), Some("synced01"));
    let read = page.script.calls::<calls::GamePgn>();
    assert_eq!(read, [vec![json!("alice"), json!("synced01")]]);
    assert_eq!(page.actions(), [Action::AllGames, Action::Review]);
    assert!(!page.enabled("lichess-previous-game"));
    page.click("lichess-next-game");
    assert_eq!(page.open_lichess().as_deref(), Some("synced02"));
    assert!(!page.enabled("lichess-next-game"));
    page.click("lichess-previous-game");
    assert_eq!(page.open_lichess().as_deref(), Some("synced01"));

    page.click_label("Previous move");
    page.click("lichess-review");
    page.on_page(|page, window, cx| page.act(Action::Review, window, cx));
    let opened = page.board.opened();
    assert_eq!(opened.len(), 2);
    for review in opened.iter() {
        let Opened::Pgn {
            pgn,
            ply: 3,
            review: true,
            orientation: Some(shakmaty::Color::White),
            ..
        } = review
        else {
            panic!("{review:?}");
        };
        assert!(pgn.contains("2. Nf3 Nc6"), "{pgn}");
    }
    drop(opened);

    page.press("escape");
    assert_eq!(page.open_lichess(), None);
    page.click(("lichess-game", 1usize));
    page.on_page(|page, window, cx| page.act(Action::AllGames, window, cx));
    assert_eq!(page.open_lichess(), None);
}

#[gpui_kit::test]
fn a_synced_game_that_cannot_be_read_says_so(cx: &mut gpui_kit::TestAppContext) {
    let synced = vec![lichess("synced01", "alice", "bob", Some("white"))];
    let mut page = open(cx, Vec::new(), vec![account("alice", false)], synced);
    page.script.answer::<calls::GamePgn>(None);
    page.click_label("Online");
    page.click(("lichess-game", 0usize));
    assert_eq!(page.script.count::<calls::GamePgn>(), 1);
    assert_eq!(page.open_lichess(), None);
    assert_eq!(
        page.message().as_deref(),
        Some("That game could not be read")
    );
    page.script
        .answer::<calls::GamePgn>(Some("[Variant \"Bughouse\"]\n\n1. e4 *".into()));
    page.click(("lichess-game", 0usize));
    assert_eq!(page.open_lichess(), None);
}

#[gpui_kit::test]
fn only_the_synced_game_opened_last_opens(cx: &mut gpui_kit::TestAppContext) {
    let synced = vec![
        lichess("synced01", "alice", "bob", Some("white")),
        lichess("synced02", "alice", "carol", Some("black")),
    ];
    let mut page = open(cx, Vec::new(), vec![account("alice", false)], synced);
    page.click_label("Online");
    let held = page.script.hold::<calls::GamePgn>();
    page.click(("lichess-game", 0usize));
    page.on_page(|page, window, cx| page.close_lichess(window, cx));
    held.release_one(0);
    page.settle();
    assert_eq!(page.open_lichess(), None, "closed before it was read");

    page.click(("lichess-game", 0usize));
    page.click(("lichess-game", 1usize));
    held.release_one(1);
    page.settle();
    assert_eq!(page.open_lichess().as_deref(), Some("synced02"));
    held.release_one(0);
    page.settle();
    assert_eq!(
        page.open_lichess().as_deref(),
        Some("synced02"),
        "the older read is dropped"
    );
}
