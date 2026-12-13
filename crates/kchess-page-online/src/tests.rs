use gpui_kit::component::WindowExt as _;
use gpui_kit::{px, size};
use kchess_contracts::CoreEvent;
use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, AppData, OnlineConnection, PresenceReport, StartResult, UsageReport,
};
use kchess_domain::online_game::server::ServerEvent;
use kchess_ui_app::core::{AppCore, ClientEvent};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::page::PageView as _;
use serde_json::{Value, json};

use crate::OnlinePage;
use crate::game::LiveAction;

const PLAYER: &str = "alice";
const GAME_ID: &str = "Game1234";

fn data(accounts: &[&str]) -> AppData {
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

type Page = PageWindow<OnlinePage>;

fn open(cx: &mut gpui_kit::TestAppContext, accounts: &[&str], more: impl FnOnce(&Script)) -> Page {
    let (mut app, script) = Started::scripted_bare(cx);
    script
        .answer::<calls::LoadData>(data(accounts))
        .answer::<calls::Usage>(UsageReport::default())
        .answer::<calls::ChesscomAccounts>(Vec::new())
        .answer::<calls::Challenges>(Vec::new())
        .answer::<calls::JoinedTournaments>(Vec::new())
        .answer::<calls::StayConnected>(())
        .answer::<calls::OngoingGames>(Vec::new())
        .answer::<calls::OnlineChat>(Vec::new())
        .answer::<calls::OnlineBots>(Vec::new())
        .answer::<calls::StartOnline>(StartResult::default())
        .answer::<calls::CancelOnline>(())
        .answer::<calls::PlayOnline>(())
        .answer::<calls::OnlineAction>(())
        .answer::<calls::SendChat>(())
        .answer::<calls::OpenGame>(())
        .answer::<calls::AcceptChallenge>(())
        .answer::<calls::DeclineChallenge>(())
        .answer::<calls::CancelChallenge>(())
        .answer::<calls::WatchOnline>(kchess_contracts::types::Revised {
            revision: 0,
            value: None,
        })
        .on::<calls::Presence>(|_| {
            Ok(PresenceReport {
                users: Default::default(),
                latency_ms: 40,
            })
        });
    more(&script);
    app.with_window(|_, cx| {
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx))
    });
    app.cx().run_until_parked();
    app.with_window(|_, cx| crate::state::init(cx));
    app.cx().run_until_parked();
    let no_game_in_progress: OnlineConnection = serde_json::from_value(json!({
        "session": 1, "account": PLAYER, "gameId": "", "lane": "game", "phase": "idle",
    }))
    .expect("a connection report");
    app.with_window(|_, cx| {
        let events = cx.global::<AppCore>().events.clone();
        events.update(cx, |_, cx| {
            cx.emit(ClientEvent::Event(CoreEvent::OnlineRevised(
                kchess_contracts::types::Revised {
                    revision: 1,
                    value: Some(no_game_in_progress),
                },
            )))
        });
    });
    app.cx().run_until_parked();
    let mut page = PageWindow::open(app, script, size(px(1280.), px(1000.)), OnlinePage::new);
    page.show();
    page
}

fn core_sends(page: &mut Page, event: CoreEvent) {
    page.in_window(|_, cx| {
        let events = cx.global::<AppCore>().events.clone();
        events.update(cx, |_, cx| cx.emit(ClientEvent::Event(event)));
    });
}

fn lichess_streams(page: &mut Page, event: Value) {
    core_sends(page, CoreEvent::OnlineEvent(ServerEvent::read(&event)));
}

fn first_arguments<C: kchess_contracts::calls::CoreCall>(script: &Script) -> Vec<Value> {
    script
        .calls::<C>()
        .into_iter()
        .map(|args| args.into_iter().next().unwrap_or(Value::Null))
        .collect()
}

fn start_game(page: &mut Page, moves: &str, correspondence: bool) {
    let speed = if correspondence {
        "correspondence"
    } else {
        "blitz"
    };
    lichess_streams(
        page,
        json!({ "type": "gameStart", "game": {
            "gameId": GAME_ID, "speed": speed, "color": "white", "rated": false,
            "opponent": { "id": "bob", "username": "Bob" }, "compat": { "board": true },
        } }),
    );
    let mut full = json!({ "type": "gameFull", "id": GAME_ID, "rated": false, "speed": speed,
        "variant": { "key": "standard" }, "initialFen": "startpos",
        "white": { "id": PLAYER, "name": PLAYER, "rating": 1500 },
        "black": { "id": "bob", "name": "Bob", "rating": 1600 },
        "state": { "type": "gameState", "moves": moves, "wtime": 300_000, "btime": 300_000,
            "status": "started" } });
    if correspondence {
        full["daysPerTurn"] = json!(3);
    } else {
        full["clock"] = json!({ "initial": 300_000, "increment": 3000 });
    }
    lichess_streams(page, full);
}

fn game_state(page: &mut Page, moves: &str, more: Value) {
    let mut state = json!({ "type": "gameState", "id": GAME_ID, "moves": moves,
        "wtime": 290_000, "btime": 290_000, "status": "started" });
    for (key, value) in more.as_object().expect("fields") {
        state[key] = value.clone();
    }
    lichess_streams(page, state);
}

#[gpui_kit::test]
fn a_live_games_buttons_act_on_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    start_game(&mut page, "", false);
    assert!(page.shows("online-abort"));
    assert!(!page.enabled("online-draw"));
    page.click("online-abort");
    assert_eq!(
        page.script.calls::<calls::OnlineAction>(),
        [vec![json!(GAME_ID), json!("abort")]]
    );
    game_state(&mut page, "e2e4 e7e5", json!({}));
    assert_eq!(
        page.read_with(|page, cx| page.actions(cx)),
        [
            LiveAction::Takeback,
            LiveAction::OfferDraw,
            LiveAction::AddTime,
            LiveAction::Resign,
            LiveAction::Flip,
        ]
    );
    page.click("online-draw");
    assert!(page.in_window(|window, cx| window.has_active_dialog(cx)));
    assert_eq!(
        first_arguments::<calls::OnlineAction>(&page.script).len(),
        1,
        "nothing is offered before it is confirmed"
    );
    page.press("enter");
    page.wait(std::time::Duration::from_secs(1));
    assert_eq!(
        first_arguments::<calls::OnlineAction>(&page.script).len(),
        2,
        "the draw is offered"
    );
    page.click("online-resign");
    assert!(page.in_window(|window, cx| window.has_active_dialog(cx)));
    assert_eq!(
        page.script.count::<calls::OnlineAction>(),
        2,
        "nothing resigns before it is confirmed"
    );
}

#[gpui_kit::test]
fn the_opponents_offers_are_answered(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    start_game(&mut page, "e2e4 e7e5", false);
    game_state(
        &mut page,
        "e2e4 e7e5",
        json!({ "bdraw": true, "btakeback": true }),
    );
    page.click("draw-decline");
    page.click("takeback-accept");
    let actions: Vec<Value> = page
        .script
        .calls::<calls::OnlineAction>()
        .into_iter()
        .map(|args| args[1].clone())
        .collect();
    assert_eq!(actions, [json!("declineDraw"), json!("takeback")]);
}

#[gpui_kit::test]
fn a_correspondence_move_waits_for_confirm(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    start_game(&mut page, "", true);
    page.on_page(|page, _, cx| page.board_move("e2e4".into(), cx));
    assert!(page.read(|page| page.pending().is_some()));
    assert_eq!(page.script.count::<calls::PlayOnline>(), 0);
    page.click("move-cancel");
    assert!(page.read(|page| page.pending().is_none()));
    page.on_page(|page, _, cx| page.board_move("e2e4".into(), cx));
    page.click("move-confirm");
    assert_eq!(
        page.script.calls::<calls::PlayOnline>(),
        [vec![json!(GAME_ID), json!("e2e4"), json!(0)]]
    );
    game_state(&mut page, "e2e4 e7e5", json!({}));
    page.on_page(|page, _, cx| page.board_move("g1f3".into(), cx));
    game_state(&mut page, "e2e4 e7e5 g1f3", json!({}));
    assert!(page.read(|page| page.pending().is_none()));
    assert_eq!(page.script.count::<calls::PlayOnline>(), 1);
}

#[gpui_kit::test]
fn a_live_move_is_sent_at_once(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    start_game(&mut page, "", false);
    page.on_page(|page, _, cx| page.board_move("e2e4".into(), cx));
    assert_eq!(
        page.script.calls::<calls::PlayOnline>(),
        [vec![json!(GAME_ID), json!("e2e4"), json!(0)]]
    );
}
