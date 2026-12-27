use super::*;
use crate::Tab;
use kchess_ui_nav::page::PageView;

const FOLLOWING: u64 = 40;

const BOARDS: u64 = 50;

fn games_update(session: u64, games: Vec<Value>, ended: Option<&str>) -> CoreEvent {
    let mut update = json!({ "session": session, "games": games });
    if let Some(error) = ended {
        update["ended"] = json!(true);
        if !error.is_empty() {
            update["error"] = json!({ "id": "said-data", "args": { "text": error } });
        }
    }
    CoreEvent::WatchGames(from(update))
}

fn being_opened_again(session: u64) -> CoreEvent {
    CoreEvent::WatchGames(from(json!({
        "session": session, "games": [],
        "reconnecting": { "id": "said-data", "args": { "text": "Reconnecting" } },
    })))
}

fn presence() -> Value {
    json!({ "users": {
        "carol": { "online": true, "playing": true, "playingId": "carolgame" },
        "dave": { "online": true, "playing": false },
        "erin": { "online": false, "playing": false },
    }, "latencyMs": 10 })
}

fn current_game(
    call: calls::CurrentGame,
) -> Result<kchess_contracts::types::PlayerGame, kchess_contracts::CoreError> {
    Ok(from(json!({
        "gameId": now(call.username.as_str()),
        "ongoing": true,
    })))
}

fn following(cx: &mut gpui_kit::TestAppContext) -> Watch {
    let mut page = open_with(cx, &["carol", "dave", "erin"], |script| {
        script
            .answer::<calls::Presence>(from(presence()))
            .answer::<calls::WatchPlayersGames>(FOLLOWING)
            .answer::<calls::WatchGames>(BOARDS)
            .answer::<calls::AddWatchedGames>(())
            .on::<calls::CurrentGame>(current_game);
    });
    page.show();
    page.tab(Tab::Friends);
    page
}

#[gpui_kit::test]
fn following_lists_the_followed_players_games(cx: &mut gpui_kit::TestAppContext) {
    let mut page = following(cx);
    assert_eq!(
        page.script.count::<calls::Presence>(),
        1,
        "once, as the page shows"
    );
    let streamed = page.script.calls::<calls::WatchPlayersGames>();
    assert_eq!(
        streamed.last(),
        Some(&vec![json!(["carol", "dave", "erin"])])
    );
    assert!(page.read(|page| {
        page.presence
            .get("dave")
            .is_some_and(|presence| presence.online)
    }));
    assert!(!page.read(|page| {
        page.presence
            .get("erin")
            .is_some_and(|presence| presence.online)
    }));

    page.click(("watch-friend-game", 0usize));
    assert_eq!(page.last_watched(), json!({ "gameId": now("carol") }));

    page.emit(games_update(
        FOLLOWING,
        vec![live_game("daveerin", "dave", "erin")],
        None,
    ));
    assert!(page.shows(("watch-following-game", 0usize)));
    page.click(("watch-following-watch", 0usize));
    assert_eq!(page.last_watched(), json!({ "gameId": "daveerin" }));

    page.click(("watch-following-board", 0usize));
    assert!(page.read(|page| page.on_boards("daveerin")));
    assert_eq!(
        page.script.count::<calls::WatchGames>(),
        0,
        "streamed once the boards are shown"
    );
    assert_eq!(
        page.label(("watch-following-board", 0usize)).as_deref(),
        Some("On the boards")
    );

    let reads = page.script.count::<calls::Presence>();
    page.click("watch-friends-refresh");
    assert_eq!(page.script.count::<calls::Presence>(), reads + 1);

    page.emit(being_opened_again(FOLLOWING));
    assert!(page.shows("watch-following-reconnecting"));
    assert!(!page.shows("watch-following-error"));
    page.emit(games_update(FOLLOWING, Vec::new(), Some("")));
    assert!(page.shows("watch-following-error"));
    assert!(!page.shows("watch-following-reconnecting"));
    page.click("watch-friends-refresh");
    let stopped = page.script.count::<calls::StopGames>();
    page.tab(Tab::Tv);
    assert_eq!(page.script.count::<calls::StopGames>(), stopped + 1);
}

#[gpui_kit::test]
fn following_says_when_nobody_plays(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &["dave"], |script| {
        script
            .answer::<calls::Presence>(from(json!({ "users": {
                "dave": { "online": false, "playing": false },
            }, "latencyMs": 1 })))
            .answer::<calls::WatchPlayersGames>(FOLLOWING);
    });
    page.show();
    page.tab(Tab::Friends);
    assert!(page.shows("watch-friends-none"));
}

#[gpui_kit::test]
fn following_with_nobody_followed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |_| {});
    page.show();
    page.tab(Tab::Friends);
    assert!(!page.shows("watch-friends-none"));
    assert_eq!(page.script.count::<calls::WatchPlayersGames>(), 0);
    assert_eq!(page.script.count::<calls::Presence>(), 0);
}

#[gpui_kit::test]
fn following_failures_say_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &["dave"], |script| {
        script
            .fail::<calls::Presence>("Lichess is not answering")
            .fail::<calls::WatchPlayersGames>("The stream failed");
    });
    page.show();
    page.tab(Tab::Friends);
    assert!(page.read(|page| page.presence_error.is_some()));
    assert!(page.shows("watch-following-error"));
    assert!(!page.shows("watch-friends-none"), "unknown, not none");
}

#[gpui_kit::test]
fn a_streams_early_update_is_shown_once_it_starts(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &["dave", "erin"], |script| {
        script
            .answer::<calls::Presence>(from(presence()))
            .answer::<calls::WatchPlayersGames>(FOLLOWING);
    });
    page.show();
    let held = page.script.hold::<calls::WatchPlayersGames>();
    page.tab(Tab::Friends);
    page.emit(games_update(
        FOLLOWING,
        vec![live_game("daveerin", "dave", "erin")],
        None,
    ));
    page.emit(games_update(99, Vec::new(), None));
    assert!(!page.shows(("watch-following-game", 0usize)));
    drop(held);
    page.settle();
    assert!(page.shows(("watch-following-game", 0usize)));
}

#[gpui_kit::test]
fn tvs_other_games_are_watched_and_added_to_the_boards(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script
            .answer::<calls::TvChannelGames>(from(json!([
                live_game("moregam1", "Fast", "Faster"),
                live_game("moregam2", "Slow", "Slower"),
            ])))
            .answer::<calls::WatchGames>(BOARDS)
            .answer::<calls::AddWatchedGames>(());
    });
    page.show();
    assert!(
        !page.shows(("watch-more-board", 0usize)),
        "not before a game is on"
    );
    page.emit(frame(1, "watched1", json!({})));
    page.click("watch-more-toggle");
    page.reveal(("watch-more-board", 1usize));
    page.reveal(("watch-more-add", 1usize));
    page.click(("watch-more-add", 0usize));
    page.click(("watch-more-add", 1usize));
    assert_eq!(
        page.read(|page| page.games.picked.clone()),
        ["moregam1", "moregam2"]
    );
    assert_eq!(boards_streams(&page), (0, 0), "not while TV is shown");

    let asked = page.script.count::<calls::TvChannelGames>();
    page.on_page(|page, _, cx| page.load_more_games("best", cx));
    assert_eq!(page.script.count::<calls::TvChannelGames>(), asked);

    page.reveal(("watch-more-board", 1usize));
    page.click(("watch-more-board", 1usize));
    assert_eq!(page.last_watched(), json!({ "gameId": "moregam2" }));

    page.tab(Tab::Boards);
    assert_eq!(
        page.script.calls::<calls::WatchGames>(),
        [[json!(["moregam1", "moregam2"])]]
    );
}

#[gpui_kit::test]
fn tvs_other_games_that_fail_are_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script.fail::<calls::TvChannelGames>("Lichess is not answering");
    });
    page.show();
    page.emit(frame(1, "watched1", json!({})));
    assert!(page.shows("watch-more-error"));
    page.script
        .answer::<calls::TvChannelGames>(from(json!([live_game("moregam1", "A", "B")])));
    page.click("watch-more-retry");
    assert!(!page.shows("watch-more-error"));
    page.click("watch-more-toggle");
    assert!(page.shows(("watch-more-board", 0usize)));
}

#[gpui_kit::test]
fn the_boards_side_by_side(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script
            .answer::<calls::WatchGames>(BOARDS)
            .answer::<calls::AddWatchedGames>(());
    });
    page.show();
    page.tab(Tab::Boards);
    assert!(!page.shows(("watch-board", 0usize)), "nothing picked");

    page.on_page(|page, _, cx| {
        page.add_board("sidebyb1".into(), cx);
        page.add_board("sidebyb2".into(), cx);
        page.add_board("sidebyb1".into(), cx);
    });

    assert_eq!(
        page.script.calls::<calls::WatchGames>(),
        [[json!(["sidebyb1"])]]
    );
    assert_eq!(
        page.script.calls::<calls::AddWatchedGames>(),
        [[json!(BOARDS), json!(["sidebyb2"])]]
    );
    assert!(page.shows(("watch-board-status", 0usize)));
    page.on_page(|page, _, cx| page.add_board("sidebyb3".into(), cx));
    assert_eq!(page.script.count::<calls::AddWatchedGames>(), 2);
    let mut over = live_game("sidebyb2", "Gina", "Hal");
    over["finished"] = json!(true);
    over["winner"] = json!("black");
    over["status"] = json!("resign");
    page.emit(games_update(
        BOARDS,
        vec![
            live_game("sidebyb1", "Eve", "Finn"),
            over,
            live_game("x", "Not", "Picked"),
        ],
        None,
    ));
    assert_eq!(
        page.read(|page| page.games.boards.len()),
        2,
        "only the games picked"
    );
    assert!(page.shows(("watch-board", 2usize)));

    page.reveal(("watch-board-remove", 0usize));
    page.click(("watch-board-remove", 0usize));
    assert_eq!(
        page.script.calls::<calls::WatchGames>().last(),
        Some(&vec![json!(["sidebyb2", "sidebyb3"])])
    );
    assert_eq!(page.script.calls::<calls::StopGames>(), [[json!(BOARDS)]]);

    page.reveal(("watch-board", 0usize));
    page.click(("watch-board", 0usize));
    assert_eq!(page.read(|page| page.tab), Tab::Friends);
    assert_eq!(page.last_watched(), json!({ "gameId": "sidebyb2" }));

    page.tab(Tab::Boards);
    page.on_page(|page, _, cx| {
        page.remove_board("sidebyb2", cx);
        page.remove_board("sidebyb3", cx);
        page.remove_board("sidebyb3", cx);
    });
    assert!(page.read(|page| page.games.picked.is_empty()));
    assert!(!page.shows(("watch-board", 0usize)));
}

fn boards_streams(page: &Watch) -> (usize, usize) {
    (
        page.script.count::<calls::WatchGames>(),
        page.script.count::<calls::StopGames>(),
    )
}

fn boards_script(script: &kchess_ui_app::scripted::Script) {
    script
        .answer::<calls::WatchGames>(BOARDS)
        .answer::<calls::AddWatchedGames>(());
}

#[gpui_kit::test]
fn picked_boards_are_streamed_only_on_their_tab(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], boards_script);
    page.show();
    page.on_page(|page, _, cx| page.add_board("sidebyb1".into(), cx));
    page.on_page(|page, _, cx| page.add_board("sidebyb2".into(), cx));
    assert!(page.read(|page| page.on_boards("sidebyb1") && page.on_boards("sidebyb2")));
    assert_eq!(boards_streams(&page), (0, 0), "picked on TV: only recorded");

    page.tab(Tab::Boards);
    assert_eq!(
        page.script.calls::<calls::WatchGames>(),
        [[json!(["sidebyb1", "sidebyb2"])]],
        "one start, with every pick"
    );
    page.emit(games_update(
        BOARDS,
        vec![live_game("sidebyb1", "Eve", "Finn")],
        None,
    ));

    page.tab(Tab::Streamers);
    assert_eq!(boards_streams(&page), (1, 1), "stopped on leaving");
    assert_eq!(
        page.read(|page| page.games.boards.len()),
        1,
        "the last known games stay"
    );

    page.reconnect();
    page.on_page(|page, window, cx| {
        page.hidden(cx);
        page.shown(window, cx);
    });
    assert_eq!(boards_streams(&page), (1, 1), "none opened on another tab");

    page.tab(Tab::Boards);
    assert_eq!(boards_streams(&page), (2, 1));
    page.reconnect();
    assert_eq!(boards_streams(&page).0, 3, "reopened after a reconnect");
}

#[gpui_kit::test]
fn opening_a_game_from_the_boards_leaves_no_stream(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        boards_script(script);
        script.on::<calls::CurrentGame>(current_game);
    });
    page.show();
    page.tab(Tab::Boards);
    page.on_page(|page, _, cx| page.add_board("sidebyb1".into(), cx));
    assert_eq!(boards_streams(&page), (1, 0));
    page.click(("watch-board", 0usize));
    assert_eq!(page.read(|page| page.tab), Tab::Friends);
    assert_eq!(boards_streams(&page), (1, 1));

    page.tab(Tab::Boards);
    page.on_page(|page, _, cx| page.watch_player("carol", cx));
    assert_eq!(page.read(|page| page.tab), Tab::Friends);
    assert_eq!(boards_streams(&page), (2, 2));

    let starting = page.script.hold::<calls::WatchGames>();
    page.tab(Tab::Boards);
    page.click(("watch-board", 0usize));
    drop(starting);
    page.settle();
    assert_eq!(boards_streams(&page), (3, 3), "one still opening too");
}

#[gpui_kit::test]
fn the_boards_stream_ending_is_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script
            .answer::<calls::WatchGames>(BOARDS)
            .answer::<calls::AddWatchedGames>(());
    });
    page.show();
    page.tab(Tab::Boards);
    page.on_page(|page, _, cx| {
        for index in 0..14 {
            page.add_board(format!("sideby{index:02}"), cx);
        }
    });
    assert_eq!(page.read(|page| page.games.picked.len()), 12);
    assert!(page.read(|page| page.boards_full()));
    page.emit(being_opened_again(BOARDS));
    assert!(page.shows("watch-boards-reconnecting"));
    assert!(!page.shows("watch-boards-error"));
    page.emit(games_update(BOARDS, Vec::new(), None));
    assert!(!page.shows("watch-boards-reconnecting"));
    page.emit(games_update(BOARDS, Vec::new(), Some("Lichess closed it")));
    assert!(page.shows("watch-boards-error"));
    let opened = page.script.count::<calls::WatchGames>();
    page.click("watch-boards-retry");
    assert_eq!(page.script.count::<calls::WatchGames>(), opened + 1);
    assert!(!page.shows("watch-boards-error"));

    page.script.fail::<calls::WatchGames>("No stream");
    page.on_page(|page, _, cx| page.start_boards(cx));
    assert!(page.shows("watch-boards-error"));
    page.script.answer::<calls::WatchGames>(BOARDS + 1);
    page.reconnect();
    assert!(!page.shows("watch-boards-error"));

    page.on_page(|page, _, cx| page.remove_board("sideby00", cx));
    page.script.fail::<calls::AddWatchedGames>("Full");
    page.on_page(|page, _, cx| page.add_board("lateboar".into(), cx));
    assert!(page.shows("watch-boards-error"));
}

#[gpui_kit::test]
fn streamers_are_listed_and_watched(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script
            .answer::<calls::LiveStreamers>(from(json!([
                { "name": "streamy", "title": "IM", "status": "Speedruns!" },
                { "name": "quiet", "headline": "Chess talk" },
            ])))
            .on::<calls::CurrentGame>(current_game);
    });
    page.show();
    page.tab(Tab::Streamers);
    assert_eq!(page.script.count::<calls::LiveStreamers>(), 1);
    assert!(page.shows_label("Watch IM streamy"));
    page.click(("watch-streamer", 1usize));
    assert_eq!(page.last_watched(), json!({ "gameId": now("quiet") }));
    assert_eq!(
        page.read(|page| page.tab),
        Tab::Streamers,
        "stays on the tab"
    );

    page.script.answer::<calls::LiveStreamers>(Vec::new());
    page.click("watch-streamers-refresh");
    assert!(page.shows("watch-streamers-none"));

    page.script
        .fail::<calls::LiveStreamers>("Lichess is not answering");
    page.click("watch-streamers-refresh");
    assert!(!page.shows("watch-streamers-none"));
    assert!(page.read(|page| page.games.streamers_load.error().is_some()));
}

#[gpui_kit::test]
fn simuls_are_listed_and_watched(cx: &mut gpui_kit::TestAppContext) {
    let simul = |id: &str, running: bool, game: Option<&str>| {
        let mut simul = json!({
            "id": id, "name": format!("{id} simul"), "host": format!("{id}host"),
            "hostTitle": "GM", "hostRating": 2600, "variants": ["Standard"],
            "running": running, "applicants": 1, "pairings": 20,
            "startsAt": 1_900_000_000_000_i64,
        });
        if let Some(game) = game {
            simul["hostGame"] = json!(game);
        }
        simul
    };
    let mut page = open_with(cx, &[], |script| {
        script
            .answer::<calls::CurrentSimuls>(from(json!([
                simul("on", true, Some("hostgame")),
                simul("nogame", true, None),
                simul("later", false, None),
            ])))
            .on::<calls::CurrentGame>(current_game);
    });
    page.show();
    page.tab(Tab::Simuls);
    assert!(page.shows_label("Watch on simul"));
    page.click(("watch-simul", 0usize));
    assert_eq!(page.last_watched(), json!({ "gameId": "hostgame" }));
    page.click(("watch-simul", 1usize));
    assert_eq!(page.last_watched(), json!({ "gameId": now("nogamehost") }));
    let watches = page.watched().len();
    page.click(("watch-simul", 2usize));
    assert_eq!(
        page.watched().len(),
        watches,
        "not running: nothing to watch"
    );

    page.script.answer::<calls::CurrentSimuls>(Vec::new());
    page.click("watch-simuls-refresh");
    assert!(page.shows("watch-simuls-none"));
}

#[gpui_kit::test]
fn the_tab_is_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.click_label("Streamers");
    assert_eq!(page.read(|page| page.tab), Tab::Streamers);
    let kept = page.read_with(|_, cx| crate::prefs::get(cx).watch_tab);
    assert_eq!(kept.map(|tab| json!(tab)), Some(json!("streamers")));
    let places = page.read_with(|_, cx| WatchPage::places(cx).len());
    assert_eq!(places, 6);
}

fn now(player: &str) -> String {
    format!("{:0<8}", &player[..player.len().min(8)])
}
