use super::Page;
use super::Tab;
use super::args;
use super::mate_in_one;
use super::open;
use super::train::deal;
use crate::Action;
use crate::PuzzlesPage;
use kchess_contracts::ErrorKind;
use kchess_contracts::calls;
use kchess_contracts::types::ProfileArea;
use kchess_contracts::types::PuzzleActivityEntry;
use kchess_contracts::types::PuzzleAttempt;
use kchess_contracts::types::PuzzleDashboard;
use kchess_contracts::types::PuzzleProgress;
use kchess_contracts::types::PuzzleTrainMode;
use kchess_contracts::types::Reply;
use kchess_ui_app::fixtures::signed_in;
use kchess_ui_board::analysis::Open;
use kchess_ui_board::testing::RecordingBoard;
use kchess_ui_nav::page::PageTab as _;
use kchess_ui_nav::page::PageView as _;
use serde_json::json;

fn attempt(id: &str, mode: &str, outcome: &str, at: i64) -> PuzzleAttempt {
    serde_json::from_value(json!({
        "id": at, "at": at, "day": "2026-12-01", "puzzle": mate_in_one(id), "mode": mode,
        "retry": false, "outcome": outcome, "hinted": false, "found": 1, "total": 1,
        "wrong": u32::from(outcome != "solved"),
    }))
    .expect("an attempt")
}

impl Page {
    fn tab(&mut self) -> Tab {
        self.read_with(|_, cx| Tab::stored(cx))
    }

    fn choose(&mut self, tab: Tab) {
        self.in_window(|_, cx| tab.store(cx));
    }
}

#[gpui_kit::test]
fn the_daily_puzzle_is_played_on_its_board(cx: &mut gpui_kit::TestAppContext) {
    let day = crate::dates::utc_today_iso();
    let mut page = open(cx, Tab::Daily, |core| {
        core.answer::<calls::PuzzleDaily>(mate_in_one("Daily1"));
        deal(core, vec![mate_in_one("Puz01")]);
    });
    assert!(page.shows("daily-panel"));
    assert_eq!(
        page.label("status-banner").as_deref(),
        Some("Find the best move for White")
    );
    let actions = page.read_with(|page, cx| page.actions(cx));
    assert_eq!(
        actions,
        [
            Action::Hint,
            Action::Solution,
            Action::Flip,
            Action::CopyFen
        ]
    );
    page.on_page(|page, _, cx| page.act(Action::Hint, cx));
    page.play("h5f7");
    assert_eq!(
        page.label("status-banner").as_deref(),
        Some("Puzzle solved")
    );
    assert!(!page.shows("puzzle-next"));

    assert!(page.logged().is_empty());

    page.show();
    if crate::dates::utc_today_iso() == day {
        assert_eq!(page.script.count::<calls::PuzzleDaily>(), 1);
    }
}

#[gpui_kit::test]
fn a_daily_puzzle_that_cannot_be_fetched_offers_the_downloaded_ones(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, Tab::Daily, |core| {
        core.fail::<calls::PuzzleDaily>("Lichess is unreachable");
        deal(core, vec![mate_in_one("Puz01")]);
        core.answer::<calls::LocalPuzzles>(vec![mate_in_one("Local01")]);
    });
    assert!(page.shows("daily-retry"));
    assert!(!page.shows("chess-board"));
    page.click("daily-retry");
    assert_eq!(page.script.count::<calls::PuzzleDaily>(), 2);

    page.show();
    assert_eq!(page.script.count::<calls::PuzzleDaily>(), 2);
    page.click("daily-downloaded");
    assert_eq!(page.tab(), Tab::Train);
    assert_eq!(
        page.read_with(|_, cx| PuzzlesPage::mode(cx)),
        PuzzleTrainMode::Offline
    );
    assert_eq!(page.on_board().as_deref(), Some("Local01"));
}

#[gpui_kit::test]
fn a_daily_puzzle_left_unanswered_comes_once_lichess_answers_again(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, Tab::Daily, |core| {
        core.fail_as::<calls::PuzzleDaily>(ErrorKind::Offline)
            .fail_as::<calls::PuzzleById>(ErrorKind::Offline);
        deal(core, vec![mate_in_one("Puz01")]);
    });
    assert!(page.shows("daily-retry"));
    page.when_lichess_answers_again(|core| {
        core.answer::<calls::PuzzleDaily>(mate_in_one("Daily1"));
    });
    assert!(!page.shows("daily-retry") && page.shows("chess-board"));
    assert_eq!(page.script.count::<calls::PuzzleDaily>(), 2);
    assert!(!page.waits_for_lichess());

    page.in_window(|window, cx| crate::open_puzzle("Linked1".into(), window, cx));
    assert!(page.shows("daily-retry"));
    page.when_lichess_answers_again(|core| {
        core.on::<calls::PuzzleById>(|call| Ok(mate_in_one(call.id.as_str())));
    });
    assert_eq!(
        args::<calls::PuzzleById>(&page),
        [json!("Linked1"), json!("Linked1")]
    );
    assert_eq!(page.script.count::<calls::PuzzleDaily>(), 2);
}

#[gpui_kit::test]
fn a_linked_puzzle_gives_way_to_todays(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Train, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
        core.answer::<calls::PuzzleDaily>(mate_in_one("Daily1"))
            .on::<calls::PuzzleById>(|call| Ok(mate_in_one(call.id.as_str())));
    });
    page.in_window(|window, cx| crate::open_puzzle("Linked1".into(), window, cx));
    assert_eq!(page.tab(), Tab::Daily);
    let daily = page.read(|page| page.daily.clone().expect("Daily"));
    let shown = |page: &mut Page| {
        page.read_with(|_, cx| {
            let board = daily.read(cx).shown_board()?;
            Some(board.read(cx).puzzle()?.puzzle.id.clone())
        })
    };
    assert_eq!(shown(&mut page).as_deref(), Some("Linked1"));
    page.click("daily-today");
    assert_eq!(shown(&mut page).as_deref(), Some("Daily1"));
    assert!(!page.shows("daily-today"));

    let hold = page.script.hold::<calls::PuzzleById>();
    page.in_window(|window, cx| crate::open_puzzle("Linked2".into(), window, cx));
    page.click("daily-today");
    hold.release();
    page.settle();
    assert_eq!(shown(&mut page).as_deref(), Some("Daily1"));

    page.script.fail::<calls::PuzzleById>("No such puzzle");
    page.in_window(|window, cx| crate::open_puzzle("Gone1".into(), window, cx));
    let asked = page.script.count::<calls::PuzzleById>();
    page.click("daily-retry");
    assert_eq!(page.script.count::<calls::PuzzleById>(), asked + 1);
    assert_eq!(
        args::<calls::PuzzleById>(&page).last(),
        Some(&json!("Gone1"))
    );
}

#[gpui_kit::test]
fn history_lists_the_attempts_to_try_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::History, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
        core.answer::<calls::PuzzleProgress>(PuzzleProgress {
            recent: vec![
                attempt("Hist02", "offline", "missed", 2_000_000),
                attempt("Hist01", "practice", "solved", 1_000_000),
            ],
            ..PuzzleProgress::default()
        });
    });
    let board = page.in_window(|_, cx| RecordingBoard::install(cx));
    assert!(page.shows(("puzzle-retry", 0usize)));
    assert!(page.shows(("puzzle-retry", 1usize)));
    assert!(!page.shows("puzzle-history-refresh"));
    page.click(("puzzle-history-result", 1usize));
    assert!(page.shows(("puzzle-retry", 0usize)));
    assert!(!page.shows(("puzzle-retry", 1usize)));
    page.click(("puzzle-history-result", 0usize));
    page.click_label("Puzzle mode");
    page.press("down");
    page.press("enter");
    let filter = page.read_with(|_, cx| crate::prefs::get(cx).puzzle_history_filter);
    assert_eq!(filter.map(|filter| json!(filter)), Some(json!("practice")));
    assert!(page.shows(("puzzle-retry", 0usize)));
    assert!(!page.shows(("puzzle-retry", 1usize)));

    page.click(("puzzle-analyse", 0usize));
    assert_eq!(
        *board.opened(),
        [Open::Puzzle {
            puzzle: mate_in_one("Hist01"),
            wrong_moves: Vec::new(),
        }]
    );
    page.click(("puzzle-retry", 0usize));
    assert_eq!(page.tab(), Tab::Train);
    assert_eq!(page.on_board().as_deref(), Some("Hist01"));
    assert!(page.read(|page| page.session.state().is_retry));
}

#[gpui_kit::test]
fn an_empty_history_leads_to_training(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::History, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
    });
    page.click("puzzle-history-train");
    assert_eq!(page.tab(), Tab::Train);
}

#[gpui_kit::test]
fn history_adds_what_lichess_recorded(cx: &mut gpui_kit::TestAppContext) {
    let entry: PuzzleActivityEntry = serde_json::from_value(json!({
        "date": 5_000_000, "win": false, "puzzle": mate_in_one("Lich01"),
    }))
    .expect("an entry");
    let mut page = open(cx, Tab::History, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
        core.answer::<calls::LoadData>(signed_in(&["alice"]))
            .answer::<calls::PuzzleActivity>(Reply::Done(vec![entry]));
    });
    assert!(page.shows(("puzzle-retry", 0usize)));
    assert_eq!(
        args::<calls::PuzzleActivity>(&page)[0],
        json!("alice"),
        "the account's activity"
    );
    page.script
        .answer::<calls::PuzzleActivity>(Reply::NeedsReconnect);
    page.click("puzzle-history-refresh");
    assert_eq!(page.script.count::<calls::PuzzleActivity>(), 2);
    assert!(page.shows("puzzle-history-reconnect"));
}

#[gpui_kit::test]
fn stats_ask_for_an_account(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Stats, |_| {});
    assert!(page.shows("stats-connect"));
    assert!(!page.shows("stats-refresh"));
}

#[gpui_kit::test]
fn stats_show_the_accounts_numbers_and_lead_to_training(cx: &mut gpui_kit::TestAppContext) {
    let dashboard: PuzzleDashboard = serde_json::from_value(json!({
        "global": { "nb": 40, "firstWins": 30, "replayWins": 2, "performance": 1700 },
        "themes": {
            "fork": { "results": { "nb": 10, "firstWins": 5, "replayWins": 1, "performance": 1500 } },
            "pin": { "results": { "nb": 8, "firstWins": 8, "replayWins": 0, "performance": 1900 } },
            "skewer": { "results": { "nb": 1, "firstWins": 0, "performance": 1200 } },
        },
    }))
    .expect("a dashboard");
    let mut page = open(cx, Tab::Stats, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
        core.answer::<calls::LoadData>(signed_in(&["alice"]))
            .answer::<calls::Profile>(
                serde_json::from_value(json!({
                    "username": "alice",
                    "perfs": { "puzzle": { "games": 1234, "rating": 1650, "prog": 12 } },
                }))
                .expect("a profile"),
            )
            .answer::<calls::RatingHistory>(
                serde_json::from_value(json!([
                    { "name": "Puzzles", "points": [[2026, 0, 1, 1500], [2026, 5, 1, 1650]] },
                ]))
                .expect("a history"),
            )
            .answer::<calls::PuzzleDashboard>(Reply::Done(dashboard))
            .answer::<calls::StormDashboard>(
                serde_json::from_value(json!({
                    "high": { "day": 12, "week": 20, "allTime": 31 },
                    "days": [{ "_id": "2026/12/1", "runs": 3, "score": 20, "moves": 45,
                               "errors": 5, "combo": 18 }],
                }))
                .expect("Storm results"),
            )
            .answer::<calls::PuzzleReplay>(Reply::NeedsReconnect);
    });
    assert!(page.shows("puzzle-stats"));
    assert_eq!(
        args::<calls::PuzzleDashboard>(&page)[0],
        json!("alice"),
        "the account's dashboard"
    );

    assert_eq!(
        page.label(("stats-replay", 0usize)).as_deref(),
        Some("Replay 4 failed puzzles")
    );
    assert!(page.shows(("stats-train", 1usize)));
    assert!(!page.shows(("stats-train", 2usize)));
    assert!(page.shows("puzzle-rating-area"));
    page.click_label("Period");
    page.press("up");
    page.press("enter");
    assert_eq!(
        page.read_with(|_, cx| crate::prefs::get(cx).puzzle_dashboard_days),
        Some(7)
    );
    assert_eq!(page.script.count::<calls::PuzzleDashboard>(), 2);
    page.click("stats-refresh");
    assert_eq!(page.script.count::<calls::PuzzleDashboard>(), 3);

    page.click(("stats-train", 0usize));
    assert_eq!(page.tab(), Tab::Train);
    let angle = page.read_with(|_, cx| crate::prefs::get(cx).puzzle_angle.clone());
    assert_eq!(angle.as_deref(), Some("fork"));

    page.choose(Tab::Rush);
    assert!(page.shows("puzzle-rush"));
    assert!(!page.shows("storm-connect"));

    page.choose(Tab::Stats);
    page.click(("stats-replay", 0usize));
    assert_eq!(page.tab(), Tab::Train);
    assert_eq!(page.phase(), crate::Phase::Reconnect);
}

#[gpui_kit::test]
fn stats_without_the_permission_offer_reconnect(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Stats, |core| {
        core.answer::<calls::LoadData>(signed_in(&["alice", "bob"]))
            .fail::<calls::Profile>("Lichess is unreachable")
            .fail::<calls::RatingHistory>("Lichess is unreachable")
            .fail::<calls::StormDashboard>("Lichess is unreachable")
            .answer::<calls::PuzzleDashboard>(Reply::NeedsReconnect);
        deal(core, vec![mate_in_one("Puz01")]);
    });
    assert!(page.shows("stats-reconnect"));

    page.click_label("Account");
    page.press("down");
    page.press("enter");
    assert_eq!(
        args::<calls::PuzzleDashboard>(&page).last(),
        Some(&json!("bob"))
    );
    let account = page.read_with(|_, cx| crate::prefs::get(cx).puzzle_account.clone());
    assert_eq!(account.as_deref(), Some("bob"));
}

#[gpui_kit::test]
fn a_races_results_are_shown(cx: &mut gpui_kit::TestAppContext) {
    let finishes_at = kchess_host::now_ms() + 60_000;
    let mut page = open(cx, Tab::Train, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
        core.fail::<calls::PuzzleRace>("Lichess is unreachable");
    });
    page.in_window(|window, cx| crate::open_race("Race1".into(), window, cx));
    assert!(page.shows("puzzle-race-retry"));
    page.script.answer::<calls::PuzzleRace>(
        serde_json::from_value(json!({
            "id": "Race1", "owner": "alice", "puzzles": 40, "startsAt": 0,
            "finishesAt": finishes_at,
            "players": [
                { "name": "alice", "score": 30, "user": true },
                { "name": "Anonymous Pawn", "score": 12, "user": false },
            ],
        }))
        .expect("a race"),
    );
    page.click("puzzle-race-retry");
    assert_eq!(
        page.label(("puzzle-race-row", 0usize)).as_deref(),
        Some("1. alice, 30")
    );
    assert_eq!(
        page.label(("puzzle-race-row", 1usize)).as_deref(),
        Some("2. Anonymous Pawn, 12")
    );
    assert!(page.shows("puzzle-race-refresh"));
    page.click("puzzle-race-refresh");
    assert_eq!(page.script.count::<calls::PuzzleRace>(), 3);

    page.wait(std::time::Duration::from_secs(62));
    assert_eq!(page.script.count::<calls::PuzzleRace>(), 4);
}

#[gpui_kit::test]
fn a_saved_request_count_asks_lichess_for_nothing_again(cx: &mut gpui_kit::TestAppContext) {
    for tab in [Tab::Stats, Tab::Rush, Tab::History] {
        let mut page = open(cx, tab, |core| {
            deal(core, vec![mate_in_one("Puz01")]);
            core.answer::<calls::LoadData>(signed_in(&["alice"]))
                .fail::<calls::Profile>("Lichess is unreachable")
                .fail::<calls::RatingHistory>("Lichess is unreachable")
                .fail::<calls::StormDashboard>("Lichess is unreachable")
                .fail::<calls::PuzzleDashboard>("Lichess is unreachable")
                .fail::<calls::PuzzleActivity>("Lichess is unreachable");
        });
        let asked = |page: &super::Page| {
            page.script.count::<calls::PuzzleDashboard>()
                + page.script.count::<calls::StormDashboard>()
                + page.script.count::<calls::PuzzleActivity>()
        };
        let before = asked(&page);
        assert!(before > 0, "{tab:?} reads Lichess");
        for _ in 0..3 {
            let script = page.script.clone();
            page.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::Usage]));
            page.app.cx().run_until_parked();
        }
        assert_eq!(asked(&page), before, "{tab:?}");
        page.show();
        assert!(asked(&page) > before, "{tab:?} is read again on a visit");
    }
}
