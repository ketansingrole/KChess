use super::*;
use super::{from, open_with};
use crate::Action;
use crate::Tab;
use crate::live;
use kchess_contracts::types::TvChannel;
use kchess_contracts::types::WatchPhase;
use kchess_ui_nav::page::PageAction as _;
use kchess_ui_nav::page::PageView;
use serde_json::json;
use std::time::Duration;

#[gpui_kit::test]
fn tv_keeps_other_boards_folded_until_requested(cx: &mut gpui_kit::TestAppContext) {
    let mut watch = open_with(cx, &[], |_| {});
    watch.show();
    watch.on_page(|page, _, cx| {
        let game = json!({
            "gameId": "game0001", "white": {"name": "White"}, "black": {"name": "Black"},
            "orientation": "white", "fen": kchess_domain::rules::INITIAL_FEN
        });
        let mut frame = game.clone();
        frame["session"] = json!(1);
        frame["source"] = json!("tv");
        frame["variant"] = json!("standard");
        frame["finished"] = json!(false);
        frame["previous"] = json!([game]);
        page.games.more = from(json!([{
            "id": "game0002", "white": {"name": "Alice"}, "black": {"name": "Bob"},
            "variant": "standard", "finished": false, "fen": kchess_domain::rules::INITIAL_FEN
        }]));
        page.live.set_frame(from(frame), cx);
        cx.notify();
    });
    watch.drawn(|window, _| {
        use gpui_kit::test::TestWindowExt as _;
        let bottom = window.find(("watch-player", 1usize)).bounds().bottom();
        assert!(bottom <= window.viewport_size().height);
    });
    let live = ("watch-more-board", 0usize);
    let past = ("watch-past-board", 0usize);
    assert!(!watch.shows(live));
    assert!(!watch.shows(past));
    watch.click("watch-more-toggle");
    assert!(watch.shows(live));
    assert!(watch.shows(past));
    watch.click("watch-more-toggle");
    assert!(!watch.shows(live));
    assert!(!watch.shows(past));
}

fn channel_target(channel: &str) -> Value {
    json!({ "channel": channel })
}

fn game_target(game: &str) -> Value {
    json!({ "gameId": game })
}

fn state(session: u64, phase: &str, message: Option<&str>, kind: Option<&str>) -> CoreEvent {
    let mut state = json!({ "session": session, "phase": phase });
    if let Some(message) = message {
        state["message"] = json!({ "id": "said-data", "args": { "text": message } });
    }
    if let Some(kind) = kind {
        state["kind"] = json!(kind);
    }
    CoreEvent::WatchState(from(state))
}

fn player_at(page: &mut Watch, slot: usize) -> Option<String> {
    page.label(("watch-player", slot))
}

#[gpui_kit::test]
fn tv_lists_the_channels_and_a_row_watches_its_game(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    assert_eq!(page.watched(), [channel_target("best")]);
    assert_eq!(page.script.count::<calls::TvChannels>(), 1);
    for name in ["Featured", "Bullet", "Blitz", "Atomic"] {
        assert!(page.shows_label(name), "{name} listed");
    }

    page.click(("watch-channel", 2usize));
    assert_eq!(page.last_watched(), channel_target("blitz"));
    assert_eq!(page.selected(("watch-channel", 2usize)), Some(true));
    assert_eq!(page.selected(("watch-channel", 1usize)), Some(false));
    let games = page.script.calls::<calls::TvChannelGames>();
    assert_eq!(
        games.last().map(|args| args[0].clone()),
        Some(json!("blitz"))
    );
    let kept = page.read_with(|_, cx| crate::prefs::get(cx).watch_channel.clone());
    assert_eq!(kept.as_deref(), Some("blitz"));

    let asked = page.script.count::<calls::TvChannelGames>();
    page.click(("watch-channel", 0usize));
    assert_eq!(page.last_watched(), channel_target("featured"));
    assert_eq!(page.script.count::<calls::TvChannelGames>(), asked);

    page.click("watch-channels-refresh");
    assert_eq!(page.script.count::<calls::TvChannels>(), 2);
}

#[gpui_kit::test]
fn a_channels_game_shows_its_players_moves_and_clocks(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(7, "other", json!({})));
    assert_eq!(
        page.read(|page| page.live.game.frame().map(|frame| frame.game_id.clone())),
        None,
        "another watch's frame"
    );

    page.emit(frame(1, "watched1", json!({})));
    assert_eq!(
        page.read(|page| page.live.game.frame().map(|frame| frame.game_id.clone()))
            .as_deref(),
        Some("watched1")
    );
    assert!(page.shows("chess-board"));
    assert_eq!(player_at(&mut page, 0).as_deref(), Some("Bob"));
    assert_eq!(player_at(&mut page, 1).as_deref(), Some("Alice"));
    assert!(page.shows("watch-moves"));
    assert!(page.shows("watch-analyse"));
    assert!(page.shows("watch-stop"));
    assert_eq!(
        page.read(|page| page.live.game.phase()),
        Some(WatchPhase::Connected)
    );
    assert_eq!(page.read(|page| page.live.steps()), Some((2, 2)));
    let info =
        page.read(|page| live::info_line(page.live.game.frame().expect("a frame"), &page.channels));
    assert_eq!(info, "3+2 · Rated · Blitz");

    let asked = page.script.calls::<calls::Crosstable>();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (asked[0][0].clone(), asked[0][1].clone()),
        (json!("Alice"), json!("Bob"))
    );

    let black = page.read(|page| page.live.clock(shakmaty::Color::Black));
    let white = page.read(|page| page.live.clock(shakmaty::Color::White));
    assert_eq!(black, Some(("2:55".to_string(), false)));
    assert!(white.as_ref().is_some_and(|(_, running)| *running));
}

#[gpui_kit::test]
fn a_pairing_that_met_before_shows_its_head_to_head(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script.answer::<calls::Crosstable>(from(json!({
            "users": { "alice": 3.5, "bob": 1.5 }, "nbGames": 5,
            "matchup": { "users": { "alice": 1.0, "bob": 0.0 }, "nbGames": 1 },
        })));
    });
    page.show();
    page.emit(frame(1, "watched1", json!({})));
    assert!(page.shows("watch-h2h"));
    assert_eq!(
        page.label(("watch-h2h-row", 0usize)).as_deref(),
        Some("GM Bob: this match 0, all time 1½")
    );
    assert_eq!(
        page.label(("watch-h2h-row", 1usize)).as_deref(),
        Some("Alice: this match 1, all time 3½")
    );

    page.on_page(|page, window, cx| page.act(live::Action::Flip, window, cx));
    assert_eq!(
        page.label(("watch-h2h-row", 0usize)).as_deref(),
        Some("Alice: this match 1, all time 3½")
    );
}

#[gpui_kit::test]
fn a_frame_before_the_watch_starts_is_shown_once_it_does(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |_| {});
    let held = page.script.hold::<calls::Watch>();
    page.show();
    page.emit(frame(1, "early", json!({})));
    assert_eq!(
        page.read(|page| page.live.game.frame().map(|frame| frame.game_id.clone())),
        None,
        "kept for the watch"
    );
    drop(held);
    page.settle();
    assert_eq!(
        page.read(|page| page.live.game.frame().map(|frame| frame.game_id.clone()))
            .as_deref(),
        Some("early")
    );
}

#[gpui_kit::test]
fn the_moves_step_back_and_back_to_live_follows_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(
        1,
        "watched1",
        json!({
            "moves": ["e2e4", "e7e5", "g1f3"], "movesBehind": 1,
            "fen": "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2",
            "lastMove": "g1f3",
        }),
    ));
    assert_eq!(page.read(|page| page.live.steps()), Some((4, 4)));
    assert!(page.shows("watch-moves-behind"));
    assert!(!page.shows("watch-back-live"));
    page.on_page(|page, window, cx| crate::game::surface::Steps::step_to(page, 1, window, cx));
    assert_eq!(page.read(|page| page.live.steps()), Some((1, 4)));
    assert!(page.shows("watch-back-live"));
    page.click("watch-back-live");
    assert_eq!(page.read(|page| page.live.steps()), Some((4, 4)));

    page.click("watch-analyse");
    let opened = page.opened_on_board();
    assert!(
        matches!(&opened[..], [Open::Exported { id, .. }] if id == "watched1"),
        "{opened:?}"
    );
}

#[gpui_kit::test]
fn analyse_flip_and_stop(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(1, "watched1", json!({})));
    let actions = page.read_with(<WatchPage as PageView>::actions);
    assert!(actions.contains(&Action::Live(live::Action::Analyse)));
    assert!(actions.contains(&Action::Live(live::Action::Stop)));
    for action in [
        live::Action::Analyse,
        live::Action::Stop,
        live::Action::AllBoards,
    ] {
        assert!(Action::Live(action).info().id.starts_with("watch:"));
    }

    page.on_page(|page, window, cx| crate::game::surface::Steps::step_to(page, 1, window, cx));
    page.click("watch-analyse");
    let opened = page.opened_on_board();
    assert!(
        matches!(&opened[..], [Open::Pgn { opening, pgn, .. }] if opening.ply == 1 && pgn.contains("[White \"Alice\"]")),
        "{opened:?}"
    );
    drop(opened);

    let watch = page.page.clone();
    page.in_window(move |window, cx| {
        <WatchPage as PageView>::act(&watch, Action::Live(live::Action::Flip), window, cx)
    });
    assert_eq!(player_at(&mut page, 0).as_deref(), Some("Alice"));

    page.click("watch-stop");
    assert_eq!(page.script.calls::<calls::StopWatching>(), [[json!(1)]]);
    assert_eq!(
        page.read(|page| page.live.game.frame().map(|frame| frame.game_id.clone())),
        None
    );
    assert!(!page.shows("watch-stop"));
    let actions = page.read_with(<WatchPage as PageView>::actions);
    assert!(
        actions
            .iter()
            .all(|action| matches!(action, Action::Channel(..)))
    );
}

#[gpui_kit::test]
fn a_watched_game_keeps_its_players_names_when_analysed_in_german(
    cx: &mut gpui_kit::TestAppContext,
) {
    use kchess_ui::text::{Language, use_language_on_this_thread};
    let mut page = open(cx);
    page.emit(frame(1, "watched1", json!({})));
    use_language_on_this_thread(Some(Language::German));
    page.click("watch-analyse");
    let opened = page.opened_on_board();
    use_language_on_this_thread(None);
    assert!(
        matches!(&opened[..], [Open::Pgn { pgn, .. }] if pgn.contains("[White \"Alice\"]")),
        "{opened:?}"
    );
}

#[gpui_kit::test]
fn a_variant_kchess_does_not_play_is_not_analysed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(
        1,
        "watched1",
        json!({
            "variant": "notAVariant", "moves": null,
            "movesError": { "id": "said-data", "args": { "text": "KChess does not play this variant" } },
        }),
    ));
    assert_eq!(
        page.read(|page| page.live.game.frame().map(|frame| frame.game_id.clone()))
            .as_deref(),
        Some("watched1")
    );
    assert_eq!(page.disabled("watch-analyse"), Some(true));
    assert!(!page.shows("watch-moves-error"), "nothing to try again");
    let actions = page.read_with(<WatchPage as PageView>::actions);
    assert!(!actions.contains(&Action::Live(live::Action::Analyse)));
}

#[gpui_kit::test]
fn moves_that_failed_to_load_are_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(
        1,
        "watched1",
        json!({ "moves": null, "movesError": { "id": "said-data", "args": { "text": "Lichess is not answering." } } }),
    ));
    assert!(page.shows("watch-moves-error"));
    let watches = page.watched().len();
    page.click("watch-moves-retry");
    assert_eq!(page.watched().len(), watches + 1);
    assert_eq!(page.last_watched(), channel_target("best"));
}

#[gpui_kit::test]
fn a_finished_game_says_who_won(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(
        1,
        "watched1",
        json!({ "finished": true, "winner": "black", "status": "mate" }),
    ));
    page.emit(state(1, "ended", None, None));
    let title = page.read(|page| live::result_line(page.live.game.frame().expect("a frame")));
    assert_eq!(title, "Black won · Checkmate");
    assert!(page.shows("watch-title"));
    assert!(!page.shows("watch-retry"));
}

#[gpui_kit::test]
fn a_dropped_feed_offers_try_again_and_a_refused_one_does_not(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(1, "watched1", json!({})));
    page.emit(state(1, "error", Some("The feed stopped."), None));
    assert_eq!(
        page.read(|page| page.live.game.phase()),
        Some(WatchPhase::Error)
    );
    assert!(page.shows("watch-error"));
    assert!(page.shows("watch-retry"));
    let watches = page.watched().len();
    page.click("watch-retry");
    assert_eq!(page.watched().len(), watches + 1);

    page.emit(frame(1, "watched1", json!({})));
    page.emit(state(1, "error", Some("Lichess refused."), Some("refused")));
    assert!(page.shows("watch-error"));
    assert!(!page.shows("watch-retry"), "a retry would be refused again");

    page.emit(state(9, "connected", None, None));
    assert_eq!(
        page.read(|page| page.live.game.phase()),
        Some(WatchPhase::Error)
    );
}

#[gpui_kit::test]
fn a_feed_being_opened_again_is_said_without_an_error_until_it_is_back(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx);
    page.emit(frame(1, "watched1", json!({})));
    page.emit(state(1, "connecting", None, None));
    assert!(!page.shows("watch-reconnecting"), "a short drop");
    page.emit(state(1, "connecting", Some("Reconnecting"), None));
    assert!(page.shows("watch-reconnecting"));
    assert!(!page.shows("watch-error") && !page.shows("watch-retry"));
    let white = page.read(|page| page.live.clock(shakmaty::Color::White));
    assert!(white.is_some_and(|(_, running)| !running));
    page.emit(state(1, "connected", None, None));
    assert!(!page.shows("watch-reconnecting"));

    page.emit(state(1, "connecting", Some("Reconnecting"), None));
    page.emit(state(1, "error", Some("The feed stopped."), None));
    assert!(!page.shows("watch-reconnecting"));
    assert!(page.shows("watch-error") && page.shows("watch-retry"));
}

#[gpui_kit::test]
fn a_watch_that_fails_to_start_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script.fail::<calls::Watch>("Lichess is not answering");
    });
    page.show();
    assert!(page.read(|page| page.target.is_none()));
    assert!(page.read(|page| page.error.is_some()));
    assert!(page.shows("watch-error"));
}

#[gpui_kit::test]
fn tv_out_of_reach_says_so_and_tries_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script
            .fail::<calls::TvChannels>("Lichess is not answering")
            .fail::<calls::Watch>("Lichess is not answering");
    });
    page.show();
    assert!(page.shows("watch-try-again"));
    assert!(!page.shows(("watch-channel", 0usize)));
    page.script
        .answer::<calls::TvChannels>(from(json!([channel("blitz", "Blitz", None)])))
        .answer::<calls::Watch>(1);
    page.click("watch-try-again");
    assert_eq!(page.script.count::<calls::TvChannels>(), 2);
    assert!(page.shows(("watch-channel", 0usize)));
    assert!(page.read(|page| page.error.is_none()));
}

#[gpui_kit::test]
fn channels_that_fail_say_why_in_the_list(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script.fail::<calls::TvChannels>("No channels");
    });
    page.show();
    page.emit(frame(1, "watched1", json!({})));
    assert!(page.shows(("watch-channel", 0usize)));
    assert!(page.read(|page| page.channels_error.is_some()));
    assert!(page.shows_label("Featured"), "Featured is always there");
}

#[gpui_kit::test]
fn an_earlier_channel_list_does_not_replace_a_later_one(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    let list = |name: &str| from(json!([channel("blitz", name, None)]));
    let held = page.script.hold::<calls::TvChannels>();
    page.script.answer::<calls::TvChannels>(list("Early"));
    page.on_page(|page, _, cx| page.load_channels(cx));
    page.script.answer::<calls::TvChannels>(list("Later"));
    page.on_page(|page, _, cx| page.load_channels(cx));
    page.settle();
    assert_eq!(held.held(), 2);
    held.release_one(1);
    page.settle();
    assert!(page.shows_label("Later"));
    held.release();
    page.settle();
    assert!(page.shows_label("Later"));
    assert!(!page.shows_label("Early"));
}

#[gpui_kit::test]
fn a_channels_earlier_games_open_on_the_analysis_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    let past = |id: &str, extra: Value| {
        let mut game = json!({
            "gameId": id, "white": player("Carol"), "black": player("Dan"),
            "fen": "8/8/8/8/8/8/8/8 w - - 0 1", "orientation": "black", "lastMove": "e2e4",
        });
        for (key, value) in extra.as_object().expect("fields") {
            game[key] = value.clone();
        }
        game
    };
    page.emit(frame(
        1,
        "watched1",
        json!({ "previous": [
            past("earlier1", json!({ "winner": "white", "status": "mate" })),
            past("earlier2", json!({ "status": "draw" })),
            past("earlier3", json!({ "status": "started" })),
        ] }),
    ));
    page.click("watch-more-toggle");
    page.reveal(("watch-past-board", 2usize));
    page.click(("watch-past-board", 0usize));
    let opened = page.opened_on_board();
    assert!(
        matches!(&opened[..], [Open::Exported { id, .. }] if id == "earlier1"),
        "{opened:?}"
    );
    drop(opened);
    page.emit(frame(
        1,
        "watched1",
        json!({ "previous": [past("earlier2", json!({}))] }),
    ));
    assert!(page.shows(("watch-past-board", 0usize)));
    assert!(!page.shows(("watch-past-board", 1usize)));
    page.emit(frame(1, "watched1", json!({ "previous": [] })));
    assert!(!page.shows(("watch-past-board", 0usize)));
}

#[gpui_kit::test]
fn the_watched_games_chat_shows_beside_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script.answer::<calls::GameChat>(from(
            json!([{ "user": "fan", "text": "what a move", "room": "spectator" }]),
        ));
    });
    page.show();
    page.emit(frame(1, "watched1", json!({})));
    assert_eq!(
        page.script.calls::<calls::GameChat>(),
        [[json!("watched1")]]
    );
    assert!(page.shows("watch-chat"));
    page.wait(Duration::from_secs(60));
    assert!(page.script.count::<calls::GameChat>() > 1);
}

#[gpui_kit::test]
fn a_crazyhouse_game_is_shown(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(
        1,
        "crazygam",
        json!({ "variant": "crazyhouse", "source": "game", "channel": null }),
    ));
    assert_eq!(
        page.read(|page| page.live.game.frame().map(|frame| frame.game_id.clone()))
            .as_deref(),
        Some("crazygam")
    );
    assert!(page.shows("chess-board"));
    let info =
        page.read(|page| live::info_line(page.live.game.frame().expect("a frame"), &page.channels));
    assert_eq!(info, "3+2 · Rated · Blitz · Crazyhouse");
}

#[gpui_kit::test]
fn leaving_the_page_stops_the_feed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(1, "watched1", json!({})));
    let watch = page.page.clone();
    page.in_window(move |window, cx| <WatchPage as PageView>::hidden(&watch, window, cx));
    assert_eq!(page.script.calls::<calls::StopWatching>(), [[json!(1)]]);
    assert_eq!(
        page.read(|page| page.live.game.frame().map(|frame| frame.game_id.clone())),
        None
    );
    let watches = page.watched().len();
    page.show();
    assert_eq!(page.watched().len(), watches + 1);
}

#[gpui_kit::test]
fn a_reconnection_watches_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(1, "watched1", json!({})));
    let watches = page.watched().len();
    page.reconnect();
    assert_eq!(page.watched().len(), watches + 1);
    assert_eq!(page.last_watched(), channel_target("best"));
}

#[gpui_kit::test]
fn your_own_game_pauses_watching(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |_| {});
    page.own_game(true);
    page.show();
    assert!(page.watched().is_empty());
    assert!(page.shows_label("You are in a game"));
    assert!(
        page.read_with(|page, cx| page.other_channels(cx))
            .is_empty()
    );
    page.click(("watch-channel", 1usize));
    assert!(
        page.watched().is_empty(),
        "a disabled channel watches nothing"
    );
    page.own_game(false);
    assert!(!page.shows_label("You are in a game"));
    let channels = page.read_with(|page, cx| page.other_channels(cx));
    assert!(channels.iter().any(|(key, _)| key == "blitz"));
}

#[gpui_kit::test]
fn quick_pick_watches_another_channel(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    let actions = page.read_with(<WatchPage as PageView>::actions);
    let atomic = actions
        .iter()
        .find(|action| matches!(action, Action::Channel(key, _) if key == "atomic"))
        .cloned()
        .expect("Atomic offered");
    assert_eq!(atomic.info().label.as_ref(), "Watch Atomic");
    page.tab(Tab::Friends);
    let watch = page.page.clone();
    page.in_window(move |window, cx| <WatchPage as PageView>::act(&watch, atomic, window, cx));
    assert_eq!(page.read(|page| page.tab), Tab::Tv);
    assert_eq!(page.last_watched(), channel_target("atomic"));

    let offered = page.read_with(|page, cx| page.other_channels(cx));
    assert!(!offered.iter().any(|(key, _)| key == "atomic"));
}

#[gpui_kit::test]
fn a_kept_channel_that_is_gone_opens_the_best(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.on_page(|page, _, cx| {
        crate::prefs::set(cx, crate::ViewPreference::WatchChannel(Some("gone".into())));
        page.channels = vec![TvChannel {
            key: "blitz".into(),
            label: kchess_contracts::said::Said::data("Blitz"),
            game_id: None,
            player: None,
        }];
        cx.notify();
    });
    page.tab(Tab::Friends);
    page.tab(Tab::Tv);
    assert_eq!(page.last_watched(), channel_target("best"));
}

#[gpui_kit::test]
fn a_game_or_a_player_is_watched_by_link(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script.on::<calls::CurrentGame>(|call| {
            Ok(from(json!({
                "gameId": format!("{}game", call.username.as_str()),
                "ongoing": call.username.as_str() != "idle",
            })))
        });
    });
    page.show();
    page.on_page(|page, window, cx| {
        page.follow(
            kchess_ui_nav::link::Link::WatchGame("watched9".into()),
            window,
            cx,
        )
    });
    assert_eq!(page.read(|page| page.tab), Tab::Friends);
    assert_eq!(page.last_watched(), game_target("watched9"));
    assert_eq!(
        page.read(|page| match &page.target {
            Some(crate::Target::Game(id)) => Some(id.clone()),
            _ => None,
        })
        .as_deref(),
        Some("watched9")
    );

    page.on_page(|page, window, cx| {
        page.follow(
            kchess_ui_nav::link::Link::WatchPlayer("busy".into()),
            window,
            cx,
        )
    });
    assert_eq!(page.last_watched(), game_target("busygame"));

    page.on_page(|page, window, cx| {
        page.follow(
            kchess_ui_nav::link::Link::WatchPlayer("idle".into()),
            window,
            cx,
        )
    });
    assert_eq!(page.last_watched(), game_target("busygame"));
    assert_eq!(
        page.read(|page| page.error.as_ref().map(kchess_ui::text::said))
            .as_deref(),
        Some("idle is not playing now.")
    );

    page.script
        .fail::<calls::CurrentGame>("Lichess is not answering");
    page.on_page(|page, window, cx| {
        page.follow(
            kchess_ui_nav::link::Link::WatchPlayer("anyone".into()),
            window,
            cx,
        )
    });
    assert!(page.shows("watch-error"));
}

#[gpui_kit::test]
fn tv_left_unanswered_loads_once_lichess_answers_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script.fail_as::<calls::TvChannels>(ErrorKind::Offline);
    });
    page.show();
    page.emit(state(
        1,
        "error",
        Some("Lichess is not answering"),
        Some("offline"),
    ));
    assert!(page.shows("watch-try-again"));
    let watched = page.script.count::<calls::Watch>();
    page.when_lichess_answers_again(|script| {
        script
            .answer::<calls::TvChannels>(from(json!([channel("blitz", "Blitz", None)])))
            .answer::<calls::Watch>(2);
    });
    assert!(!page.shows("watch-try-again"));
    assert!(page.shows(("watch-channel", 0usize)));
    assert_eq!(page.script.count::<calls::TvChannels>(), 2);
    assert_eq!(page.script.count::<calls::Watch>(), watched + 1);
}

#[gpui_kit::test]
fn a_shown_tv_game_whose_feed_dropped_is_left_as_it_is(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.emit(frame(1, "watched1", json!({})));
    page.emit(state(
        1,
        "error",
        Some("Lichess is not answering"),
        Some("offline"),
    ));
    assert!(page.shows("watch-retry"));
    assert!(!page.waits_for_lichess());
}
