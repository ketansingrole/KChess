use kchess_contracts::ErrorKind;
use kchess_contracts::types::GamePageQueryFields;
use kchess_contracts::types::GameResultFilter;
use kchess_contracts::types::UploadedGame;
use kchess_ui_nav::link::Link;
use std::sync::{Arc, Mutex};

use gpui_kit::Pixels;
use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, AppData, ChesscomAccount, GamePage, GamePageQuery, Keyed, Library, LichessGame,
    ProfileArea, Reply, ReviewSummary, UsageReport,
};
use kchess_ui_app::fixtures::{account, app_data};
use kchess_ui_app::played::PlayedHandle;
use kchess_ui_board::analysis::{Open, Opening};
use kchess_ui_board::testing::{PageWindow, RecordingBoard, Started};
use kchess_ui_nav::page::PageView as _;
use serde_json::json;

use super::{PlayedGame, saved};
use crate::{
    Action, Filter, HistoryPage, Source, details, filters, neighbour_at, page_count, time_label,
};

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
            game_count: self.synced.lock().expect("the games").len() as i64,
            ..app_data(self.accounts.lock().expect("the accounts").clone())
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

    fn set_total(&self, total: i64) {
        *self.total.lock().expect("the total") = Some(total);
    }
}

struct History {
    driver: PageWindow<HistoryPage>,
    board: RecordingBoard,
    core: Core,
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
    let mut page = History {
        driver,
        board,
        core,
    };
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

    fn open_game(&mut self) -> Option<String> {
        self.read(|page| page.open.as_ref().map(|(game, _)| game.id.clone()))
    }

    fn ply(&mut self) -> usize {
        self.read_with(|page, cx| {
            let (_, replay) = page.open.as_ref().expect("a game open");
            replay.read(cx).ply()
        })
    }

    fn asked(&self) -> GamePageQuery {
        self.core
            .pages
            .lock()
            .expect("the pages")
            .last()
            .cloned()
            .expect("a page asked for")
    }

    fn remove_played(&mut self, ids: &[&'static str]) {
        let ids = ids.to_vec();
        self.in_window(move |_, cx| {
            let played = cx.global::<PlayedHandle>().0.clone();
            played.update(cx, |played, cx| {
                for id in ids {
                    played.remove(id, cx);
                }
            });
        });
    }

    fn set_accounts(&mut self, accounts: Vec<Account>) {
        *self.core.accounts.lock().expect("the accounts") = accounts;
        let script = self.script.clone();
        self.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::Accounts]));
    }

    fn scroll_to_end(&mut self) {
        self.drawn(|window, cx| {
            use gpui_kit::test::TestWindowExt as _;
            let down = gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                gpui_kit::px(0.),
                gpui_kit::px(-5000.),
            ));
            window.scroll(("history-row", 0usize), down, cx);
        });
        self.settle();
    }

    fn source(&mut self) -> Source {
        self.read(|page| page.source)
    }

    fn says(&mut self, text: &str) -> bool {
        self.drawn(|window, _| {
            use gpui_kit::test::TestQueryExt as _;
            window
                .elements()
                .iter()
                .any(|element| element.value() == Some(text))
        })
    }

    fn choose(&mut self, label: &str, down: usize) {
        self.click_label(label);
        for _ in 0..down {
            self.press("down");
        }
        self.press("enter");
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
fn the_first_games_saved_are_listed_and_later_ones_leave_the_list_alone(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, Vec::new(), vec![account("alice", false)], Vec::new());
    page.click_label("Online");
    let save = |page: &mut History, games: Vec<LichessGame>| {
        *page.core.synced.lock().expect("the games") = games;
        let script = page.script.clone();
        page.in_window(move |_, cx| {
            script.changed_elsewhere(cx, vec![ProfileArea::LichessGames]);
        });
        page.settle();
    };
    let first = lichess("synced01", "alice", "bob", Some("white"));
    save(&mut page, vec![first.clone()]);
    assert_eq!(page.listed().len(), 1);
    let read = page.script.count::<calls::GamePage>();
    let second = lichess("synced02", "alice", "carol", Some("white"));
    save(&mut page, vec![second, first]);
    assert_eq!(page.script.count::<calls::GamePage>(), read);
    assert_eq!(page.listed().len(), 1);

    *page.core.synced.lock().expect("the games") = Vec::new();
    page.click(("lichess-result", 3usize));
    assert!(page.listed().is_empty());
    page.click("lichess-clear-empty");
    assert_eq!(page.read(|page| page.lichess.result), "all");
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
        let Open::Pgn {
            pgn,
            opening:
                Opening {
                    ply: 3,
                    review: true,
                    orientation: Some(shakmaty::Color::White),
                    ..
                },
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
    page.click_label("Computer");
    assert_eq!(page.message(), None, "the other tab lists other games");
    page.click_label("Online");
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

fn board_games() -> Vec<PlayedGame> {
    let mut clock = played("clock", "clock", ("Top", "Bottom"), "*", 20, &[]);
    clock.clock_summary = Some("Bottom: 3 moves".into());
    vec![
        played("ann", "board", ("Ann", "Bo"), "1-0", 30, &ITALIAN),
        clock,
        played("cy", "board", ("Cy", "Di"), "0-1", 10, &SICILIAN),
    ]
}

#[gpui_kit::test]
fn an_empty_history_offers_a_game_to_play(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), Vec::new(), Vec::new());
    assert_eq!(page.source(), Source::Computer);
    assert!(page.listed().is_empty());
    assert!(!page.shows("history-export-all"), "nothing to export");
    page.click("history-play");
    page.click_label("Over the board");
    assert_eq!(page.source(), Source::Board);
    page.click("history-play");
    assert_eq!(page.opened(), ["Computer", "Local"]);
}

#[gpui_kit::test]
fn computer_games_are_listed_newest_first_and_filtered(cx: &mut gpui_kit::TestAppContext) {
    let mut games = computer_games();
    games.reverse();
    let mut page = open(cx, games, Vec::new(), Vec::new());
    assert_eq!(
        page.listed(),
        [
            "You vs Stockfish 5",
            "Komodo vs You",
            "You vs Stockfish 3",
            "You vs Stockfish 8",
            "You vs Stockfish 1"
        ]
    );
    page.click(("history-filter", 1usize));
    assert_eq!(page.listed(), ["You vs Stockfish 5"]);
    page.click(("history-filter", 2usize));
    assert_eq!(page.listed(), ["Komodo vs You"]);
    page.click(("history-filter", 3usize));
    assert_eq!(page.listed(), ["You vs Stockfish 3"]);
    page.click(("history-filter", 4usize));
    assert_eq!(page.listed(), ["You vs Stockfish 8", "You vs Stockfish 1"]);

    page.remove_played(&["lost", "drawn", "left", "on"]);
    page.click(("history-filter", 0usize));
    page.click(("history-filter", 2usize));
    assert_eq!(page.read(|page| page.filter), Filter::All);
    assert_eq!(page.listed(), ["You vs Stockfish 5"]);
}

#[gpui_kit::test]
fn board_games_filter_by_colour_and_clock_sessions_do_not_open(cx: &mut gpui_kit::TestAppContext) {
    let mut games = board_games();
    games.extend(computer_games());
    let mut page = open(cx, games, Vec::new(), Vec::new());
    page.click_label("Over the board");
    assert_eq!(page.listed(), ["Ann vs Bo", "Top vs Bottom", "Cy vs Di"]);
    page.click(("history-row", 1usize));
    assert_eq!(page.open_game(), None, "a clock session has no moves");
    page.click(("history-filter", 1usize));
    assert_eq!(page.listed(), ["Ann vs Bo"]);
    page.click(("history-filter", 2usize));
    assert_eq!(page.listed(), ["Cy vs Di"]);

    page.click_label("Computer");
    assert_eq!(page.read(|page| page.filter), Filter::All);
    assert_eq!(page.listed().len(), 5);
}

#[gpui_kit::test]
fn the_tab_and_filter_are_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut games = board_games();
    games.extend(computer_games());
    let mut page = open(cx, games, Vec::new(), Vec::new());
    page.click_label("Over the board");
    page.click(("history-filter", 1usize));
    let kept = |page: &mut History| {
        page.read_with(|_, cx| {
            let kept = kchess_ui_app::prefs::get(cx);
            (kept.history_source, kept.history_filter)
        })
    };
    assert_eq!(kept(&mut page), (Some(Source::Board), Some(Filter::White)));
    page.click_label("Computer");
    assert_eq!(kept(&mut page), (Some(Source::Computer), None));
}

#[gpui_kit::test]
fn the_search_finds_opponents_and_openings(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, computer_games(), Vec::new(), Vec::new());
    page.click_label("Search by opponent or opening");
    page.type_text("komodo");
    assert_eq!(page.listed(), ["Komodo vs You"]);
    page.press("secondary-a");
    page.type_text("Italian");
    assert_eq!(page.listed(), ["You vs Stockfish 5"]);

    page.click(("history-filter", 2usize));
    assert_eq!(page.listed(), ["You vs Stockfish 5"]);
    page.click(("history-filter", 1usize));
    page.press("secondary-a");
    page.type_text("Najdorf");
    assert!(page.listed().is_empty());
    assert!(!page.enabled("history-export-all"), "nothing to export");
    page.click("show-all");
    assert_eq!(page.listed().len(), 5);
    assert_eq!(page.read(|page| page.filter), Filter::All);
    assert_eq!(page.read(|page| page.search.clone()), "");
    let typed = page.read_with(|page, cx| page.search_input.read(cx).value().to_string());
    assert_eq!(typed, "");
    assert!(page.enabled("history-export-all"));
}

#[gpui_kit::test]
fn the_list_takes_twenty_games_a_page(cx: &mut gpui_kit::TestAppContext) {
    let games: Vec<PlayedGame> = (0..25)
        .map(|n| {
            let white = format!("W{n}");
            played(
                &format!("g{n}"),
                "board",
                (&white, "B"),
                "1-0",
                n,
                &SICILIAN,
            )
        })
        .collect();
    let mut page = open(cx, games, Vec::new(), Vec::new());
    page.click_label("Over the board");
    let first = page.listed();
    assert_eq!(first.len(), 20);
    assert_eq!(first[0], "W24 vs B", "newest first");
    page.scroll_to_end();
    page.click_label("Next page");
    assert_eq!(
        page.listed(),
        ["W4 vs B", "W3 vs B", "W2 vs B", "W1 vs B", "W0 vs B"]
    );
    page.click(("history-filter", 1usize));
    assert_eq!(page.read(|page| page.page), 0);
    assert_eq!(page.listed().len(), 20);
}

#[gpui_kit::test]
fn a_game_opens_steps_to_its_neighbours_and_closes(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, board_games(), Vec::new(), Vec::new());
    page.click_label("Over the board");
    page.click(("history-row", 0usize));
    assert_eq!(page.open_game().as_deref(), Some("ann"));
    assert_eq!(page.ply(), ITALIAN.len(), "at its last move");
    assert_eq!(
        page.actions(),
        [Action::AllGames, Action::Export, Action::Analyse]
    );
    assert!(!page.enabled("previous-game"), "the newest game");
    page.click("next-game");
    assert_eq!(page.open_game().as_deref(), Some("cy"), "past the clock");
    assert!(!page.enabled("next-game"), "the oldest game");
    page.click("previous-game");
    assert_eq!(page.open_game().as_deref(), Some("ann"));
    page.press("escape");
    assert_eq!(page.open_game(), None);

    page.click(("history-filter", 1usize));
    page.click(("history-row", 0usize));
    assert_eq!(page.open_game().as_deref(), Some("ann"));
    assert!(!page.enabled("previous-game") && !page.enabled("next-game"));
    page.press("escape");
    page.click(("history-filter", 0usize));
    page.click(("history-row", 2usize));
    page.step_back();
    assert_eq!(page.open_game(), None);
    page.click(("history-row", 2usize));
    page.on_page(|page, window, cx| page.act(Action::AllGames, window, cx));
    assert_eq!(page.open_game(), None);
    assert!(page.actions().is_empty());
}

#[gpui_kit::test]
fn an_open_game_is_gone_through_move_by_move(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, computer_games(), Vec::new(), Vec::new());
    page.click(("history-row", 0usize));
    page.click_label("Go to start");
    assert_eq!(page.ply(), 0);
    page.click_label("Next move");
    page.click_label("Next move");
    assert_eq!(page.ply(), 2);
    page.press("left");
    assert_eq!(page.ply(), 1);
    page.press("right");
    page.press("right");
    assert_eq!(page.ply(), 3);
    page.click_label("Previous move");
    assert_eq!(page.ply(), 2);
    page.click_label("Go to last move");
    assert_eq!(page.ply(), ITALIAN.len());

    let white_below = |page: &mut History| {
        page.drawn(|window, _| {
            use gpui_kit::test::TestQueryExt as _;
            let y = |label: &str| window.find_by_label(label).bounds().origin.y;
            y("a1, white rook") > y("a8, black rook")
        })
    };
    assert!(white_below(&mut page));
    page.click_label("Flip board");
    assert!(!white_below(&mut page));
    assert_eq!(page.ply(), ITALIAN.len(), "the move shown stays");
}

#[gpui_kit::test]
fn an_open_game_is_analysed_on_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, computer_games(), Vec::new(), Vec::new());
    page.click(("history-row", 0usize));
    page.click("open-analysis");
    page.on_page(|page, window, cx| page.act(Action::Analyse, window, cx));
    let opened = page.board.opened();
    assert_eq!(opened.len(), 2);
    for opened in opened.iter() {
        let Open::Pgn {
            pgn,
            opening:
                Opening {
                    ply: 0,
                    review: false,
                    ..
                },
            ..
        } = opened
        else {
            panic!("{opened:?}");
        };
        assert!(pgn.contains("[White \"You\"]"), "{pgn}");
        assert!(pgn.contains("[Event \"KChess computer game\"]"), "{pgn}");
        assert!(pgn.contains("3. Bc4"), "{pgn}");
    }
    drop(opened);
    page.step_back();
    page.on_page(|page, window, cx| page.act(Action::Analyse, window, cx));
    assert_eq!(page.board.opened().len(), 2);
}

#[gpui_kit::test]
fn the_games_listed_are_saved_as_one_pgn(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, board_games(), Vec::new(), Vec::new());
    let folder = tempfile::tempdir().expect("a folder");
    let chosen = folder.path().join("board.pgn");
    page.click_label("Over the board");
    page.click("history-export-all");
    let file = chosen.clone();
    page.app
        .cx()
        .simulate_new_path_selection(move |_| Some(file));
    page.settle();
    let saved = std::fs::read_to_string(&chosen).expect("the file");
    assert_eq!(
        saved
            .matches("[Event \"KChess over-the-board game\"]")
            .count(),
        2
    );
    assert!(!saved.contains("Top"), "the clock session is left out");
    assert_eq!(page.message(), None, "a notice says so");

    page.remove_played(&["ann", "cy"]);
    assert_eq!(page.listed(), ["Top vs Bottom"]);
    assert!(!page.enabled("history-export-all"));
    page.on_page(|page, window, cx| page.export_shown(window, cx));
    assert!(
        !page.app.cx().did_prompt_for_new_path(),
        "nothing to save, nowhere asked"
    );
}

#[gpui_kit::test]
fn a_game_without_a_pgn_says_its_export_failed(cx: &mut gpui_kit::TestAppContext) {
    let mut broken = played("broken", "board", ("Ann", "Bo"), "1-0", 5, &[]);
    broken.setup.fen = "8/8/8/8/8/8/8/8 w - - 0 1".into();
    let mut page = open(cx, vec![broken], Vec::new(), Vec::new());
    page.click_label("Over the board");
    page.click(("history-row", 0usize));
    page.click("export-open");
    assert!(!page.app.cx().did_prompt_for_new_path(), "nowhere to ask");
    assert_eq!(page.message().as_deref(), Some("Export failed"));
    page.click("open-analysis");
    assert!(page.board.opened().is_empty());
}

#[gpui_kit::test]
fn a_clock_session_copies_its_summary(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, board_games(), Vec::new(), Vec::new());
    page.click_label("Over the board");
    page.click("actions-clock");
    assert!(page.shows_label("Delete"));
    page.click_label("Copy summary");
    let copied = page
        .app
        .cx()
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("the summary");
    assert_eq!(
        copied,
        "Top / Bottom\nAbandoned\nBottom: 3 moves\nTime control: 300+3"
    );
    assert_eq!(page.message(), None, "a notice says so, not the page");
}

#[gpui_kit::test]
fn the_open_game_closes_once_deleted(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, computer_games(), Vec::new(), Vec::new());
    page.click(("history-row", 1usize));
    assert_eq!(page.open_game().as_deref(), Some("lost"));
    page.remove_played(&["drawn"]);
    assert_eq!(
        page.open_game().as_deref(),
        Some("lost"),
        "another game went"
    );
    page.remove_played(&["lost"]);
    assert_eq!(page.open_game(), None);
}

#[gpui_kit::test]
fn a_refused_write_is_shown_until_one_goes_through(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, computer_games(), Vec::new(), Vec::new());
    page.script
        .fail::<calls::RemoveArchivedGame>("the profile is read-only");
    page.click("actions-won");
    page.click_label("Delete");
    let error = |page: &mut History| {
        page.read_with(|_, cx| cx.global::<PlayedHandle>().0.read(cx).error.clone())
    };
    assert_eq!(
        error(&mut page).as_deref(),
        Some("the profile is read-only")
    );
    page.after_animations();
    page.click("undo-delete-game");
    assert_eq!(error(&mut page), None, "the next write went through");
}

#[gpui_kit::test]
fn a_swipe_back_closes_the_game_and_forward_reopens_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, computer_games(), Vec::new(), Vec::new());
    let can =
        |page: &mut History, direction| page.read_with(|page, cx| page.can_step(direction, cx));
    assert!(!can(&mut page, -1) && !can(&mut page, 1));
    page.click(("history-row", 2usize));
    assert!(can(&mut page, -1));
    page.on_page(|page, window, cx| page.step(-1, window, cx));
    assert_eq!(page.open_game(), None);
    assert!(can(&mut page, 1));
    page.on_page(|page, window, cx| page.step(1, window, cx));
    assert_eq!(page.open_game().as_deref(), Some("drawn"));
    assert!(!can(&mut page, 1), "nothing to redo");
}

#[gpui_kit::test]
fn a_game_followed_from_an_open_online_game_leaves_one_step_back(
    cx: &mut gpui_kit::TestAppContext,
) {
    use kchess_ui_nav::link::follow;
    let online = lichess("synced01", "alice", "bob", Some("white"));
    let accounts = vec![account("alice", false)];
    let mut page = open(cx, computer_games(), accounts, vec![online.clone()]);
    page.in_window(|window, cx| follow(Link::LichessGame(Box::new(online)), window, cx));
    assert_eq!(page.open_lichess().as_deref(), Some("synced01"));
    page.in_window(|window, cx| follow(Link::PlayedGame("won".into()), window, cx));
    assert_eq!(page.open_game().as_deref(), Some("won"));
    page.on_page(|page, window, cx| page.step(-1, window, cx));
    assert_eq!(page.open_game(), None);
    assert!(!page.read_with(|page, cx| page.can_step(-1, cx)));
    page.on_page(|page, window, cx| page.step(1, window, cx));
    assert_eq!(page.open_game().as_deref(), Some("won"));
}

#[gpui_kit::test]
fn other_pages_open_history_at_what_they_asked(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_nav::link::follow;
    let mut games = board_games();
    games.extend(computer_games());
    let mut page = open(cx, games, Vec::new(), Vec::new());
    page.in_window(|window, cx| follow(Link::PlayedGame("cy".into()), window, cx));
    assert_eq!(
        (page.source(), page.open_game().as_deref()),
        (Source::Board, Some("cy"))
    );
    page.in_window(|window, cx| follow(Link::PlayedGame("won".into()), window, cx));
    assert_eq!(
        (page.source(), page.open_game().as_deref()),
        (Source::Computer, Some("won"))
    );
    page.step_back();
    page.in_window(|window, cx| follow(Link::PlayedGame("clock".into()), window, cx));
    assert_eq!((page.source(), page.open_game()), (Source::Board, None));
    page.in_window(|window, cx| follow(Link::PlayedGame("gone".into()), window, cx));
    assert_eq!(page.source(), Source::Board, "nothing to show");

    page.in_window(crate::open_lichess);
    assert_eq!(page.source(), Source::Lichess);
    page.in_window(|window, cx| follow(Link::LichessAccount("alice".into()), window, cx));
    assert_eq!(page.asked().account.as_deref(), Some("alice"));
    let game = lichess("lichess1", "alice", "bob", Some("white"));
    page.in_window(|window, cx| follow(Link::LichessGame(Box::new(game)), window, cx));
    assert_eq!(page.open_lichess().as_deref(), Some("lichess1"));
    let followed: Vec<String> = page
        .opened()
        .iter()
        .map(|link| link.split('(').next().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        followed,
        [
            "History:PlayedGame",
            "History:PlayedGame",
            "History:PlayedGame",
            "History:PlayedGame",
            "History:LichessGames",
            "History:LichessAccount",
            "History:LichessGame"
        ]
    );
    let places = page.read_with(|_, cx| HistoryPage::places(cx).len());
    assert_eq!(places, 1);
}

#[gpui_kit::test]
fn with_no_synced_games_the_online_tab_offers_ways_to_get_some(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), Vec::new(), Vec::new());
    page.click_label("Online");
    assert!(!page.shows("lichess-sync"));
    page.click("lichess-follow");
    page.click("history-chesscom");
    page.click("lichess-analyse");
    assert_eq!(
        page.opened(),
        ["Friends", "Settings", "Settings:Accounts", "Analysis"]
    );
    assert!(page.actions().is_empty());

    page.script.on::<calls::SyncGames>({
        let core = page.core.clone();
        move |_| Ok(core.data())
    });
    page.set_accounts(vec![account("alice", false)]);
    assert!(!page.shows("lichess-follow"));
    assert_eq!(page.actions(), [Action::Sync]);
    let held = page.script.hold::<calls::SyncGames>();
    page.click("lichess-sync");
    assert!(!page.enabled("lichess-sync"), "a sync is running");
    assert!(page.actions().is_empty());
    held.release();
    page.settle();
    assert!(page.enabled("lichess-sync"));
    assert_eq!(page.script.calls::<calls::SyncGames>(), [vec![json!(null)]]);
}

#[gpui_kit::test]
fn synced_games_are_filtered_and_cleared(cx: &mut gpui_kit::TestAppContext) {
    let synced = vec![
        lichess("lichess1", "alice", "bob", Some("white")),
        lichess("lichess2", "alice", "carol", Some("black")),
        lichess("lichess3", "dave", "erin", None),
    ];
    let accounts = vec![account("alice", false), account("dave", false)];
    let mut page = open(cx, Vec::new(), accounts, synced);
    page.click_label("Online");
    assert_eq!(
        page.listed(),
        [
            "Game against bob",
            "Game against carol",
            "Game against erin"
        ]
    );
    let first = GamePageQuery::new(GamePageQueryFields {
        limit: 20,
        ..Default::default()
    })
    .expect("a page query");
    assert_eq!(page.asked(), first);
    let reviewed = page.read(|page| page.lichess.summaries.get("lichess1").is_some());
    assert!(reviewed, "the reviews are read with the games");

    page.click(("lichess-result", 1usize));
    assert_eq!(page.asked().result, Some(GameResultFilter::Win));
    page.choose("Rated or casual", 1);
    assert_eq!(page.asked().rated, Some(true));
    page.choose("Rated or casual", 1);
    assert_eq!(page.asked().rated, Some(false));
    page.choose("Account", 1);
    assert_eq!(page.asked().account.as_deref(), Some("alice"));
    page.click_label("Search by opponent or opening");
    page.type_text("bob");
    let asked = page.asked();
    assert_eq!(asked.search.as_deref(), Some("bob"));
    assert_eq!(asked.offset, 0);
    assert_eq!(page.actions(), [Action::Sync, Action::ClearFilters]);

    page.script.on::<calls::SyncGames>({
        let core = page.core.clone();
        move |_| Ok(core.data())
    });
    page.on_page(|page, window, cx| page.act(Action::Sync, window, cx));
    assert_eq!(
        page.script.calls::<calls::SyncGames>(),
        [vec![json!("alice")]]
    );

    page.click("lichess-clear");
    assert_eq!(page.asked(), first);
    let typed = page.read_with(|page, cx| page.lichess.search_input.read(cx).value().to_string());
    assert_eq!(typed, "");
    assert!(!page.shows("lichess-clear"));
}

#[gpui_kit::test]
fn synced_games_are_paged(cx: &mut gpui_kit::TestAppContext) {
    let synced = vec![lichess("lichess1", "alice", "bob", Some("white"))];
    let mut page = open(cx, Vec::new(), vec![account("alice", false)], synced);
    page.core.set_total(45);
    page.click_label("Online");
    page.click_label("Next page");
    assert_eq!((page.asked().offset, page.asked().limit), (20, 20));
    page.click_label("Next page");
    assert_eq!(page.asked().offset, 40);
    page.choose("Games per page", 3);
    assert_eq!((page.asked().offset, page.asked().limit), (0, 50));
    page.click_label("Next page");
    assert_eq!(
        page.read(|page| page.lichess.page),
        0,
        "no page past the last"
    );

    page.core.set_total(120);
    page.on_page(|page, _, cx| page.load_lichess(cx));
    page.click_label("Next page");
    page.click_label("Next page");
    assert_eq!(page.asked().offset, 100);
    page.core.set_total(30);
    page.on_page(|page, _, cx| page.load_lichess(cx));
    assert_eq!(page.read(|page| page.lichess.page), 0);
    assert_eq!(page.asked().offset, 0, "the last page there is");
}

#[gpui_kit::test]
fn a_swipe_back_closes_the_synced_game_and_forward_reopens_it(cx: &mut gpui_kit::TestAppContext) {
    let synced = vec![lichess("lichess1", "alice", "bob", Some("white"))];
    let mut page = open(cx, Vec::new(), vec![account("alice", false)], synced);
    page.click_label("Online");
    page.click(("lichess-game", 0usize));
    page.on_page(|page, window, cx| page.step(-1, window, cx));
    assert_eq!(page.open_lichess(), None);
    assert!(page.read_with(|page, cx| page.can_step(1, cx)));
    page.on_page(|page, window, cx| page.step(1, window, cx));
    assert_eq!(page.open_lichess().as_deref(), Some("lichess1"));
}

#[gpui_kit::test]
fn a_chesscom_player_is_chosen_and_synced(cx: &mut gpui_kit::TestAppContext) {
    let synced = vec![lichess("lichess1", "alice", "bob", Some("white"))];
    let mut page = open(cx, Vec::new(), Vec::new(), synced);
    *page.core.chesscom.lock().expect("the players") = vec![ChesscomAccount {
        username: "hikaru".into(),
        added_at: 0,
        last_synced_at: None,
    }];
    page.script
        .answer::<calls::SyncChesscomGames>(Vec::new())
        .on::<calls::SyncGames>({
            let core = page.core.clone();
            move |_| Ok(core.data())
        });
    page.set_accounts(Vec::new());
    page.click_label("Online");
    assert!(!page.shows_label("Account"), "one account");
    assert_eq!(page.actions(), [Action::Sync]);

    page.set_accounts(vec![account("alice", false)]);
    assert!(page.shows_label("Account"));
    page.choose("Account", 2);
    assert_eq!(page.asked().account.as_deref(), Some("hikaru@chess.com"));
    page.click("lichess-sync");
    assert_eq!(
        page.script.calls::<calls::SyncChesscomGames>(),
        [vec![json!("hikaru")]]
    );
    assert_eq!(page.script.count::<calls::SyncGames>(), 0);
}

#[gpui_kit::test]
fn bookmarks_are_listed_opened_and_removed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), Vec::new(), Vec::new());
    assert!(!page.shows_label("Bookmarks"));
    page.set_accounts(vec![account("alice", true)]);
    let marked = vec![
        lichess("bookmrk1", "alice", "bob", Some("white")),
        lichess("bookmrk2", "alice", "carol", None),
    ];
    page.script
        .answer::<calls::BookmarkedGames>(Reply::Done(marked))
        .answer::<calls::SetBookmark>(Reply::Done(true));
    page.click_label("Bookmarks");
    assert_eq!(
        page.script.calls::<calls::BookmarkedGames>(),
        [vec![json!("alice")]]
    );
    assert_eq!(page.listed(), ["Game against bob", "Game against carol"]);
    page.click(("history-bookmark", 1usize));
    assert_eq!(
        *page.board.opened(),
        [Open::Exported {
            id: "bookmrk2".into(),
            white: "alice".into(),
            black: "carol".into(),
            orientation: shakmaty::Color::White,
        }]
    );
    page.click_label("Remove the bookmark of the game against bob");
    assert_eq!(
        page.script.calls::<calls::SetBookmark>(),
        [vec![json!("alice"), json!("bookmrk1"), json!(false)]]
    );
    assert_eq!(page.listed(), ["Game against carol"]);
}

#[gpui_kit::test]
fn an_open_game_is_bookmarked(cx: &mut gpui_kit::TestAppContext) {
    let synced = vec![lichess("lichess1", "alice", "bob", Some("white"))];
    let mut page = open(cx, Vec::new(), vec![account("alice", true)], synced);
    page.script
        .answer::<calls::BookmarkedGames>(Reply::Done(Vec::new()))
        .answer::<calls::SetBookmark>(Reply::Done(true));
    page.click_label("Online");
    page.click(("lichess-game", 0usize));
    assert_eq!(page.label("lichess-bookmark").as_deref(), Some("Bookmark"));
    page.click("lichess-bookmark");
    assert_eq!(
        page.label("lichess-bookmark").as_deref(),
        Some("Bookmarked")
    );
    page.click("lichess-bookmark");
    assert_eq!(page.label("lichess-bookmark").as_deref(), Some("Bookmark"));
    let set: Vec<serde_json::Value> = page
        .script
        .calls::<calls::SetBookmark>()
        .into_iter()
        .map(|call| call[2].clone())
        .collect();
    assert_eq!(set, [json!(true), json!(false)]);

    page.script.fail::<calls::SetBookmark>("Lichess is down");
    page.click("lichess-bookmark");
    assert_eq!(page.label("lichess-bookmark").as_deref(), Some("Bookmark"));
    assert!(page.enabled("lichess-bookmark"), "free to try again");
}

#[gpui_kit::test]
fn bookmarks_that_cannot_be_read_say_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), vec![account("alice", true)], Vec::new());
    page.script
        .answer::<calls::BookmarkedGames>(Reply::NeedsReconnect);
    page.click_label("Bookmarks");
    assert!(page.shows("bookmarks-reconnect"));

    page.script
        .answer::<calls::BookmarkedGames>(Reply::Done(Vec::new()));
    page.sign_in_again("bookmarks-reconnect");
    assert!(!page.shows("bookmarks-reconnect"));

    page.script
        .answer::<calls::BookmarkedGames>(Reply::NeedsReconnect);
    page.on_page(|page, _, cx| page.load_bookmarks(cx));
    assert!(page.shows("bookmarks-reconnect"));

    page.script
        .fail::<calls::BookmarkedGames>("Lichess is down");
    page.on_page(|page, _, cx| page.load_bookmarks(cx));
    assert!(!page.shows("bookmarks-reconnect"));
    let error = page.read(|page| {
        page.bookmarks
            .loading
            .error()
            .map(|error| error.to_string())
    });
    assert_eq!(error.as_deref(), Some("Lichess is down"));

    page.script
        .answer::<calls::BookmarkedGames>(Reply::Done(Vec::new()));
    let held = page.script.hold::<calls::BookmarkedGames>();
    page.on_page(|page, _, cx| page.load_bookmarks(cx));
    assert!(page.shows("history-bookmarks-loading"));
    held.release();
    page.settle();
    assert!(!page.shows("history-bookmarks-loading"));
    assert_eq!(
        page.read(|page| page.bookmarks.games.clone()),
        Some(Vec::new())
    );

    page.in_window(|_, cx| kchess_ui_app::network::go_offline(cx));
    let before = page.script.count::<calls::BookmarkedGames>();
    page.on_page(|page, _, cx| page.load_bookmarks(cx));
    assert_eq!(
        page.script.count::<calls::BookmarkedGames>(),
        before,
        "not asked offline"
    );
    assert!(!page.read(|page| page.bookmarks.loading.busy()));
    assert!(page.listed().is_empty());
}

#[gpui_kit::test]
fn account_games_left_unanswered_load_once_lichess_answers_again(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, Vec::new(), vec![account("alice", true)], Vec::new());
    page.script
        .fail_as::<calls::BookmarkedGames>(ErrorKind::Offline)
        .fail_as::<calls::ImportedGames>(ErrorKind::TimedOut);
    page.click_label("Bookmarks");
    page.click("bookmarks-retry");
    assert_eq!(page.script.count::<calls::BookmarkedGames>(), 2);
    page.when_lichess_answers_again(|script| {
        script.answer::<calls::BookmarkedGames>(Reply::Done(Vec::new()));
    });
    assert!(!page.shows("bookmarks-retry"));
    assert_eq!(page.script.count::<calls::BookmarkedGames>(), 3);
    assert_eq!(page.script.count::<calls::ImportedGames>(), 0);
    assert!(!page.waits_for_lichess());

    page.click_label("Imported");
    page.when_lichess_answers_again(|script| {
        script.answer::<calls::ImportedGames>(Reply::Done(Vec::new()));
    });
    assert_eq!(page.script.count::<calls::ImportedGames>(), 2);
    assert_eq!(page.script.count::<calls::BookmarkedGames>(), 3);
}

#[gpui_kit::test]
fn bookmarks_opened_offline_load_once_lichess_answers(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), vec![account("alice", true)], Vec::new());
    page.in_window(|_, cx| kchess_ui_app::network::go_offline(cx));
    page.click_label("Bookmarks");
    assert_eq!(page.script.count::<calls::BookmarkedGames>(), 0);
    page.in_window(|_, cx| kchess_ui_app::network::init(cx));
    page.when_lichess_answers_again(|script| {
        script.answer::<calls::BookmarkedGames>(Reply::Done(Vec::new()));
    });
    assert_eq!(page.script.count::<calls::BookmarkedGames>(), 1);
}

#[gpui_kit::test]
fn imported_games_are_listed_and_open_on_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), vec![account("alice", true)], Vec::new());
    let uploaded: UploadedGame = serde_json::from_value(json!({
        "white": "Ann", "black": "Bo", "result": "1-0", "event": "Club",
        "date": "2026.??.??", "pgn": "1. e4 e5 1-0",
    }))
    .expect("an imported game");
    page.script
        .answer::<calls::ImportedGames>(Reply::Done(vec![uploaded]));
    page.click_label("Imported");
    assert_eq!(
        page.script.calls::<calls::ImportedGames>(),
        [vec![json!("alice")]]
    );
    assert_eq!(page.listed(), ["Ann – Bo"]);
    page.click(("history-imported", 0usize));
    assert_eq!(*page.board.opened(), [Open::Import("1. e4 e5 1-0".into())]);

    page.script
        .answer::<calls::ImportedGames>(Reply::NeedsReconnect);
    page.on_page(|page, _, cx| page.load_imported(cx));
    assert!(page.shows("imported-reconnect"));
    assert!(page.listed().is_empty());

    page.script
        .answer::<calls::ImportedGames>(Reply::Done(Vec::new()));
    page.sign_in_again("imported-reconnect");
    assert!(!page.shows("imported-reconnect"));
}

#[gpui_kit::test]
fn bookmarks_follow_the_account_that_plays(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), vec![account("alice", true)], Vec::new());
    page.script
        .answer::<calls::BookmarkedGames>(Reply::Done(Vec::new()))
        .answer::<calls::ImportedGames>(Reply::Done(Vec::new()));
    page.click_label("Imported");
    page.click_label("Bookmarks");
    page.set_accounts(vec![account("bob", true)]);
    let first_arguments = |calls: Vec<Vec<serde_json::Value>>| -> Vec<serde_json::Value> {
        calls.into_iter().map(|call| call[0].clone()).collect()
    };
    let bookmarks = first_arguments(page.script.calls::<calls::BookmarkedGames>());
    assert_eq!(bookmarks, [json!("alice"), json!("bob")]);
    let imported = first_arguments(page.script.calls::<calls::ImportedGames>());
    assert_eq!(imported, [json!("alice"), json!("bob")]);

    page.set_accounts(vec![account("bob", false)]);
    assert_eq!(page.source(), Source::Lichess);
    assert!(!page.shows_label("Bookmarks"));
}

#[test]
fn games_against_the_computer_filter_by_your_result_and_others_by_colour() {
    let of = |source| -> Vec<Filter> {
        filters(source)
            .into_iter()
            .map(|(filter, _)| filter)
            .collect()
    };
    assert!(of(Source::Computer).contains(&Filter::Win));
    assert!(!of(Source::Computer).contains(&Filter::White));
    assert!(of(Source::Board).contains(&Filter::White));
    assert!(!of(Source::Board).contains(&Filter::Loss));
    assert_eq!(filters(Source::Board)[0], (Filter::All, "All"));
}

#[test]
fn the_list_takes_a_page_per_twenty_games_and_one_when_empty() {
    assert_eq!(page_count(0), 1);
    assert_eq!(page_count(20), 1);
    assert_eq!(page_count(21), 2);
    assert_eq!(page_count(60), 3);
}

#[test]
fn stepping_through_games_skips_clock_sessions() {
    let games = [
        saved("a", "computer", json!({})),
        saved("clock", "clock", json!({})),
        saved("b", "board", json!({})),
    ];
    let listed: Vec<&PlayedGame> = games.iter().collect();
    assert_eq!(neighbour_at(&listed, "a", 1), Some(2));
    assert_eq!(neighbour_at(&listed, "b", -1), Some(0));

    assert_eq!(neighbour_at(&listed, "a", -1), None);
    assert_eq!(neighbour_at(&listed, "b", 1), None);
    assert_eq!(neighbour_at(&listed, "gone", 1), None);
}

#[test]
fn a_game_still_on_says_nothing_under_its_opponent() {
    let on = saved("g", "computer", json!({ "result": "*", "finished": false }));
    assert_eq!(details(&on), "");
    let left = saved(
        "g",
        "computer",
        json!({ "result": "*", "reason": "Abandoned" }),
    );
    assert_eq!(details(&left), "Abandoned");
    assert_eq!(details(&saved("g", "computer", json!({}))), "Checkmate");
}

#[test]
fn a_clock_session_says_its_summary_or_how_it_ended() {
    let summed = saved(
        "c",
        "clock",
        json!({ "clockSummary": "Bottom: 3 moves", "reason": "Clock session" }),
    );
    assert_eq!(details(&summed), "Bottom: 3 moves");
    let bare = saved("c", "clock", json!({ "reason": "Clock session" }));
    assert_eq!(details(&bare), "Clock session");
}

#[test]
fn each_saved_game_ends_for_its_player_or_by_colour() {
    let moves: Vec<&str> = ["e2e4", "e7e5"].repeat(40);
    let game = |source: &str, white: &str, black: &str, result: &str, finished: bool| {
        serde_json::from_value::<PlayedGame>(json!({
            "id": "g", "source": source, "white": white, "black": black, "result": result,
            "finished": finished, "reason": "-", "startedAt": 1, "updatedAt": 2,
            "timeControl": "-", "moves": moves,
            "setup": { "variant": "standard", "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1" },
        }))
        .expect("a played game")
    };
    use shakmaty::Color::{Black, White};
    let games = [
        (game("clock", "A", "B", "*", true), "clock", None),
        (
            game("computer", "You", "Stockfish", "*", false),
            "ongoing",
            Some(White),
        ),
        (
            game("computer", "You", "Stockfish", "*", true),
            "unfinished",
            Some(White),
        ),
        (
            game("computer", "You", "Stockfish", "1/2-1/2", true),
            "draw",
            Some(White),
        ),
        (
            game("computer", "You", "Stockfish", "1-0", true),
            "win",
            Some(White),
        ),
        (
            game("computer", "You", "Stockfish", "0-1", true),
            "loss",
            Some(White),
        ),
        (
            game("computer", "Stockfish", "You", "1-0", true),
            "loss",
            Some(Black),
        ),
        (
            game("computer", "Stockfish", "You", "0-1", true),
            "win",
            Some(Black),
        ),
        (game("board", "Ann", "Bo", "1-0", true), "white", None),
        (game("board", "Ann", "Bo", "0-1", true), "black", None),
    ];
    for (whole, expected, side) in &games {
        assert_eq!(whole.outcome(), *expected, "{whole:?}");
        assert_eq!(whole.player_side(), *side, "{whole:?}");
    }
}

#[test]
fn time_controls_read_in_minutes() {
    assert_eq!(time_label("-"), "∞");
    assert_eq!(time_label("300+3"), "5+3");
    assert_eq!(time_label("180+2 / 600+2"), "3+2 / 10+2");
    assert_eq!(time_label("90+0"), "1.5+0");

    assert_eq!(time_label("30+0"), "½+0");
}

#[gpui_kit::test]
fn the_list_turns_oldest_first_and_keeps_to_a_period(cx: &mut gpui_kit::TestAppContext) {
    let mut games = computer_games();
    let now = kchess_ui::dates::now_millis() as u64;
    games.push(played(
        "today",
        "computer",
        ("You", "Stockfish 2"),
        "1-0",
        now - 1000,
        &ITALIAN,
    ));
    let mut page = open(cx, games, Vec::new(), Vec::new());
    assert_eq!(
        page.listed().first().map(String::as_str),
        Some("You vs Stockfish 2")
    );
    page.click("history-order");
    assert_eq!(
        page.listed().first().map(String::as_str),
        Some("You vs Stockfish 1")
    );
    page.click("history-period");
    page.click_label("Today");
    assert_eq!(page.listed(), ["You vs Stockfish 2"]);
    page.click("history-period");
    page.click_label("Any time");
    assert_eq!(page.listed().len(), 6);
}

#[gpui_kit::test]
fn the_games_listed_are_deleted_together_and_undone(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, computer_games(), Vec::new(), Vec::new());
    page.click(("history-filter", 4usize));
    page.click("history-delete-listed");
    page.click("ok");
    page.after_animations();
    assert_eq!(
        page.played_ids(),
        ["won", "lost", "drawn", "on"],
        "the game still on stays"
    );
    page.click("undo-delete-games");
    assert_eq!(page.played_ids(), ["won", "lost", "drawn", "left", "on"]);
}

#[gpui_kit::test]
fn show_all_games_leaves_the_period_too(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, computer_games(), Vec::new(), Vec::new());
    page.click("history-period");
    page.click_label("Today");
    assert!(page.listed().is_empty());
    page.click("show-all");
    assert_eq!(page.listed().len(), 5);
}

#[gpui_kit::test]
fn each_empty_account_list_says_what_it_holds(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), vec![account("alice", true)], Vec::new());
    page.script
        .answer::<calls::BookmarkedGames>(Reply::Done(Vec::new()))
        .answer::<calls::ImportedGames>(Reply::Done(Vec::new()));
    page.click_label("Bookmarks");
    assert!(page.says("Games you mark on Lichess are listed here."));
    page.click_label("Imported");
    assert!(!page.says("Games you mark on Lichess are listed here."));
    assert!(page.says("Games you import on Lichess are listed here."));
}
