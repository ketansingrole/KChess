mod scripted {
    use gpui_kit::Entity;
    use gpui_kit::component::WindowExt as _;
    use kchess_contracts::calls;
    use kchess_contracts::events::CoreEvent;
    use kchess_contracts::types::{
        Account, AppData, OnlineAction, OnlineConnection, PresenceReport, Resumed, Revised,
        StartResult, UsageReport, UserPresence,
    };
    use kchess_domain::online_game::model::Offer;
    use kchess_domain::online_game::server::ServerEvent;
    use kchess_ui_app::core::{AppCore, ClientEvent};
    use kchess_ui_app::scripted::Script;
    use kchess_ui_board::testing::Started;
    use serde_json::{Value, json};

    use super::super::{OnlineState, Phase};

    const ME: &str = "alice";
    const GAME: &str = "Game1234";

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
        script
            .answer::<calls::LoadData>(data(&[ME]))
            .answer::<calls::Usage>(UsageReport::default())
            .answer::<calls::ChesscomAccounts>(Vec::new())
            .answer::<calls::Challenges>(Vec::new())
            .answer::<calls::JoinedTournaments>(Vec::new())
            .answer::<calls::StayConnected>(())
            .answer::<calls::WatchOnline>(Revised {
                revision: 0,
                value: None,
            })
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
            .on::<calls::Presence>(|call| {
                Ok(everyone_online_and_playing(call.usernames.as_slice()))
            });
        more(&script);
        app.with_window(|_, cx| {
            kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx))
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| super::super::init(cx));
        app.cx().run_until_parked();
        emit(&mut app, CoreEvent::OnlineRevised(numbered(1, idle(1))));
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

    fn emit(app: &mut Started, event: CoreEvent) {
        app.with_window(|_, cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| cx.emit(ClientEvent::Event(event)));
        });
        app.cx().run_until_parked();
    }

    fn stream(app: &mut Started, event: Value) {
        emit(app, CoreEvent::OnlineEvent(ServerEvent::read(&event)));
    }

    fn notices(app: &mut Started) -> usize {
        app.with_window(|window, cx| window.notifications(cx).len())
    }

    fn start_game(app: &mut Started, moves: &str) {
        stream(
            app,
            json!({ "type": "gameStart", "game": {
                "gameId": GAME, "speed": "blitz", "color": "white", "rated": true,
                "opponent": { "id": "bob", "username": "Bob" }, "compat": { "board": true },
            } }),
        );
        stream(
            app,
            json!({ "type": "gameFull", "id": GAME, "rated": true, "speed": "blitz",
                "clock": { "initial": 300_000, "increment": 3000 },
                "variant": { "key": "standard" }, "initialFen": "startpos",
                "white": { "id": ME, "name": ME, "rating": 1500 },
                "black": { "id": "bob", "name": "Bob", "rating": 1600 },
                "state": { "type": "gameState", "moves": moves, "wtime": 300_000,
                    "btime": 300_000, "status": "started" } }),
        );
    }

    fn numbered(revision: u64, report: OnlineConnection) -> Revised<Option<OnlineConnection>> {
        Revised {
            revision,
            value: Some(report),
        }
    }

    fn lost(session: u64) -> OnlineConnection {
        serde_json::from_value(json!({
            "session": session, "account": ME, "gameId": GAME, "lane": "game",
            "phase": "disconnected",
        }))
        .expect("a connection report")
    }

    #[gpui_kit::test]
    fn an_older_report_arriving_late_does_not_replace_a_newer_one(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (mut app, _script, online) = open(cx);
        emit(&mut app, CoreEvent::OnlineRevised(numbered(3, lost(1))));
        assert_eq!(
            read(&mut app, &online, |online| online.phase),
            Phase::Disconnected
        );
        emit(&mut app, CoreEvent::OnlineRevised(numbered(2, idle(1))));
        assert_eq!(
            read(&mut app, &online, |online| online.phase),
            Phase::Disconnected
        );
        emit(&mut app, CoreEvent::OnlineState(idle(1)));
        assert_eq!(
            read(&mut app, &online, |online| online.phase),
            Phase::Disconnected
        );
        emit(&mut app, CoreEvent::OnlineRevised(numbered(4, idle(1))));
        assert_eq!(read(&mut app, &online, |online| online.phase), Phase::Idle);
    }

    #[gpui_kit::test]
    fn the_first_check_holds_the_page_in_checking_until_it_answers(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let mut held = None;
        let (mut app, _script, online) = open_with(cx, |script| {
            script.answer::<calls::ResumeOnline>(None);
            held = Some(script.hold::<calls::ResumeOnline>());
        });
        let held = held.expect("the check is held");
        assert_eq!(
            read(&mut app, &online, |online| online.phase()),
            Phase::Checking
        );
        assert!(!read(&mut app, &online, |online| online.assistance_allowed()));
        emit(&mut app, CoreEvent::OnlineRevised(numbered(2, idle(1))));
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

    #[gpui_kit::test]
    fn a_report_sent_while_the_snapshot_is_read_is_kept(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        script.answer::<calls::WatchOnline>(numbered(5, idle(1)));
        let held = script.hold::<calls::WatchOnline>();
        app.with_window(|_, cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| cx.emit(ClientEvent::Reconnected));
        });
        app.cx().run_until_parked();
        emit(&mut app, CoreEvent::OnlineRevised(numbered(6, lost(1))));
        held.release_one(0);
        app.cx().run_until_parked();
        assert_eq!(
            read(&mut app, &online, |online| online.phase),
            Phase::Disconnected
        );
    }

    fn idle(session: u64) -> OnlineConnection {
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
        start_game(&mut app, "");
        let before = notices(&mut app);
        act(&mut app, &online, |online, cx| {
            online.play("e2e4".into(), cx)
        });
        assert_eq!(
            script.calls::<calls::PlayOnline>(),
            [vec![json!(GAME), json!("e2e4"), json!(0)]]
        );
        let (phase, status) = read(&mut app, &online, |online| {
            (online.phase, online.model.online_status.clone())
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
        let (status, busy) = read(&mut app, &online, |online| {
            (online.model.online_status.clone(), online.busy)
        });
        assert_eq!(
            (status, busy),
            (Some(kchess_contracts::said::RECONNECTING), false)
        );
        assert_eq!(script.count::<calls::PlayOnline>(), 1);
    }

    #[gpui_kit::test]
    fn no_move_is_sent_without_a_game_or_while_looking_back(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script, online) = open(cx);
        act(&mut app, &online, |online, cx| {
            online.play("e2e4".into(), cx)
        });
        assert_eq!(script.count::<calls::PlayOnline>(), 0);
        start_game(&mut app, "e2e4 e7e5");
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
        start_game(&mut app, "e2e4 e7e5");
        act(&mut app, &online, |online, cx| {
            online.action(OnlineAction::OfferDraw, cx)
        });
        assert_eq!(
            script.calls::<calls::OnlineAction>(),
            [vec![json!(GAME), json!("offerDraw")]]
        );
        assert_eq!(
            read(&mut app, &online, |online| online.model.draw_offer),
            Offer::Mine
        );
        script.fail::<calls::OnlineAction>("Lichess did not answer");
        let before = notices(&mut app);
        act(&mut app, &online, |online, cx| {
            online.action(OnlineAction::Takeback, cx)
        });
        assert_eq!(notices(&mut app), before + 1);
        let (phase, takeback) = read(&mut app, &online, |online| {
            (online.phase, online.model.takeback_offer)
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
        emit(&mut app, CoreEvent::OnlineRechecked(Some(resumed)));
        let (game, account, phase) = read(&mut app, &online, |online| {
            (
                online.model.online_id.clone(),
                online.model.online_account.clone(),
                online.phase,
            )
        });
        assert_eq!((game.as_str(), account.as_str()), (GAME, ME));
        assert_eq!(phase, Phase::Disconnected);
        assert_eq!(script.count::<calls::ResumeOnline>(), asked);
    }
}
