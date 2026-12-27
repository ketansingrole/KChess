use super::correspondence_started;
use super::describe_control;
use super::{Form, Rematch, rematch_options};
use kchess_contracts::calls;
use kchess_contracts::types::ChallengeTimeControl;
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::Started;
use serde_json::Number;

use scripted::{emit, idle};

mod scripted {
    use gpui_kit::Entity;
    use gpui_kit::component::WindowExt as _;
    use kchess_contracts::calls;
    use kchess_contracts::events::CoreEvent;
    use kchess_contracts::types::{
        ChatLine, ChatRoom, GameFacts, OnlineAction, OnlineConnection, PresenceReport, Resumed,
        UserPresence,
    };
    use kchess_domain::online_game::model::Offer;
    use kchess_domain::online_game::server::ServerEvent;
    use kchess_domain::online_game::shared::Shared;
    use kchess_ui_app::core::{AppCore, ClientEvent};
    use kchess_ui_app::scripted::Script;
    use kchess_ui_board::testing::Started;
    use serde_json::{Value, json};

    use super::super::{OnlineState, Phase};
    use crate::tests::script_online;

    const ME: &str = "alice";
    const GAME: &str = "Game1234";

    fn everyone_online_and_playing(names: &[String]) -> PresenceReport {
        PresenceReport {
            users: names
                .iter()
                .map(|name| {
                    let status = UserPresence {
                        online: true,
                        playing: true,
                        signal: None,
                        playing_id: None,
                    };
                    (name.to_lowercase(), status)
                })
                .collect(),
            latency_ms: 40,
        }
    }

    fn open(cx: &mut gpui_kit::TestAppContext) -> (Started, Script, Entity<OnlineState>) {
        open_with(cx, |_| {})
    }

    fn open_with(
        cx: &mut gpui_kit::TestAppContext,
        more: impl FnOnce(&Script),
    ) -> (Started, Script, Entity<OnlineState>) {
        let (mut app, script) = Started::scripted_bare(cx);
        script_online(&script, &[ME]);
        script.on::<calls::Presence>(|call| {
            Ok(everyone_online_and_playing(call.usernames.as_slice()))
        });
        more(&script);
        app.with_window(|_, cx| {
            kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx))
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            kchess_ui_app::online_game::init(cx);
            super::super::init(cx)
        });
        app.cx().run_until_parked();
        share(&mut app, &script, |game| game.report(&idle(1), 0.));
        let online = app.with_window(|_, cx| super::super::handle(cx));
        (app, script, online)
    }

    fn act<R>(
        app: &mut Started,
        online: &Entity<OnlineState>,
        work: impl FnOnce(&mut OnlineState, &mut gpui_kit::Context<OnlineState>) -> R,
    ) -> R {
        let result = app.with_window(|_, cx| online.update(cx, work));
        app.cx().run_until_parked();
        result
    }

    fn read<R>(
        app: &mut Started,
        online: &Entity<OnlineState>,
        read: impl FnOnce(&OnlineState) -> R,
    ) -> R {
        app.with_window(|_, cx| read(online.read(cx)))
    }

    pub(super) fn emit(app: &mut Started, event: CoreEvent) {
        app.with_window(|_, cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| cx.emit(ClientEvent::Event(event)));
        });
        app.cx().run_until_parked();
    }

    fn stream(app: &mut Started, script: &Script, event: Value) {
        let event = CoreEvent::OnlineEvent(ServerEvent::read(&event));
        app.with_window(|_, cx| script.emit_online(cx, event));
        app.cx().run_until_parked();
    }

    fn share(
        app: &mut Started,
        script: &Script,
        step: impl FnOnce(&mut Shared) -> Option<(u64, GameFacts)>,
    ) {
        app.with_window(|_, cx| script.share_online(cx, step));
        app.cx().run_until_parked();
    }

    fn restart_the_core(app: &mut Started, script: &Script) {
        script.restart_online_game();
        app.with_window(|_, cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| cx.emit(ClientEvent::Reconnected));
        });
        app.cx().run_until_parked();
    }

    fn notices(app: &mut Started) -> usize {
        app.with_window(|window, cx| window.notifications(cx).len())
    }

    fn start_game(app: &mut Started, script: &Script, moves: &str) {
        stream(
            app,
            script,
            json!({ "type": "gameStart", "game": {
                "gameId": GAME, "speed": "blitz", "color": "white", "rated": true,
                "opponent": { "id": "bob", "username": "Bob" }, "compat": { "board": true },
            } }),
        );
        stream(
            app,
            script,
            json!({ "type": "gameFull", "id": GAME, "rated": true, "speed": "blitz",
                "clock": { "initial": 300_000, "increment": 3000 },
                "variant": { "key": "standard" }, "initialFen": "startpos",
                "white": { "id": ME, "name": ME, "rating": 1500 },
                "black": { "id": "bob", "name": "Bob", "rating": 1600 },
                "state": { "type": "gameState", "moves": moves, "wtime": 300_000,
                    "btime": 300_000, "status": "started" } }),
        );
    }

    #[gpui_kit::test]
    fn the_first_check_holds_the_page_in_checking_until_it_answers(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let mut held = None;
        let (mut app, script, online) = open_with(cx, |script| {
            script.answer::<calls::ResumeOnline>(None);
            held = Some(script.hold::<calls::ResumeOnline>());
        });
        let held = held.expect("the check is held");
        assert_eq!(
            read(&mut app, &online, |online| online.phase()),
            Phase::Checking
        );
        assert!(!read(&mut app, &online, |online| online.assistance_allowed()));
        share(&mut app, &script, |game| game.report(&idle(2), 0.));
        assert_eq!(
            read(&mut app, &online, |online| online.phase()),
            Phase::Checking,
            "a report that the connection is idle does not end the check"
        );
        held.release_one(0);
        app.cx().run_until_parked();
        assert_eq!(
            read(&mut app, &online, |online| online.phase()),
            Phase::Idle
        );
    }

    pub(super) fn idle(session: u64) -> OnlineConnection {
        serde_json::from_value(json!({
            "session": session, "account": ME, "gameId": "", "lane": "game", "phase": "idle",
        }))
        .expect("a connection report")
    }

    #[gpui_kit::test]
    fn a_lost_move_is_never_sent_again(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open_with(cx, |script| {
            script.fail::<calls::PlayOnline>("The connection dropped");
        });
        start_game(&mut app, &script, "");
        let before = notices(&mut app);
        act(&mut app, &online, |online, cx| {
            online.play("e2e4".into(), cx)
        });
        assert_eq!(
            script.calls::<calls::PlayOnline>(),
            [vec![json!(GAME), json!("e2e4"), json!(0)]]
        );
        share(&mut app, &script, |game| game.unconfirmed(GAME, 0.));
        let (phase, status) = read(&mut app, &online, |online| {
            (online.phase, online.game().status.clone())
        });
        assert_eq!(phase, Phase::Disconnected);
        assert_eq!(
            status,
            Some(kchess_contracts::said::THE_MOVE_COULD_NOT_BE_CONFIRMED)
        );
        assert_eq!(notices(&mut app), before + 1);
        app.cx()
            .executor()
            .advance_clock(std::time::Duration::from_secs(60));
        app.cx().run_until_parked();
        assert_eq!(script.count::<calls::PlayOnline>(), 1);
        let resumed = Resumed {
            id: GAME.into(),
            account: ME.into(),
        };
        script.answer::<calls::ResumeOnline>(Some(resumed));
        let asked = script.count::<calls::ResumeOnline>();
        act(&mut app, &online, |online, cx| online.reconnect(cx));
        assert_eq!(script.count::<calls::ResumeOnline>(), asked + 1);
        let found = Resumed {
            id: GAME.into(),
            account: ME.into(),
        };
        share(&mut app, &script, |game| game.found(&found, 0.));
        let (status, busy) = read(&mut app, &online, |online| {
            (online.game().status.clone(), online.busy)
        });
        assert_eq!(
            (status, busy),
            (Some(kchess_contracts::said::RECONNECTING), false)
        );
        assert_eq!(script.count::<calls::PlayOnline>(), 1);
    }

    #[gpui_kit::test]
    fn a_game_sounds_its_end_once_also_while_disconnected(cx: &mut gpui_kit::TestAppContext) {
        use crate::sound::{Played, Sound};
        for lost in [false, true] {
            let (mut app, script, online) = open(cx);
            start_game(&mut app, &script, "e2e4 e7e5");
            if lost {
                share(&mut app, &script, |game| game.unconfirmed(GAME, 0.));
                assert_eq!(
                    read(&mut app, &online, |online| online.phase()),
                    Phase::Disconnected
                );
            }
            app.with_window(|_, cx| cx.set_global(Played::default()));
            for wtime in [1000, 900] {
                stream(
                    &mut app,
                    &script,
                    json!({ "type": "gameState", "id": GAME, "moves": "e2e4 e7e5",
                        "wtime": wtime, "btime": 300_000, "status": "resign",
                        "winner": "white" }),
                );
            }
            assert_eq!(
                app.with_window(|_, cx| cx.global::<Played>().0.clone()),
                [Sound::Victory],
                "lost: {lost}"
            );
        }
    }

    #[gpui_kit::test]
    fn no_move_is_sent_without_a_game_or_while_looking_back(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        act(&mut app, &online, |online, cx| {
            online.play("e2e4".into(), cx)
        });
        assert_eq!(script.count::<calls::PlayOnline>(), 0);
        start_game(&mut app, &script, "e2e4 e7e5");
        act(&mut app, &online, |online, cx| online.view_ply(1, cx));
        assert_eq!(read(&mut app, &online, |online| online.ply()), 1);
        assert!(!read(&mut app, &online, crate::game::can_play));
        act(&mut app, &online, |online, cx| online.view_ply(9, cx));
        assert_eq!(read(&mut app, &online, |online| online.view_ply), None);
        assert!(read(&mut app, &online, crate::game::can_play));
    }

    #[gpui_kit::test]
    fn an_action_goes_to_the_game_on_the_board_and_a_failed_one_says_so(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (mut app, script, online) = open(cx);
        start_game(&mut app, &script, "e2e4 e7e5");
        act(&mut app, &online, |online, cx| {
            online.action(OnlineAction::OfferDraw, cx)
        });
        assert_eq!(
            script.calls::<calls::OnlineAction>(),
            [vec![json!(GAME), json!("offerDraw")]]
        );
        share(&mut app, &script, |game| {
            game.acted(GAME, OnlineAction::OfferDraw, 0.)
        });
        assert_eq!(
            read(&mut app, &online, |online| online.game().draw_offer),
            Offer::Mine
        );
        script.fail::<calls::OnlineAction>("Lichess did not answer");
        let before = notices(&mut app);
        act(&mut app, &online, |online, cx| {
            online.action(OnlineAction::Takeback, cx)
        });
        assert_eq!(notices(&mut app), before + 1);
        let (phase, takeback) = read(&mut app, &online, |online| {
            (online.phase, online.game().takeback_offer)
        });
        assert_eq!((phase, takeback), (Phase::Playing, Offer::None));
    }

    #[gpui_kit::test]
    fn a_game_the_core_finds_on_its_own_after_a_failed_check_is_followed(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (mut app, script, online) = open_with(cx, |script| {
            script.fail::<calls::ResumeOnline>("Lichess did not answer");
        });
        let asked = script.count::<calls::ResumeOnline>();
        assert_eq!(asked, 1);
        app.cx()
            .executor()
            .advance_clock(std::time::Duration::from_secs(10 * 60));
        app.cx().run_until_parked();
        assert_eq!(script.count::<calls::ResumeOnline>(), asked);
        let resumed = Resumed {
            id: GAME.into(),
            account: ME.into(),
        };
        share(&mut app, &script, |game| game.found(&resumed, 0.));
        emit(&mut app, CoreEvent::OnlineRechecked(Some(resumed)));
        let (game, account, phase) = read(&mut app, &online, |online| {
            (
                online.game().id.clone(),
                online.game().account.clone(),
                online.phase,
            )
        });
        assert_eq!((game.as_str(), account.as_str()), (GAME, ME));
        assert_eq!(phase, Phase::Disconnected);
        assert_eq!(script.count::<calls::ResumeOnline>(), asked);
    }

    #[gpui_kit::test]
    fn a_core_that_restarts_mid_game_keeps_the_board_until_it_has_looked(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (mut app, script, online) = open(cx);
        start_game(&mut app, &script, "e2e4 e7e5");
        act(&mut app, &online, |online, cx| online.view_ply(1, cx));
        let resumed = Resumed {
            id: GAME.into(),
            account: ME.into(),
        };
        script.answer::<calls::ResumeOnline>(Some(resumed.clone()));
        let held = script.hold::<calls::ResumeOnline>();
        restart_the_core(&mut app, &script);
        let shown = |online: &OnlineState| (online.phase(), online.moves().len());
        assert_eq!(read(&mut app, &online, shown), (Phase::Disconnected, 2));
        assert!(!read(&mut app, &online, |online| online.assistance_allowed()));
        act(&mut app, &online, |online, cx| {
            online.play("g1f3".into(), cx)
        });
        assert_eq!(script.count::<calls::PlayOnline>(), 0);
        share(&mut app, &script, |game| game.found(&resumed, 0.));
        held.release_one(0);
        app.cx().run_until_parked();
        assert_eq!(read(&mut app, &online, shown), (Phase::Disconnected, 2));
        start_game(&mut app, &script, "e2e4 e7e5");
        assert_eq!(read(&mut app, &online, shown), (Phase::Playing, 2));
        assert_eq!(
            read(&mut app, &online, |online| online.view_ply),
            Some(1),
            "the window keeps the move it was looking at"
        );
    }

    #[gpui_kit::test]
    fn a_seek_another_window_began_shows_here_and_can_be_cancelled(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (mut app, script, online) = open(cx);
        share(&mut app, &script, |game| game.seeking(1, Some(ME), 0.));
        let shown = |online: &OnlineState| (online.phase(), online.sought().is_some());
        assert_eq!(read(&mut app, &online, shown), (Phase::Seeking, false));
        act(&mut app, &online, |online, cx| online.start(None, cx));
        assert_eq!(
            script.count::<calls::StartOnline>(),
            0,
            "one seek is enough"
        );
        act(&mut app, &online, |online, cx| online.stop(cx));
        assert_eq!(script.count::<calls::CancelOnline>(), 1);
        share(&mut app, &script, |game| game.left(0.));
        assert_eq!(read(&mut app, &online, shown), (Phase::Idle, false));
        act(&mut app, &online, |online, cx| online.start(None, cx));
        share(&mut app, &script, |game| game.seeking(1, Some(ME), 0.));
        assert_eq!(read(&mut app, &online, shown), (Phase::Seeking, true));
    }

    #[gpui_kit::test]
    fn a_game_opened_during_the_check_opens_once_it_answers(cx: &mut gpui_kit::TestAppContext) {
        a_game_opened_during_a_check_opens(cx, |script| {
            script.answer::<calls::ResumeOnline>(None);
        });
    }

    #[gpui_kit::test]
    fn a_game_opened_during_a_check_that_fails_still_opens(cx: &mut gpui_kit::TestAppContext) {
        a_game_opened_during_a_check_opens(cx, |script| {
            script.fail::<calls::ResumeOnline>("Lichess did not answer");
        });
    }

    fn a_game_opened_during_a_check_opens(
        cx: &mut gpui_kit::TestAppContext,
        answer: impl FnOnce(&Script),
    ) {
        let mut held = None;
        let (mut app, script, online) = open_with(cx, |script| {
            answer(script);
            held = Some(script.hold::<calls::ResumeOnline>());
        });
        act(&mut app, &online, |online, cx| online.open(ME, GAME, cx));
        assert_eq!(script.count::<calls::OpenGame>(), 0);
        held.expect("the check is held").release_one(0);
        app.cx().run_until_parked();
        assert_eq!(
            script.calls::<calls::OpenGame>(),
            [vec![json!(ME), json!(GAME)]]
        );
    }

    #[gpui_kit::test]
    fn a_game_refused_after_a_check_that_found_one_leaves_the_found_game(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let found = Resumed {
            id: "Other123".into(),
            account: ME.into(),
        };
        let mut held = None;
        let (mut app, script, online) = open_with(cx, |script| {
            script.answer::<calls::ResumeOnline>(Some(found.clone()));
            script.fail::<calls::OpenGame>("Finish the live game");
            held = Some(script.hold::<calls::ResumeOnline>());
        });
        act(&mut app, &online, |online, cx| online.open(ME, GAME, cx));
        share(&mut app, &script, |game| game.found(&found, 0.));
        assert_eq!(script.count::<calls::OpenGame>(), 0);
        held.expect("the check is held").release_one(0);
        app.cx().run_until_parked();
        assert_eq!(
            script.calls::<calls::OpenGame>(),
            [vec![json!(ME), json!(GAME)]]
        );
        assert_eq!(
            read(&mut app, &online, |online| (
                online.id().to_string(),
                online.phase()
            )),
            (found.id, Phase::Disconnected)
        );
    }

    #[gpui_kit::test]
    fn a_line_sent_before_the_chat_was_read_shows_once(cx: &mut gpui_kit::TestAppContext) {
        for stream_first in [true, false] {
            let (mut app, script, online) = open(cx);
            script.answer::<calls::SendChat>(());
            script.on::<calls::OnlineChat>(|_| {
                let line = |user: &str, text: &str| ChatLine {
                    user: user.into(),
                    text: text.into(),
                    room: ChatRoom::Player,
                };
                Ok(vec![line("Bob", "hello"), line(ME, "Good luck")])
            });
            let chat = script.hold::<calls::OnlineChat>();
            start_game(&mut app, &script, "e2e4 e7e5");
            assert_eq!(chat.held(), 1);
            act(&mut app, &online, |online, cx| {
                online
                    .send_chat("Good luck".into(), ChatRoom::Player, cx)
                    .detach();
            });
            assert_eq!(script.count::<calls::SendChat>(), 1);
            let heard = json!({ "type": "chatLine", "id": GAME, "room": "player",
                "username": ME, "text": "Good luck" });
            if stream_first {
                stream(&mut app, &script, heard);
                chat.release();
                app.cx().run_until_parked();
            } else {
                chat.release();
                app.cx().run_until_parked();
                stream(&mut app, &script, heard);
            }
            let said = read(&mut app, &online, |online| {
                online
                    .chat()
                    .iter()
                    .filter_map(|line| line.text.clone())
                    .collect::<Vec<_>>()
            });
            assert_eq!(said, ["hello", "Good luck"], "stream first: {stream_first}");
        }
    }

    #[gpui_kit::test]
    fn a_window_paints_the_clock_and_chat_of_the_shared_game(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        start_game(&mut app, &script, "e2e4 e7e5");
        let clock = |online: &OnlineState| {
            (
                online.clock_running().map(str::to_string),
                online.clock_text("black"),
            )
        };
        assert_eq!(
            read(&mut app, &online, clock),
            (Some("white".to_string()), "5:00".to_string())
        );
        let read_before = script.count::<calls::OnlineChat>();
        assert!(read_before > 0);
        for (game, text) in [(GAME, "hello"), ("Other123", "lost")] {
            stream(
                &mut app,
                &script,
                json!({ "type": "chatLine", "id": game, "room": "player",
                    "username": "Bob", "text": text }),
            );
        }
        let said = read(&mut app, &online, |online| {
            online
                .chat()
                .iter()
                .filter_map(|line| line.text.clone())
                .collect::<Vec<_>>()
        });
        assert_eq!(said, ["hello"]);
        stream(
            &mut app,
            &script,
            json!({ "type": "gameState", "id": GAME, "moves": "e2e4 e7e5", "wtime": 1000,
                "btime": 300_000, "status": "resign", "winner": "white" }),
        );
        assert_eq!(read(&mut app, &online, clock).0, None);
        assert_eq!(
            read(&mut app, &online, |online| online.phase()),
            Phase::Finished
        );
        assert_eq!(script.count::<calls::OnlineChat>(), read_before + 1);
    }
}

fn started(cx: &mut gpui_kit::TestAppContext) -> (Started, Script) {
    let (mut app, script) = Started::scripted_bare(cx);
    script.answer_online_game();
    app.with_window(|_, cx| {
        kchess_ui_app::online_game::init(cx);
        super::init(cx)
    });
    app.cx().run_until_parked();
    (app, script)
}

fn clock(limit: u64, increment: u64) -> ChallengeTimeControl {
    ChallengeTimeControl::Clock {
        limit: Number::from(limit),
        increment: Number::from(increment),
    }
}

#[test]
fn a_correspondence_start_says_what_it_became() {
    assert!(correspondence_started(None, true).contains("against Lichess AI started"));
    assert!(correspondence_started(Some("Bob".into()), false).contains("sent to @Bob"));
    assert!(correspondence_started(None, false).contains("seek created"));
}

#[test]
fn controls_read_like_lichess() {
    assert_eq!(describe_control(&clock(300, 3)), "5+3");
    assert_eq!(describe_control(&clock(90, 0)), "1.5+0");
    let days = ChallengeTimeControl::Correspondence {
        days: Number::from(1),
    };
    assert_eq!(describe_control(&days), "1 day per move");
    assert_eq!(describe_control(&ChallengeTimeControl::Unlimited), "∞");
}

#[test]
fn a_rematch_with_a_clock_kchess_cannot_ask_for_is_refused() {
    use kchess_contracts::said;
    let rematch = Rematch {
        target: "Bob".into(),
        account: "alice".into(),
        color: shakmaty::Color::Black,
        rated: true,
        minutes: Some(5.),
        increment: Some(3.),
        days: None,
        variant: None,
        fen: None,
    };
    let form = Form::default();
    let asked = rematch_options(rematch.clone(), &form).expect("a whole clock");
    assert_eq!((asked.minutes, asked.increment, asked.days), (5, 3, None));
    let refusal = |changed: Rematch| rematch_options(changed, &form).map_err(|cause| cause.said);
    assert_eq!(
        refusal(Rematch {
            minutes: Some(1.5),
            ..rematch.clone()
        }),
        Err(said::CHECK_INVALID_TIME_CONTROL)
    );
    assert_eq!(
        refusal(Rematch {
            increment: Some(0.5),
            ..rematch.clone()
        }),
        Err(said::CHECK_INVALID_INCREMENT)
    );
    assert_eq!(
        refusal(Rematch {
            days: Some(1.5),
            ..rematch.clone()
        }),
        Err(said::CHECK_INVALID_DAYS_PER_MOVE)
    );
}

#[gpui_kit::test]
fn each_resume_is_counted_as_it_starts(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _script) = started(cx);
    let online = app.with_window(|_, cx| super::handle(cx));
    let before = app.with_window(|_, cx| online.read(cx).resumes);
    app.with_window(|_, cx| super::resume_quietly(online.clone(), true, cx));
    app.with_window(|_, cx| super::resume(online.clone(), cx));
    assert_eq!(app.with_window(|_, cx| online.read(cx).resumes), before + 2);
}

fn settled(app: &mut Started) -> gpui_kit::Entity<super::OnlineState> {
    emit(
        app,
        kchess_contracts::events::CoreEvent::OnlineState(idle(1)),
    );
    let online = app.with_window(|_, cx| super::handle(cx));
    assert!(
        app.with_window(|_, cx| online.read(cx).assistance_allowed()),
        "the startup check has ended"
    );
    online
}

#[gpui_kit::test]
fn the_cores_lock_is_followed(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::events::CoreEvent;
    use kchess_contracts::types::Assistance;
    let (mut app, _script) = started(cx);
    let online = settled(&mut app);
    let (before, after, taken) = app.with_window(|_, cx| {
        online.update(cx, |state, cx| {
            let before = state.assistance_reports;
            state.receive(&CoreEvent::Assistance(Assistance::LiveGame), cx);
            (before, state.assistance_reports, state.assistance)
        })
    });
    assert_eq!((after, taken), (before + 1, Assistance::LiveGame));

    app.with_window(|_, cx| online.update(cx, |state, cx| state.read_assistance(cx)));
    app.cx().run_until_parked();
    assert_eq!(
        app.with_window(|_, cx| online.read(cx).assistance),
        Assistance::Allowed
    );
}

#[gpui_kit::test]
fn games_in_progress_from_before_signing_out_do_not_come_back(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _script) = started(cx);
    let (stale, error) = app.with_window(|_, cx| {
        super::handle(cx).update(cx, |online, cx| {
            online
                .ongoing_loading
                .show_error(kchess_contracts::said::Said::data("Lichess did not answer"));
            let asked = online.ongoing_loading.current();

            online.refresh_ongoing(cx);
            (
                online.ongoing_loading.is_current(asked),
                online.ongoing_loading.error(),
            )
        })
    });
    assert!(!stale);
    assert_eq!(error, None);
}

fn ongoing(id: &str, speed: &str, my_turn: bool) -> kchess_contracts::types::OngoingGame {
    serde_json::from_value(serde_json::json!({
        "gameId": id,
        "account": "alice",
        "opponent": { "name": "bob" },
        "fen": "8/8/8/8/8/8/8/8 w - - 0 1",
        "isMyTurn": my_turn,
        "variant": "standard",
        "speed": speed,
        "rated": false,
    }))
    .expect("an ongoing game")
}

#[test]
fn only_a_correspondence_game_that_just_turned_to_you_is_your_move() {
    let game = ongoing("abc", "correspondence", true);
    assert!(super::is_your_move_now(&game, Some(false), "other"));

    assert!(!super::is_your_move_now(
        &ongoing("abc", "blitz", true),
        Some(false),
        "other"
    ));

    assert!(!super::is_your_move_now(
        &ongoing("abc", "correspondence", false),
        Some(false),
        "other"
    ));

    assert!(!super::is_your_move_now(&game, Some(true), "other"));
    assert!(!super::is_your_move_now(&game, None, "other"));

    assert!(!super::is_your_move_now(&game, Some(false), "abc"));
}

#[gpui_kit::test]
fn the_current_answer_for_games_in_progress_lands(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script) = started(cx);
    settled(&mut app);
    script
        .answer::<calls::LoadData>(kchess_ui_app::fixtures::signed_in(&["alice"]))
        .fail::<calls::OngoingGames>("Lichess did not answer");
    app.with_window(|_, cx| {
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx))
    });
    app.cx().run_until_parked();
    app.with_window(|_, cx| {
        super::handle(cx).update(cx, |online, cx| {
            assert!(!online.ongoing_loaded);
            online.refresh_ongoing(cx);
        });
    });
    app.cx().run_until_parked();
    assert_eq!(script.count::<calls::OngoingGames>(), 1);
    assert!(app.with_window(|_, cx| super::handle(cx).read(cx).ongoing_loaded));
}

#[gpui_kit::test]
fn starting_a_game_is_busy_until_the_core_answers(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script) = started(cx);
    settled(&mut app);
    script.fail::<calls::StartOnline>("Lichess did not answer");
    let busy = app.with_window(|_, cx| {
        super::handle(cx).update(cx, |online, cx| {
            online.start(None, cx);
            online.busy
        })
    });
    assert!(busy);
    app.cx().run_until_parked();
    assert_eq!(script.count::<calls::StartOnline>(), 1);
    assert!(!app.with_window(|_, cx| super::handle(cx).read(cx).busy));
}
