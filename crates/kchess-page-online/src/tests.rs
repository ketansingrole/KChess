use crate::state::Phase;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{px, size};
use kchess_contracts::CoreEvent;
use kchess_contracts::ErrorKind;
use kchess_contracts::calls;
use kchess_contracts::types::ChallengeInfo;
use kchess_contracts::types::GameLinks;
use kchess_contracts::types::OngoingGame;
use kchess_contracts::types::OnlineBot;
use kchess_contracts::types::Reply;
use kchess_contracts::types::{OnlineConnection, PresenceReport, StartResult, UsageReport};
use kchess_domain::online_game::server::ServerEvent;
use kchess_domain::variant::Variant;
use kchess_ui_app::core::AppCore;
use kchess_ui_app::core::ClientEvent;
use kchess_ui_app::fixtures::signed_in;
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use serde_json::{Value, json};

use crate::OnlinePage;
use crate::game::LiveAction;

const PLAYER: &str = "alice";
const GAME_ID: &str = "Game1234";

pub(crate) fn script_online(script: &Script, accounts: &[&str]) {
    script
        .answer::<calls::LoadData>(signed_in(accounts))
        .answer::<calls::Usage>(UsageReport::default())
        .answer::<calls::ChesscomAccounts>(Vec::new())
        .answer::<calls::Challenges>(Vec::new())
        .answer::<calls::JoinedTournaments>(Vec::new())
        .answer::<calls::StayConnected>(())
        .answer::<calls::OngoingGames>(Vec::new())
        .answer::<calls::OnlineChat>(Vec::new())
        .answer::<calls::StartOnline>(StartResult::default())
        .answer::<calls::CancelOnline>(())
        .answer::<calls::PlayOnline>(())
        .answer::<calls::OnlineAction>(())
        .answer::<calls::SendChat>(())
        .answer::<calls::OpenGame>(())
        .answer::<calls::AcceptChallenge>(())
        .answer::<calls::DeclineChallenge>(())
        .answer::<calls::CancelChallenge>(())
        .answer_online_game();
}

type Page = PageWindow<OnlinePage>;

fn open(cx: &mut gpui_kit::TestAppContext, accounts: &[&str], more: impl FnOnce(&Script)) -> Page {
    let (mut app, script) = Started::scripted_bare(cx);
    script_online(&script, accounts);
    script
        .answer::<calls::OnlineBots>(Vec::new())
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
    app.with_window(|_, cx| {
        kchess_ui_app::online_game::init(cx);
        crate::state::init(cx)
    });
    app.cx().run_until_parked();
    let no_game_in_progress: OnlineConnection = serde_json::from_value(json!({
        "session": 1, "account": PLAYER, "gameId": "", "lane": "game", "phase": "idle",
    }))
    .expect("a connection report");
    app.with_window(|_, cx| script.emit_online(cx, CoreEvent::OnlineState(no_game_in_progress)));
    app.cx().run_until_parked();
    let mut page = PageWindow::open(app, script, size(px(1280.), px(1000.)), OnlinePage::new);
    page.show();
    page
}

fn core_sends(page: &mut Page, event: CoreEvent) {
    let script = page.script.clone();
    page.in_window(|_, cx| script.emit_online(cx, event));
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

fn bot(username: &str) -> OnlineBot {
    OnlineBot {
        username: username.into(),
        title: Some("BOT".into()),
        blitz: Some(1500),
        rapid: Some(1600),
        classical: None,
    }
}

fn emit(page: &mut Page, event: CoreEvent) {
    page.in_window(|_, cx| {
        let events = cx.global::<AppCore>().events.clone();
        events.update(cx, |_, cx| cx.emit(ClientEvent::Event(event)));
    });
}

fn online<R>(page: &mut Page, read: impl FnOnce(&crate::state::OnlineState) -> R) -> R {
    page.app
        .with_window(|_, cx| read(crate::state::handle(cx).read(cx)))
}

fn challenge(id: &str, direction: &str) -> ChallengeInfo {
    serde_json::from_value(json!({
        "id": id, "account": PLAYER, "direction": direction,
        "opponent": { "name": "Bob", "rating": 1650, "provisional": true },
        "variant": "standard", "variantName": "Standard", "rated": true, "speed": "blitz",
        "timeControl": { "type": "clock", "limit": 300, "increment": 3 }, "color": "white",
        "playable": true, "receivedAt": 0,
    }))
    .expect("a challenge")
}

fn ongoing(id: &str, playable: bool) -> OngoingGame {
    serde_json::from_value(json!({
        "gameId": id, "account": PLAYER, "opponent": { "name": "Bob", "rating": 1700 },
        "color": "white",
        "fen": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        "lastMove": "e2e4", "isMyTurn": true, "secondsLeft": 90_000, "variant": "standard",
        "speed": "correspondence", "rated": false, "playable": playable,
    }))
    .expect("an ongoing game")
}

#[test]
fn the_summary_names_the_game() {
    use crate::state::Form;
    let mut form = Form::default();
    assert_eq!(
        crate::summary(&form, Some("Standard")),
        "15+10 · Rapid · Casual"
    );
    form.correspondence = true;
    form.rated = true;
    form.days = 1.;
    form.variant = Variant::Atomic;
    assert_eq!(
        crate::summary(&form, Some("Atomic")),
        "Atomic · 1 day per move · Rated"
    );
    let computer = Form {
        computer: true,
        level: 4,
        rated: true,
        ..Form::default()
    };
    assert_eq!(
        crate::summary(&computer, Some("Standard")),
        "Lichess AI level 4 · 15+10 · Rapid · Casual"
    );
}

#[gpui_kit::test]
fn without_an_account_the_computer_is_offered(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], |_| {});
    assert!(!page.shows("online-start"));
    page.click("online-computer");
    assert_eq!(page.opened(), ["Computer"]);
}

#[gpui_kit::test]
fn the_form_starts_the_game_it_shows(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    page.app.with_window(|_, cx| {
        crate::state::handle(cx).update(cx, |online, _| online.form.minutes = 30.)
    });
    page.click(("online-increment", 0usize));
    page.click(("online-color", 2usize));
    page.click(("online-rated", 1usize));
    assert_eq!(page.label("online-start").as_deref(), Some("Find opponent"));
    page.click("online-start");
    let options = &first_arguments::<calls::StartOnline>(&page.script)[0];
    assert_eq!(
        (&options["minutes"], &options["increment"]),
        (&json!(30), &json!(0))
    );
    assert_eq!(
        (&options["color"], &options["rated"]),
        (&json!("black"), &json!(true))
    );
    let script = page.script.clone();
    page.app
        .with_window(|_, cx| script.share_online(cx, |game| game.seeking(1, Some(PLAYER), 0.)));
    page.app.cx().run_until_parked();
    assert!(page.shows("online-cancel"));
    assert!(!page.shows("online-start"));
    assert_eq!(
        page.read_with(|page, cx| page.actions(cx)),
        [LiveAction::CancelSeek]
    );
    page.click("online-cancel");
    assert_eq!(page.script.count::<calls::CancelOnline>(), 1);
}

#[gpui_kit::test]
fn the_form_plays_the_computer_by_correspondence(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    page.click(("online-opponent", 1usize));
    page.click(("online-level", 6usize));
    page.click(("online-mode", 1usize));
    page.click(("online-days", 0usize));
    assert_eq!(
        page.label("online-start").as_deref(),
        Some("Play Lichess AI")
    );
    page.click("online-start");
    let options = &first_arguments::<calls::StartOnline>(&page.script)[0];
    assert_eq!(
        (&options["aiLevel"], &options["days"], &options["rated"]),
        (&json!(7), &json!(1), &json!(false))
    );
}

#[gpui_kit::test]
fn a_clock_lichess_blocks_keeps_start_off(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    page.app.with_window(|_, cx| {
        crate::state::handle(cx).update(cx, |online, _| online.form.minutes = 3.)
    });
    page.click(("online-increment", 0usize));
    assert!(!page.enabled("online-start"), "3+0 is no seek on Lichess");
    page.click(("online-mode", 1usize));
    assert!(page.enabled("online-start"));
    assert_eq!(page.label("online-start").as_deref(), Some("Create seek"));
}

#[gpui_kit::test]
fn a_challenge_is_accepted_or_declined_from_its_row(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    emit(
        &mut page,
        CoreEvent::ChallengesUpdate(vec![
            challenge("Chal0001", "in"),
            challenge("Chal0002", "in"),
        ]),
    );
    page.click(("challenge-accept", 0usize));
    assert_eq!(
        first_arguments::<calls::AcceptChallenge>(&page.script),
        [json!("Chal0001")]
    );
    assert_eq!(page.opened(), ["Online"]);
    page.click(("challenge-decline", 1usize));
    page.click_label("Too fast for me");
    assert_eq!(
        page.script.calls::<calls::DeclineChallenge>(),
        [vec![json!("Chal0002"), json!("tooFast")]]
    );
}

#[gpui_kit::test]
fn a_sent_challenge_is_withdrawn_from_its_row(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER, "carol"], |_| {});
    emit(
        &mut page,
        CoreEvent::ChallengesUpdate(vec![challenge("Chal0003", "out")]),
    );
    page.click(("challenge-withdraw", 0usize));
    assert_eq!(
        first_arguments::<calls::CancelChallenge>(&page.script),
        [json!("Chal0003")]
    );
}

#[gpui_kit::test]
fn a_game_link_is_made_and_withdrawn(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |script| {
        script
            .answer::<calls::CreateGameLink>(Reply::Done(GameLinks {
                id: "Link0001".into(),
                url: "https://lichess.org/Link0001".into(),
                url_white: "https://lichess.org/Link0001?color=white".into(),
                url_black: "https://lichess.org/Link0001?color=black".into(),
            }))
            .answer::<calls::CancelGameLink>(Reply::Done(true));
    });
    page.click("online-game-link");
    let options = &first_arguments::<calls::CreateGameLink>(&page.script)[0];
    assert_eq!(
        (&options["minutes"], &options["account"]),
        (&json!(15), &json!(PLAYER))
    );
    assert!(page.shows(("online-link-copy", 2usize)));
    page.click("online-link-cancel");
    assert!(page.in_window(|window, cx| window.has_active_dialog(cx)));
    page.in_window(|window, cx| window.close_all_dialogs(cx));
    page.on_page(|page, _, cx| page.cancel_game_link(cx));
    assert_eq!(
        page.script.calls::<calls::CancelGameLink>(),
        [vec![json!(PLAYER), json!("Link0001")]]
    );
    assert!(page.shows("online-game-link"));
    page.script
        .answer::<calls::CreateGameLink>(Reply::NeedsReconnect);
    page.click("online-game-link");
    assert!(page.shows("online-link-reconnect"));
}

#[gpui_kit::test]
fn the_bots_online_are_challenged(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |script| {
        script.answer::<calls::OnlineBots>((0..10).map(|n| bot(&format!("bot{n}"))).collect());
    });
    assert!(page.shows(("online-bot-challenge", 7usize)));
    assert!(!page.shows(("online-bot-challenge", 9usize)));
    page.click("online-bots-all");
    assert!(page.shows(("online-bot-challenge", 9usize)));
    page.script
        .fail::<calls::OnlineBots>("Lichess did not answer");
    page.on_page(|page, _, cx| page.load_bots(cx));
    let asked = page.script.count::<calls::OnlineBots>();
    page.script.answer::<calls::OnlineBots>(vec![bot("maia1")]);
    page.click("online-bots-retry");
    assert_eq!(page.script.count::<calls::OnlineBots>(), asked + 1);
    page.click(("online-bot-challenge", 0usize));
    let options = &first_arguments::<calls::StartOnline>(&page.script)[0];
    assert_eq!(
        (&options["target"], &options["color"]),
        (&json!("maia1"), &json!("random"))
    );
}

#[gpui_kit::test]
fn a_game_in_progress_opens_from_its_row(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |script| {
        script.answer::<calls::OngoingGames>(vec![
            ongoing("Post0001", true),
            ongoing("Else0001", false),
        ]);
    });
    assert_eq!(
        page.label(("ongoing-play", 0usize)).as_deref(),
        Some("Play")
    );
    assert_eq!(
        page.label(("ongoing-play", 1usize)).as_deref(),
        Some("Watch")
    );
    let reads = page.script.count::<calls::OngoingGames>();
    page.click("ongoing-refresh");
    assert_eq!(page.script.count::<calls::OngoingGames>(), reads + 1);
    page.click(("ongoing-play", 1usize));
    assert_eq!(page.script.count::<calls::OpenGame>(), 0);
    page.click(("ongoing-play", 0usize));
    assert_eq!(
        page.script.calls::<calls::OpenGame>(),
        [vec![json!(PLAYER), json!("Post0001")]]
    );
    assert_eq!(page.opened(), ["Watch:WatchGame(\"Else0001\")", "Online"]);
}

#[gpui_kit::test]
fn quick_picks_actions_follow_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    assert!(page.read_with(|page, cx| page.actions(cx)).is_empty());
    start_game(&mut page, "e2e4 e7e5", false);
    let act = |page: &mut Page, action: LiveAction| {
        let view = page.page.clone();
        page.in_window(move |window, cx| OnlinePage::act(&view, action, window, cx));
    };
    act(&mut page, LiveAction::Flip);
    assert!(online(&mut page, |online| online.flipped));
    act(&mut page, LiveAction::OfferDraw);
    assert!(page.in_window(|window, cx| window.has_active_dialog(cx)));
    assert_eq!(page.script.count::<calls::OnlineAction>(), 0);
    page.press("enter");
    page.wait(std::time::Duration::from_secs(1));
    act(&mut page, LiveAction::Rematch);
    assert_eq!(page.script.count::<calls::OnlineAction>(), 1);
    assert_eq!(
        page.script.count::<calls::StartOnline>(),
        0,
        "no rematch mid-game"
    );
    act(&mut page, LiveAction::Resign);
    assert!(page.in_window(|window, cx| window.has_active_dialog(cx)));
    assert_eq!(page.script.count::<calls::OnlineAction>(), 1);
}

#[gpui_kit::test]
fn a_finished_game_offers_a_rematch(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    start_game(&mut page, "", false);
    game_state(
        &mut page,
        "e2e4 e7e5 d1h5 b8c6 f1c4 g8f6 h5f7",
        json!({ "status": "mate", "winner": "white" }),
    );
    assert_eq!(online(&mut page, |online| online.phase()), Phase::Finished);
    assert_eq!(
        page.read_with(|page, cx| page.actions(cx)),
        [
            LiveAction::Rematch,
            LiveAction::NewOpponent,
            LiveAction::Analyse,
            LiveAction::NewGame,
            LiveAction::Flip,
            LiveAction::CopyPgn,
        ]
    );
    let mut offer = challenge("Rema0001", "in");
    offer.rematch_of = Some(GAME_ID.into());
    emit(&mut page, CoreEvent::ChallengesUpdate(vec![offer]));
    page.click("rematch-accept");
    assert_eq!(
        first_arguments::<calls::AcceptChallenge>(&page.script),
        [json!("Rema0001")]
    );
    page.click("online-rematch");
    let rematch = &first_arguments::<calls::StartOnline>(&page.script)[0];
    assert_eq!(
        (&rematch["target"], &rematch["color"]),
        (&json!("bob"), &json!("black"))
    );
}

fn finish_a_game(page: &mut Page) {
    start_game(page, "", false);
    game_state(
        page,
        "e2e4 e7e5 d1h5 b8c6 f1c4 g8f6 h5f7",
        json!({ "status": "mate", "winner": "white" }),
    );
}

fn asked_for(page: &mut Page) -> Option<String> {
    let script = page.script.clone();
    page.in_window(|_, cx| script.share_online(cx, |game| game.seeking(1, Some(PLAYER), 0.)));
    online(page, |online| {
        online
            .sought()
            .map(|form| crate::summary(form, Some(form.variant.as_str())))
    })
}

#[gpui_kit::test]
fn a_rematch_of_a_standard_game_leaves_the_forms_variant_out(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    page.in_window(|_, cx| {
        crate::state::handle(cx).update(cx, |online, _| online.form.variant = Variant::Atomic)
    });
    finish_a_game(&mut page);
    page.click("online-rematch");
    let rematch = &first_arguments::<calls::StartOnline>(&page.script)[0];
    assert_eq!(rematch["variant"], Value::Null);
}

#[gpui_kit::test]
fn waiting_names_the_rematch_and_not_the_form(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    finish_a_game(&mut page);
    page.click("online-rematch");
    assert_eq!(
        asked_for(&mut page).as_deref(),
        Some("5+3 · Blitz · Casual")
    );
}

#[gpui_kit::test]
fn waiting_names_the_new_opponents_game_and_not_the_form(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    finish_a_game(&mut page);
    page.in_window(|_, cx| {
        crate::state::handle(cx).update(cx, |online, cx| online.new_opponent(cx))
    });
    assert_eq!(
        asked_for(&mut page).as_deref(),
        Some("5+3 · Blitz · Casual")
    );
    assert_eq!(online(&mut page, |online| online.form.minutes), 15.);
}

#[gpui_kit::test]
fn a_quick_seek_empties_the_opponent_and_the_variant_on_the_form(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, &[PLAYER], |_| {});
    page.in_window(|_, cx| {
        crate::state::handle(cx).update(cx, |online, cx| {
            online.form.target = "Bob".into();
            online.form.variant = Variant::Atomic;
            cx.notify();
        })
    });
    let fields = |page: &mut Page| {
        page.read_with(|page, cx| {
            (
                page.target.read(cx).value().to_string(),
                page.variant_select
                    .read(cx)
                    .selected_value()
                    .map(ToString::to_string),
            )
        })
    };
    assert_eq!(
        fields(&mut page),
        ("Bob".to_string(), Some("atomic".to_string()))
    );
    page.in_window(|window, cx| crate::play(10., 0., false, window, cx));
    let options = &first_arguments::<calls::StartOnline>(&page.script)[0];
    assert_eq!(
        (&options["target"], &options["variant"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(
        fields(&mut page),
        (String::new(), Some("standard".to_string()))
    );
}

#[gpui_kit::test]
fn news_from_lichess_keeps_a_name_still_being_composed(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::EntityInputHandler as _;
    let mut page = open(cx, &[PLAYER], |_| {});
    page.on_page(|page, window, cx| {
        page.target.update(cx, |input, cx| {
            input.replace_and_mark_text_in_range(None, "Bo", None, window, cx)
        })
    });
    page.in_window(|_, cx| crate::state::handle(cx).update(cx, |_, cx| cx.notify()));
    assert_eq!(
        page.read_with(|page, cx| page.target.read(cx).value().to_string()),
        "Bo"
    );
}

#[gpui_kit::test]
fn new_game_leaves_the_finished_game(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    start_game(&mut page, "", false);
    game_state(&mut page, "", json!({ "status": "aborted" }));
    page.click("online-new");
    assert_eq!(page.script.count::<calls::CancelOnline>(), 1);
    assert_eq!(online(&mut page, |online| online.phase()), Phase::Idle);
    assert!(page.shows("online-start"));
}

#[gpui_kit::test]
fn every_move_waits_for_confirm_once_asked(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    page.on_page(|_, _, cx| {
        crate::settings::change(cx, |settings| settings.frontend.confirm_every_move = true)
    });
    start_game(&mut page, "", false);
    page.on_page(|page, _, cx| page.board_move("e2e4".into(), cx));
    assert!(page.read(|page| page.pending().is_some()));
    assert_eq!(page.script.count::<calls::PlayOnline>(), 0);
    page.click("move-confirm");
    assert_eq!(page.script.count::<calls::PlayOnline>(), 1);
}

fn lost(kind: &str) -> OnlineConnection {
    serde_json::from_value(json!({
        "session": 5, "account": PLAYER, "gameId": GAME_ID, "lane": "game", "phase": "disconnected",
        "kind": kind, "message": { "id": "said-data", "args": { "text": "Lichess won't open this game here" } },
    }))
    .expect("a connection report")
}

#[gpui_kit::test]
fn a_refused_game_is_offered_to_watch(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    start_game(&mut page, "e2e4 e7e5", false);
    core_sends(&mut page, CoreEvent::OnlineState(lost("refused")));
    assert_eq!(
        online(&mut page, |online| online.game().failure),
        Some(ErrorKind::Refused)
    );

    assert!(
        page.app
            .with_window(|window, cx| window.has_active_dialog(cx))
    );
    page.app
        .with_window(|window, cx| window.close_all_dialogs(cx));
    assert!(!page.shows("online-reconnect"));
    page.click("online-watch");
    assert_eq!(page.script.count::<calls::CancelOnline>(), 1);

    assert_eq!(page.opened(), ["Online", "Watch:WatchGame(\"Game1234\")"]);
}

#[gpui_kit::test]
fn an_interrupted_game_offers_to_reconnect(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    start_game(&mut page, "e2e4 e7e5", false);
    core_sends(&mut page, CoreEvent::OnlineState(lost("offline")));
    page.app
        .with_window(|window, cx| window.close_all_dialogs(cx));
    let asked = page.script.count::<calls::ResumeOnline>();
    page.click("online-reconnect");
    assert_eq!(page.script.count::<calls::ResumeOnline>(), asked + 1);
}

#[gpui_kit::test]
fn a_link_to_a_game_opens_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    page.on_page(|page, window, cx| page.follow(Link::OnlineGame("Post0001".into()), window, cx));
    assert_eq!(
        page.script.calls::<calls::OpenGame>(),
        [vec![json!(PLAYER), json!("Post0001")]]
    );
    start_game(&mut page, "", false);
    page.on_page(|page, window, cx| page.follow(Link::OnlineGame(GAME_ID.into()), window, cx));
    assert_eq!(page.script.count::<calls::OpenGame>(), 1);
}

#[gpui_kit::test]
fn a_player_is_challenged_unless_a_game_is_on(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |_| {});
    page.app.with_window(|_, cx| {
        crate::state::handle(cx).update(cx, |online, _| {
            online.form.minutes = 1.;
            online.form.increment = 0.;
        })
    });
    page.on_page(|page, window, cx| page.follow(Link::ChallengePlayer("Bob".into()), window, cx));
    let options = &first_arguments::<calls::StartOnline>(&page.script)[0];
    assert_eq!(
        (
            &options["target"],
            &options["minutes"],
            &options["increment"]
        ),
        (&json!("Bob"), &json!(10), &json!(0))
    );

    let script = page.script.clone();
    page.app
        .with_window(|_, cx| script.share_online(cx, |game| game.seeking(1, Some(PLAYER), 0.)));
    page.app.cx().run_until_parked();
    page.on_page(|page, window, cx| page.challenge_rated("Carol", true, window, cx));
    assert_eq!(page.script.count::<calls::StartOnline>(), 1);
    assert!(!online(&mut page, |online| online.form.rated));
    page.in_window(|window, cx| crate::play(5., 3., false, window, cx));
    assert_eq!(page.script.count::<calls::StartOnline>(), 1);
}

#[gpui_kit::test]
fn a_challenge_opened_by_its_link_is_listed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |script| {
        script.answer::<calls::ShowChallenge>(Reply::Done(challenge("Link0001", "in")));
    });
    page.on_page(|page, window, cx| page.follow(Link::Challenge("Link0001".into()), window, cx));
    assert_eq!(
        page.script.calls::<calls::ShowChallenge>(),
        [vec![json!(PLAYER), json!("Link0001")]]
    );
    assert!(page.shows(("challenge-accept", 0usize)));
    page.script
        .answer::<calls::ShowChallenge>(Reply::NeedsReconnect);
    page.on_page(|page, window, cx| page.follow(Link::Challenge("Link0002".into()), window, cx));
    assert!(page.in_window(|window, cx| window.has_active_dialog(cx)));
}

#[gpui_kit::test]
fn bots_left_unanswered_load_once_lichess_answers_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[PLAYER], |script| {
        script.fail_as::<calls::OnlineBots>(ErrorKind::Offline);
    });
    let asked = page.script.count::<calls::OnlineBots>();
    assert!(page.shows("online-bots-retry"));
    page.when_lichess_answers_again(|script| {
        script.answer::<calls::OnlineBots>(vec![bot("maia1")]);
    });
    assert!(!page.shows("online-bots-retry"));
    assert!(page.shows(("online-bot-challenge", 0usize)));
    assert_eq!(page.script.count::<calls::OnlineBots>(), asked + 1);
}

#[gpui_kit::test]
fn looking_for_an_ongoing_game_does_not_end_the_wait_for_the_bots(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, &[PLAYER], |script| {
        script.fail_as::<calls::OnlineBots>(ErrorKind::Offline);
    });
    let checking: OnlineConnection = serde_json::from_value(json!({
        "session": 1, "account": PLAYER, "gameId": "", "lane": "game", "phase": "checking",
    }))
    .expect("a connection report");
    core_sends(&mut page, CoreEvent::OnlineState(checking));
    assert_eq!(
        online(&mut page, |online| online.phase()),
        Phase::Disconnected
    );
    assert!(page.waits_for_lichess());
}
