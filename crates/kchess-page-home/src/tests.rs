use gpui_kit::{Pixels, px};
use serde_json::json;

use kchess_contracts::calls;
use kchess_contracts::types::{
    AppData, CachedProfile, GameLibraryOverview, GamePage, Library, LichessGame, LichessUser,
    PlayedGame, ProfileArea, PuzzleCard, RatingSeries, RunCard, SessionDocument,
};
use kchess_ui_app::fixtures;
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::page::{PageAction as _, PageView as _};

use super::{Action, HomePage};

type Home = PageWindow<HomePage>;

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn game(id: &str, source: &str, variant: &str, started_at: u64) -> PlayedGame {
    serde_json::from_value(json!({
        "id": id, "source": source, "white": "Ann", "black": "Bo",
        "result": "1-0", "finished": true, "reason": "-", "startedAt": started_at,
        "updatedAt": started_at, "timeControl": "-", "moves": ["e2e4", "e7e5", "g1f3"],
        "setup": { "variant": variant, "fen": START },
    }))
    .expect("a played game")
}

fn against_the_computer(id: &str, started_at: u64) -> PlayedGame {
    serde_json::from_value(json!({
        "id": id, "source": "computer", "white": "Stockfish", "black": "You",
        "result": "0-1", "finished": true, "reason": "-", "startedAt": started_at,
        "updatedAt": started_at, "timeControl": "-", "moves": ["e2e4", "e7e5"],
        "setup": { "variant": "standard", "fen": START },
    }))
    .expect("a played game")
}

fn board_fen(page: &HomePage, cx: &gpui_kit::App) -> Option<String> {
    let (_, board) = page.board.as_ref()?;
    Some(board.read(cx).state().fen.clone())
}

fn app_data(accounts: &[(&str, bool)]) -> AppData {
    let accounts = accounts
        .iter()
        .map(|(username, connected)| fixtures::account(username, *connected));
    fixtures::app_data(accounts.collect())
}

fn fresh_profile(script: &Script) {
    script
        .answer::<calls::LoadData>(app_data(&[]))
        .answer::<calls::Usage>(Default::default())
        .answer::<calls::ChesscomAccounts>(Vec::new())
        .answer::<calls::LoginChecks>(Vec::new())
        .answer::<calls::Session>(None)
        .answer::<calls::PracticeLibrary>(Library::default())
        .answer::<calls::RunSchedule>(Vec::new())
        .answer::<calls::PuzzleSchedule>(Vec::new())
        .answer::<calls::SetViewPreference>(());
}

fn lichess_game(id: &str, account: &str, opponent: &str) -> LichessGame {
    serde_json::from_value(json!({
        "id": id, "account": account, "opponent": opponent, "color": "white",
        "createdAt": 1_700_000_000_000_i64, "lastMoveAt": 1_700_000_600_000_i64, "rated": true,
        "speed": "blitz", "perf": "blitz", "status": "mate", "winner": "white",
        "moves": "e4 e5 Qh5 Nc6 Bc4 Nf6 Qxf7#",
    }))
    .expect("a synced game")
}

fn profile(blitz: i64) -> LichessUser {
    serde_json::from_value(json!({
        "username": "alice",
        "perfs": {
            "blitz": { "rating": blitz, "games": 900, "prog": 12 },
            "rapid": { "rating": 1700, "games": 300, "prog": -5 },
            "puzzle": { "rating": 2000, "games": 40 },
        },
        "count": { "all": 1200, "win": 600, "loss": 500, "draw": 100 },
    }))
    .expect("a profile")
}

fn lichess_activity(script: &Script, games: Vec<LichessGame>) {
    let total = i64::try_from(games.len()).expect("a count");
    script
        .answer::<calls::GameLibraryOverview>(GameLibraryOverview {
            by_account: Default::default(),
            versus: Default::default(),
        })
        .answer::<calls::GamePage>(GamePage { games, total })
        .answer::<calls::GameRatingHistory>(Vec::new())
        .answer::<calls::CachedProfile>(CachedProfile {
            profile: Some(profile(1500)),
            rating_history: Some(Vec::new()),
            profile_fetched_at: None,
        })
        .answer::<calls::Profile>(profile(1510))
        .answer::<calls::RatingHistory>(Vec::new());
}

fn signed_in(script: &Script) {
    script
        .answer::<calls::LoadData>(app_data(&[("alice", true)]))
        .answer::<calls::AccountKid>(kchess_contracts::types::Reply::Done(false));
}

fn wide() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(px(1400.), px(1000.))
}

fn open_sized(
    cx: &mut gpui_kit::TestAppContext,
    size: gpui_kit::Size<Pixels>,
    games: Vec<PlayedGame>,
    setup: impl FnOnce(&Script),
) -> Home {
    let (mut app, script) = Started::scripted(cx);
    fresh_profile(&script);
    setup(&script);
    app.with_window(|_, cx| {
        let library = Library {
            games,
            ..Default::default()
        };
        kchess_ui_app::played::init(&library, cx);
    });
    let mut home = PageWindow::open(app, script, size, HomePage::new);
    home.show();
    home
}

fn open(
    cx: &mut gpui_kit::TestAppContext,
    games: Vec<PlayedGame>,
    setup: impl FnOnce(&Script),
) -> Home {
    open_sized(cx, wide(), games, setup)
}

fn unfinished(moves: &[&str]) -> SessionDocument {
    let host = kchess_domain::games::Host {
        now: 0.,
        allowed: true,
        ready: false,
    };
    let saved = kchess_contracts::types::ComputerSession {
        moves: moves.iter().map(ToString::to_string).collect(),
        ..Default::default()
    };
    let game =
        kchess_domain::games::computer::ComputerGame::resume(Some(saved), &host).expect("a game");
    SessionDocument::Computer(game.session(0.))
}

fn actions(home: &mut Home) -> Vec<Action> {
    home.read_with(|page, cx| page.actions(cx))
}

fn state(home: &mut Home) -> Vec<String> {
    home.read(|page| {
        page.continue_game
            .as_ref()
            .map(|(game, _)| game.state.clone())
            .unwrap_or_default()
    })
}

fn shows_empty(home: &mut Home) -> bool {
    let activity = home
        .read(|page| page.activity.as_ref().map(|(_, view)| view.clone()))
        .expect("an activity");
    home.read_with(|_, cx| activity.read(cx).shows_empty())
}

fn act(home: &mut Home, action: Action) {
    let page = home.page.clone();
    home.in_window(move |window, cx| {
        <HomePage as kchess_ui_nav::page::PageView>::act(&page, action, window, cx)
    });
}

#[gpui_kit::test]
fn the_last_game_and_the_recent_ones_open_in_history(cx: &mut gpui_kit::TestAppContext) {
    let games = vec![
        game("old", "board", "standard", 1),
        game("clock", "clock", "standard", 9),
        against_the_computer("last", 5),
    ];
    let mut home = open(cx, games, |_| {});
    assert!(home.shows("home-review"));
    assert!(home.shows("home-play"), "a new game, not one to continue");
    assert_eq!(home.label("home-board").as_deref(), Some("Stockfish"));
    let fen = home.read_with(board_fen).expect("a board");
    assert!(fen.starts_with("rnbqkbnr/pppp1ppp/8/4p3/4P3/"), "{fen}");
    assert_eq!(
        home.read_with(|page, cx| page
            .board
            .as_ref()
            .map(|(_, board)| { board.read(cx).state().orientation })),
        Some(shakmaty::Color::Black),
        "seen from your side"
    );

    assert_eq!(
        home.label(("home-game", 0usize)).as_deref(),
        Some("Stockfish vs You")
    );
    assert_eq!(
        home.label(("home-game", 1usize)).as_deref(),
        Some("Ann vs Bo")
    );
    assert!(
        !home.shows(("home-game", 2usize)),
        "the clock's session is no game"
    );

    home.click("home-board");
    home.click("home-review");
    home.click(("home-game", 1usize));
    home.click("home-view-all");
    assert_eq!(
        home.opened(),
        [
            r#"History:PlayedGame("last")"#,
            r#"History:PlayedGame("last")"#,
            r#"History:PlayedGame("old")"#,
            "History",
        ]
    );
    assert_eq!(actions(&mut home), [Action::Review]);
    assert_eq!(Action::Review.info().label, "Review last game");
}

#[gpui_kit::test]
fn an_unfinished_game_is_continued(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, vec![game("old", "board", "standard", 1)], |script| {
        script.answer::<calls::Session>(Some(unfinished(&["e2e4", "e7e5"])));
    });
    assert!(home.shows("home-continue"));
    assert!(!home.shows("home-play"));
    assert!(
        !home.shows("home-review"),
        "nothing to review while a game is left"
    );
    assert_eq!(
        home.read_with(board_fen).as_deref(),
        Some("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2")
    );
    let board = home.label("home-board").expect("the board's name");
    assert!(board.starts_with("Stockfish · "), "{board}");
    assert_eq!(state(&mut home), ["Move 2", "You play White", "Your move"]);
    assert!(actions(&mut home).is_empty());
    act(&mut home, Action::Review);

    home.click("home-continue");
    home.click("home-board");
    assert_eq!(home.opened(), ["Computer", "Computer"]);
}

#[gpui_kit::test]
fn an_unfinished_game_follows_the_profile(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, vec![game("old", "board", "standard", 1)], |script| {
        script.answer::<calls::Session>(Some(unfinished(&["e2e4"])));
    });
    assert!(home.shows("home-continue"));

    home.script.fail::<calls::Session>("the library is locked");
    let script = home.script.clone();
    home.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::Sessions]));
    assert!(home.shows("home-continue"), "a failed read leaves the game");

    home.script.answer::<calls::Session>(None);
    let script = home.script.clone();
    home.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::Sessions]));
    assert!(home.shows("home-play"));
    assert!(home.shows("home-review"));
    assert_eq!(actions(&mut home), [Action::Review]);
}

#[gpui_kit::test]
fn todays_practice_opens_what_is_due(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        script
            .answer::<calls::PracticeLibrary>(due_library())
            .answer::<calls::RunSchedule>(vec![RunCard {
                variant: "kr-vs-k".into(),
                card: due_card(),
            }])
            .answer::<calls::PuzzleSchedule>(vec![PuzzleCard {
                puzzle: puzzle("p1"),
                card: due_card(),
            }]);
    });
    assert_eq!(
        home.label(("home-due-repertoire", 0usize)).as_deref(),
        Some("1. e4 · White: 1 line")
    );
    assert_eq!(
        home.label("home-due-mistakes").as_deref(),
        Some("Your mistakes: 1 position")
    );
    assert_eq!(
        home.label("home-due-endgames").as_deref(),
        Some("Missed endgames: 1 endgame")
    );
    assert_eq!(
        home.label("home-due-puzzles").as_deref(),
        Some("Missed puzzles: 1 puzzle")
    );
    for row in [
        gpui_kit::ElementId::from(("home-due-repertoire", 0usize)),
        "home-due-mistakes".into(),
        "home-due-endgames".into(),
        "home-due-puzzles".into(),
    ] {
        home.click(row);
    }
    let opened = home.opened();
    assert_eq!(
        opened[..3],
        [
            r#"Practice:ReviewStudy { study: "s1", color: White }"#,
            "Practice:Mistakes",
            "Practice:MissedEndgames",
        ]
    );
    assert!(
        opened[3].starts_with("Puzzles:ReviewPuzzles(["),
        "{}",
        opened[3]
    );
    assert!(opened[3].contains(r#"id: "p1""#), "{}", opened[3]);
}

fn due_card() -> kchess_domain::training::repetition::Card {
    kchess_domain::training::repetition::Card {
        memory: kchess_domain::training::fsrs::Memory {
            stability: 0.2,
            difficulty: 6.,
        },
        reviewed: 0.,
        due: 1.,
        reps: 0,
        lapses: 1,
    }
}

fn puzzle(id: &str) -> kchess_domain::training::puzzle::Puzzle {
    serde_json::from_value(json!({
        "id": id, "fen": START, "solution": ["e2e4"], "rating": 1500, "themes": [],
    }))
    .expect("a puzzle")
}

fn due_library() -> Library {
    let studies = serde_json::from_value(json!([{
        "id": "s1", "name": "1. e4", "pgn": "1. e4 e5 2. Nf3 *", "updatedAt": 1,
        "chapters": [{ "id": "c1", "name": "Main", "pgn": "1. e4 e5 2. Nf3 *" }],
    }]))
    .expect("a study");
    let mistakes = serde_json::from_value(json!([
        { "id": "due", "fen": "8/8/8/8/8/8/1k6/R3K3 w - - 0 1", "solution": ["a1a8"],
          "judgment": "mistake", "dueAt": 1.0, "streak": 0, "attempts": 1 },
    ]))
    .expect("the mistakes");
    let card = serde_json::to_value(due_card()).expect("a card");
    let repertoire_schedule = serde_json::from_value(json!({
        "s1:white": { "e2e4 e7e5 g1f3": card },
    }))
    .expect("a schedule");
    Library {
        studies,
        mistakes,
        repertoire_schedule,
        ..Default::default()
    }
}

#[gpui_kit::test]
fn the_accounts_games_open_and_sync(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(
            script,
            vec![
                lichess_game("g1", "alice", "bob"),
                lichess_game("g2", "alice", "carol"),
            ],
        );
        script.answer::<calls::SyncGames>(app_data(&[("alice", true)]));
    });
    assert_eq!(
        home.label(("home-lichess-game", 1usize)).as_deref(),
        Some("Game against carol")
    );
    assert!(
        !home.shows("home-lichess-sync"),
        "games to show, no empty state"
    );
    let asked = home.script.calls::<calls::GamePage>();
    let query = &asked.last().expect("the games read")[0];
    assert_eq!(query["account"], "alice");
    assert_eq!(query["limit"], 6);

    home.click(("home-lichess-game", 0usize));
    home.click("home-lichess-all");
    let opened = home.opened();
    assert!(
        opened[0].starts_with("History:LichessGame("),
        "{}",
        opened[0]
    );
    assert!(opened[0].contains(r#"id: "g1""#), "{}", opened[0]);
    assert_eq!(opened[1], "History:LichessGames");

    let read = home.script.count::<calls::GamePage>();
    let held = home.script.hold::<calls::SyncGames>();
    home.click("home-sync");
    assert!(!home.enabled("home-sync"), "a sync is running");
    held.release();
    home.settle();
    assert!(home.enabled("home-sync"));
    assert_eq!(
        home.script.calls::<calls::SyncGames>(),
        [vec![json!("alice")]]
    );
    assert!(
        home.script.count::<calls::GamePage>() > read,
        "the games are read again once the sync ends"
    );
}

#[gpui_kit::test]
fn the_first_games_saved_show_while_the_sync_goes_on(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(script, Vec::new());
        script.answer::<calls::SyncGames>(app_data(&[("alice", true)]));
    });
    let sync = home.script.hold::<calls::SyncGames>();
    home.click("home-sync");
    assert!(shows_empty(&mut home));
    let asked = |home: &Home| {
        (
            home.script.count::<calls::GamePage>(),
            home.script.count::<calls::Profile>(),
            home.script.count::<calls::RatingHistory>(),
        )
    };
    let (games, profiles, histories) = asked(&home);

    lichess_activity(&home.script, vec![lichess_game("g1", "alice", "bob")]);
    let script = home.script.clone();
    let saved = |home: &mut Home| {
        home.app.with_window(|_, cx| {
            script.changed_elsewhere(cx, vec![ProfileArea::LichessGames]);
        });
        home.settle();
    };
    saved(&mut home);
    assert_eq!(
        home.label(("home-lichess-game", 0usize)).as_deref(),
        Some("Game against bob")
    );
    assert!(!home.enabled("home-sync"), "the sync goes on");
    assert_eq!(asked(&home), (games + 1, profiles, histories));

    saved(&mut home);
    assert_eq!(asked(&home), (games + 1, profiles, histories));
    sync.release();
    home.settle();
    assert!(home.enabled("home-sync"));
    assert!(home.shows(("home-lichess-game", 0usize)));
}

#[gpui_kit::test]
fn a_read_from_before_the_first_games_does_not_hide_them(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(script, Vec::new());
        script.answer::<calls::SyncGames>(app_data(&[("alice", true)]));
    });
    let slow = home.script.hold::<calls::CachedProfile>();
    home.click("home-sync");
    lichess_activity(&home.script, vec![lichess_game("g1", "alice", "bob")]);
    let script = home.script.clone();
    home.app.with_window(|_, cx| {
        script.changed_elsewhere(cx, vec![ProfileArea::LichessGames]);
    });
    home.settle();
    assert!(home.shows(("home-lichess-game", 0usize)));
    slow.release();
    home.settle();
    assert!(home.shows(("home-lichess-game", 0usize)));
    assert!(!shows_empty(&mut home));
}

fn chesscom_activity(script: &Script) {
    let rated: Vec<RatingSeries> = serde_json::from_value(json!([
        { "name": "blitz", "points": [[2026, 0, 1, 1450], [2026, 0, 2, 1462]] },
    ]))
    .expect("the ratings");
    lichess_activity(script, vec![lichess_game("g1", CHESSCOM, "bob")]);
    script
        .answer::<calls::ChesscomAccounts>(vec![
            serde_json::from_value(json!({ "username": "carol", "addedAt": 1 }))
                .expect("an account"),
        ])
        .answer::<calls::GameRatingHistory>(rated)
        .answer::<calls::GamesBySpeed>(
            serde_json::from_value(json!([
                { "speed": "rapid", "record": { "total": 7, "win": 4, "loss": 2, "draw": 1 } },
                { "speed": "blitz", "record": { "total": 3, "win": 1, "loss": 1, "draw": 1 } },
            ]))
            .expect("the games by speed"),
        );
}

const CHESSCOM: &str = "carol@chess.com";

fn perfs(home: &mut Home) -> Vec<(String, Option<i64>, Option<i64>)> {
    let activity = home
        .read(|page| page.activity.as_ref().map(|(_, view)| view.clone()))
        .expect("an activity");
    home.read_with(|_, cx| {
        let perfs = &activity.read(cx).profile.perfs;
        perfs
            .iter()
            .map(|(speed, perf)| (speed.clone(), perf.rating, perf.games))
            .collect()
    })
}

#[gpui_kit::test]
fn a_chesscom_players_card_counts_games_without_the_insights_report(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut home = open(cx, Vec::new(), chesscom_activity);
    assert_eq!(
        perfs(&mut home),
        [
            ("blitz".to_string(), Some(1462), Some(3)),
            ("rapid".to_string(), None, Some(7)),
        ]
    );
    assert!(home.shows("home-perf-blitz"));
    assert!(home.shows("home-perf-rapid"));
    assert_eq!(
        home.script.calls::<calls::GamesBySpeed>().last(),
        Some(&vec![json!(CHESSCOM)])
    );
    assert_eq!(home.script.count::<calls::Insights>(), 0);
}

#[gpui_kit::test]
fn a_failed_count_of_games_by_speed_leaves_the_rest_of_the_card(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        chesscom_activity(script);
        script.fail::<calls::GamesBySpeed>("The games could not be counted.");
    });
    assert!(!home.shows("home-lichess-error"));
    assert!(home.shows(("home-lichess-game", 0usize)));
    assert_eq!(
        perfs(&mut home),
        [("blitz".to_string(), Some(1462), Some(0))]
    );
}

#[gpui_kit::test]
fn a_failed_read_of_the_games_shows_why(cx: &mut gpui_kit::TestAppContext) {
    let mut home = open(cx, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(script, Vec::new());
        script.fail::<calls::GamePage>("The games could not be read.");
    });
    assert!(home.shows("home-lichess-error"));
    assert!(!shows_empty(&mut home));
    assert!(
        !home.shows("home-lichess-sync"),
        "no sync offered for a read that failed"
    );

    home.script.answer::<calls::GamePage>(GamePage {
        games: vec![lichess_game("g1", "alice", "bob")],
        total: 1,
    });
    home.show();
    assert!(!home.shows("home-lichess-error"));
    assert!(home.shows(("home-lichess-game", 0usize)));
}

#[gpui_kit::test]
fn a_launch_and_a_sync_count_downloads_and_measure_the_games_later(
    cx: &mut gpui_kit::TestAppContext,
) {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let synced = Arc::new(AtomicBool::new(false));
    let mut home = open(cx, Vec::new(), |script| {
        signed_in(script);
        lichess_activity(script, vec![lichess_game("g1", "alice", "bob")]);
        let (done, counted) = (synced.clone(), synced.clone());
        script
            .on::<calls::SyncGames>(move |_| {
                done.store(true, Ordering::SeqCst);
                Ok(app_data(&[("alice", true)]))
            })
            .on::<calls::Usage>(move |_| {
                let bytes = if counted.load(Ordering::SeqCst) {
                    4096
                } else {
                    1024
                };
                Ok(serde_json::from_value(json!({
                    "accounts": {
                        "alice": { "total": { "requests": 1, "bytesIn": bytes }, "byKind": {} }
                    },
                    "dbBytes": 0,
                }))
                .expect("the counters"))
            });
    });
    let downloaded = |home: &mut Home| {
        home.read_with(|_, cx| {
            kchess_ui_app::accounts::handle(cx)
                .read(cx)
                .downloaded("alice")
        })
    };
    assert!(home.shows(("home-lichess-game", 0usize)));
    assert_eq!(downloaded(&mut home), 1024.);
    home.click("home-sync");
    assert_eq!(home.script.count::<calls::SyncGames>(), 1);
    assert_eq!(downloaded(&mut home), 4096.);
    assert_eq!(home.script.count::<calls::AccountsStorage>(), 0);
    let wait = kchess_ui_app::accounts::MEASURED_UNSEEN_AFTER;
    home.app.cx().executor().advance_clock(wait);
    home.settle();
    assert_eq!(home.script.count::<calls::AccountsStorage>(), 1);
}
