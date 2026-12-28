use crate::Action;
use crate::live;
use gpui_kit::ElementId;
use kchess_contracts::types::AnalysisRequest;
use kchess_contracts::types::{BroadcastGame, BroadcastPage, GameResult, Reply, WatchPlayer};
use kchess_ui_nav::page::PageView;
use std::time::Duration;

use super::*;
use crate::Tab;

const FEED_SESSION: u64 = 20;
pub(super) const TOUR: &str = "tour0001";

fn summary(id: &str, name: &str, section: &str, ongoing: bool) -> Value {
    json!({
        "tourId": id, "tourName": name, "section": section, "ongoing": ongoing,
        "roundId": "round002", "roundName": "Round 2", "players": "Carlsen, Caruana",
        "startsAt": 1_900_000_000_000_i64,
    })
}

fn listing() -> Value {
    json!([
        summary(TOUR, "Live Open", "active", true),
        summary("tour0002", "Coming Cup", "upcoming", false),
        summary("tour0003", "Old Masters", "past", false),
    ])
}

fn tour(id: &str, team_table: bool) -> Value {
    json!({
        "id": id, "name": "Live Open",
        "rounds": [
            { "id": "round001", "name": "Round 1", "ongoing": false, "finished": true },
            { "id": "round002", "name": "Round 2", "ongoing": true, "finished": false },
            { "id": "round003", "name": "Round 3", "ongoing": false, "finished": false },
        ],
        "defaultRoundId": "round002", "teamTable": team_table,
    })
}

pub(super) fn board(
    id: &str,
    white: &str,
    black: &str,
    moves: &[&str],
    ongoing: bool,
) -> BroadcastGame {
    let setup = kchess_domain::variant::Setup::standard_at(kchess_domain::rules::INITIAL_FEN);
    let moves: Vec<String> = moves.iter().map(|uci| uci.to_string()).collect();
    let fen = crate::game::view::position_at(&setup, &moves, moves.len())
        .as_ref()
        .map(kchess_domain::rules::make_fen)
        .expect("a position");
    let player = |name: &str| WatchPlayer {
        name: name.into(),
        title: Some("GM".into()),
        rating: Some(2750.),
    };
    BroadcastGame {
        id: id.into(),
        name: format!("{white} - {black}"),
        white: player(white),
        black: player(black),
        result: if ongoing {
            GameResult::Unknown
        } else {
            GameResult::WhiteWins
        },
        start_fen: kchess_domain::rules::INITIAL_FEN.into(),
        last_move: moves.last().cloned(),
        moves,
        fen,
        white_clock: Some(3600.),
        black_clock: Some(3500.),
        ongoing,
        pgn: format!("[White \"{white}\"]\n[Black \"{black}\"]\n\n1. e4 e5 *"),
    }
}

pub(super) fn boards() -> Vec<BroadcastGame> {
    vec![
        board("game0001", "Carlsen", "Caruana", &["e2e4", "e7e5"], true),
        board("game0002", "Ding", "Nepo", &["d2d4", "d7d5", "c2c4"], false),
    ]
}

pub(super) fn round_update(
    session: u64,
    round: &str,
    games: Vec<BroadcastGame>,
    ended: Option<&str>,
) -> CoreEvent {
    CoreEvent::WatchBroadcast(kchess_contracts::types::BroadcastUpdate {
        session,
        round_id: round.into(),
        games,
        ended: ended.map(|_| true),
        error: ended
            .filter(|error| !error.is_empty())
            .map(kchess_contracts::said::Said::data),
        reconnecting: None,
    })
}

pub(super) fn broadcasts_with(
    cx: &mut gpui_kit::TestAppContext,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Watch {
    let mut page = open_with(cx, &[], |scripted| {
        scripted
            .answer::<calls::Broadcasts>(from(listing()))
            .on::<calls::BroadcastTour>(|call| Ok(from(tour(call.id.as_str(), false))))
            .answer::<calls::WatchBroadcast>(FEED_SESSION)
            .answer::<calls::WatchBroadcastTour>(FEED_SESSION)
            .answer::<calls::StartAnalysis>(1);
        script(scripted);
    });
    page.show();
    page.tab(Tab::Broadcasts);
    page
}

pub(super) fn open_tour(page: &mut Watch) {
    page.click(("broadcast-card", 1usize));
    page.emit(round_update(FEED_SESSION, "round002", boards(), None));
}

#[gpui_kit::test]
fn an_organiser_makes_and_runs_a_broadcast(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script
            .on::<calls::CreateBroadcast>(|call| {
                let mut made = tour(TOUR, false);
                made["name"] = json!(call.form.name);
                Ok(Reply::Done(from(made)))
            })
            .answer::<calls::ResetBroadcastRound>(Reply::Done(true));
    });
    page.in_window(|_, cx| accounts(cx, &[], Some("me")));
    page.click("broadcast-new");
    assert!(page.in_window(|window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.has_active_dialog(cx)
    }));
    page.click_label("Name");
    page.type_text("My Open");
    page.click("broadcast-event-save");
    let made = page.script.calls::<calls::CreateBroadcast>();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0][0], json!("me"));
    assert_eq!(made[0][1]["name"], json!("My Open"));
    assert_eq!(made[0][1]["showScores"], json!(true));
    assert_eq!(made[0][1]["showRatingDiffs"], json!(true));
    assert!(page.read(|page| page.broadcasts.tour.is_some()));
    assert!(page.read_with(|page, cx| page.organises_broadcast(cx)));

    page.click("broadcast-menu");
    for item in [
        "Download round",
        "Download event",
        "Edit event",
        "Add round",
        "Edit round",
        "Send games",
    ] {
        assert!(page.shows_label(item), "{item} offered");
    }
    page.click_label("Reset round");
    page.click_label("Reset");
    assert_eq!(
        page.script.calls::<calls::ResetBroadcastRound>(),
        [[json!("me"), json!("round002")]]
    );
}

fn organising(
    cx: &mut gpui_kit::TestAppContext,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Watch {
    let mut page = broadcasts_with(cx, |scripted| {
        scripted.answer::<calls::UserBroadcasts>(BroadcastPage {
            items: from(json!([summary(TOUR, "Live Open", "active", true)])),
            page: 1,
            pages: 1,
        });
        script(scripted);
    });
    page.in_window(|_, cx| accounts(cx, &[], Some("me")));
    open_tour(&mut page);
    assert!(page.read_with(|page, cx| page.organises_broadcast(cx)));
    page
}

fn dialog_open(page: &mut Watch) -> bool {
    page.in_window(|window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.has_active_dialog(cx)
    })
}

#[gpui_kit::test]
fn an_organiser_edits_the_event(cx: &mut gpui_kit::TestAppContext) {
    let mut page = organising(cx, |script| {
        script.answer::<calls::UpdateBroadcast>(Reply::NeedsReconnect);
    });
    page.click("broadcast-menu");
    page.click_label("Edit event");
    assert!(dialog_open(&mut page));
    assert_eq!(
        page.disabled("broadcast-event-save"),
        Some(true),
        "an edit asks again who can see it"
    );
    page.click_label("Who can see it");
    for _ in 0..3 {
        page.press("down");
    }
    page.press("enter");
    assert_eq!(
        page.disabled("broadcast-event-save"),
        Some(true),
        "Lichess does not tell whether the event shows scores"
    );
    for (setting, downs) in [("Show scores", 2), ("Show rating changes", 1)] {
        page.click_label(setting);
        for _ in 0..downs {
            page.press("down");
        }
        page.press("enter");
    }
    page.click_label("Location");
    page.type_text("Wijk aan Zee");
    page.click("broadcast-event-save");
    let sent = page.script.calls::<calls::UpdateBroadcast>();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][1], json!(TOUR));
    assert_eq!(sent[0][2]["info"]["location"], json!("Wijk aan Zee"));
    assert_eq!(sent[0][2]["visibility"], json!("private"));
    assert_eq!(sent[0][2]["showScores"], json!(false));
    assert_eq!(sent[0][2]["showRatingDiffs"], json!(true));
    assert!(page.shows("broadcast-event-reconnect"));
    page.click("broadcast-event-cancel");
    assert!(!dialog_open(&mut page));
}

#[gpui_kit::test]
fn a_cover_is_asked_of_the_core_once_and_shown(cx: &mut gpui_kit::TestAppContext) {
    let cover = "https://image.lichess.org/display?path=cover.png";
    let refused = "https://image.lichess.org/display?path=gone.png";
    let mut covered = summary(TOUR, "Live Open", "active", true);
    covered["image"] = json!(cover);
    let mut missing = summary("tour0002", "Coming Cup", "upcoming", false);
    missing["image"] = json!(refused);
    let mut page = open_with(cx, &[], |scripted| {
        scripted
            .answer::<calls::Broadcasts>(from(json!([covered, missing])))
            .on::<calls::LichessPicture>(move |call| {
                if call.url.as_str() == cover {
                    Ok(from(json!({ "format": "png", "base64": "iVBORw0KGgo=" })))
                } else {
                    Err(kchess_contracts::error::CoreError::new(
                        kchess_contracts::said::LICHESS_DID_NOT_SEND_THIS_PICTURE,
                    ))
                }
            });
    });
    page.show();
    page.tab(Tab::Broadcasts);
    page.tab(Tab::Tv);
    page.tab(Tab::Broadcasts);
    assert_eq!(page.covers_shown(), 1);
    assert_eq!(
        page.script.calls::<calls::LichessPicture>(),
        [[json!(cover)], [json!(refused)]]
    );
}

const COVERS: usize = 40;

fn covered_broadcasts(cx: &mut gpui_kit::TestAppContext) -> Watch {
    let covered: Vec<Value> = (0..COVERS)
        .map(|index| {
            let mut item = summary(&format!("tour{index:04}"), "Open", "active", true);
            item["image"] = json!(format!(
                "https://image.lichess.org/display?path={index}.png"
            ));
            item
        })
        .collect();
    let mut page = open_with(cx, &[], |scripted| {
        scripted
            .answer::<calls::Broadcasts>(from(json!(covered)))
            .on::<calls::BroadcastTour>(|call| Ok(from(tour(call.id.as_str(), false))))
            .answer::<calls::WatchBroadcast>(FEED_SESSION)
            .answer::<calls::LichessPicture>(from(
                json!({ "format": "png", "base64": "iVBORw0KGgo=" }),
            ));
    });
    page.show();
    page
}

#[gpui_kit::test]
fn covers_wait_for_the_broadcasts_tab(cx: &mut gpui_kit::TestAppContext) {
    let mut page = covered_broadcasts(cx);
    assert_eq!(page.read(|page| page.tab), Tab::Tv);
    assert_eq!(page.script.count::<calls::Broadcasts>(), 1);
    assert_eq!(page.script.count::<calls::LichessPicture>(), 0);

    page.own_game(true);
    page.tab(Tab::Broadcasts);
    assert_eq!(page.script.count::<calls::LichessPicture>(), COVERS);
    assert_eq!(page.covers_shown(), COVERS);
    assert_eq!(page.script.count::<calls::Broadcasts>(), 1);
}

#[gpui_kit::test]
fn the_directory_behind_a_linked_broadcast_has_its_covers(cx: &mut gpui_kit::TestAppContext) {
    let mut page = covered_broadcasts(cx);
    page.on_page(|page, window, cx| {
        page.open_broadcast(crate::game::BroadcastLink::Tour(TOUR.into()), window, cx)
    });
    assert!(page.read(|page| page.broadcasts.tour.is_some()));
    page.step_back();
    assert!(page.shows(("broadcast-card", 1usize)));
    assert_eq!(page.covers_shown(), COVERS);
}

#[gpui_kit::test]
fn leaving_a_broadcast_discards_late_presence_analysis_and_round_updates(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = broadcasts_with(cx, |script| {
        script.answer::<calls::Presence>(from(json!({
            "users": {"alice": {"online":true, "playing":true}}, "latencyMs": 24
        })));
    });
    open_tour(&mut page);
    page.settle();
    let searches = page.script.calls::<calls::StartAnalysis>();
    let request = &searches.last().expect("a board preview search")[0];
    let game = &boards()[0];
    let late = CoreEvent::Analysis(from(json!({
        "id": 1, "fen": request["fen"], "clientId": request["clientId"],
        "context": crate::game::tree::analysis_context(&game.start_fen, &game.moves),
        "depth": 20, "lines": [], "done": true, "engine": "Stockfish"
    })));
    page.in_window(|_, cx| accounts(cx, &["alice"], None));
    let held = page.script.hold::<calls::Presence>();
    page.on_page(|page, _, cx| page.refresh_presence(cx));
    page.settle();
    assert_eq!(held.waiting(), 1);
    page.on_page(|page, _, cx| page.hidden(cx));
    page.settle();
    let notices = |page: &mut Watch| {
        page.in_window(|window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.notifications(cx).len()
        })
    };
    let before_notices = notices(&mut page);
    let before = page.read(|page| page.broadcasts.games.len());
    assert_eq!(before, 2);
    assert!(page.read(|page| page.presence.is_empty()));
    held.release();
    page.emit(late);
    page.emit(round_update(
        FEED_SESSION,
        "round002",
        Vec::new(),
        Some("old feed"),
    ));
    page.settle();
    page.read(|page| {
        assert!(page.presence.is_empty());
        assert!(page.broadcasts.engine.engine.update.is_none());
        assert_eq!(page.broadcasts.games.len(), before);
        assert!(page.error.is_none());
    });
    assert_eq!(notices(&mut page), before_notices);
    assert_eq!(page.script.count::<calls::StartAnalysis>(), searches.len());
}

pub(super) const ROUND: u64 = 20;

fn broadcasts(cx: &mut gpui_kit::TestAppContext) -> Watch {
    broadcasts_with(cx, |_| {})
}

fn rounds_followed(page: &Watch) -> Vec<Value> {
    page.script
        .calls::<calls::WatchBroadcast>()
        .into_iter()
        .map(|args| args[0].clone())
        .collect()
}

fn alerts_set(page: &Watch) -> Vec<(Value, Value, Value)> {
    page.script
        .calls::<calls::SetBroadcastAlert>()
        .into_iter()
        .map(|args| {
            let arg = |index: usize| args.get(index).cloned().unwrap_or(Value::Null);
            (arg(0), arg(1), arg(2))
        })
        .collect()
}

fn last_analysis(page: &Watch) -> AnalysisRequest {
    let asked = page.script.calls::<calls::StartAnalysis>();
    from(asked.last().expect("an analysis asked for")[0].clone())
}

fn analysis(request: &AnalysisRequest, depth: f64, pv: &[&str], error: Option<&str>) -> CoreEvent {
    let root = request.root_fen.as_deref().unwrap_or(&request.fen);
    let context =
        crate::game::tree::analysis_context(root, request.moves.as_deref().unwrap_or_default());
    let mut update = json!({
        "id": 1, "fen": request.fen, "depth": depth, "done": false, "context": context,
        "clientId": request.client_id, "engine": "Stockfish",
        "lines": [{ "rank": 1, "depth": depth, "cp": 35, "pv": pv }],
    });
    if let Some(error) = error {
        update["error"] = json!({ "id": "said-data", "args": { "text": error } });
    }
    CoreEvent::Analysis(from(update))
}

#[gpui_kit::test]
fn a_broadcast_opens_at_its_live_round(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    for label in ["Live Open", "Coming Cup", "Old Masters"] {
        assert!(page.shows_label(label), "{label} shown");
    }
    assert!(
        page.shows(("broadcast-card", 2usize)),
        "what is coming as a card"
    );
    assert!(
        page.shows(("broadcast-row", 3usize)),
        "finished ones as rows"
    );

    page.click(("broadcast-card", 1usize));
    assert_eq!(page.script.calls::<calls::BroadcastTour>(), [[json!(TOUR)]]);
    assert_eq!(rounds_followed(&page), [json!("round002")]);
    assert_eq!(page.read(|page| page.broadcast_round()), "round002");
    assert!(page.read_with(|page, cx| kchess_ui_nav::page::PageView::can_step(page, -1, cx)));
    assert!(
        !page.shows(("broadcast-card", 1usize)),
        "the directory left"
    );

    page.emit(round_update(ROUND, "round002", boards(), None));
    assert!(page.shows(("broadcast-cell", 1usize)));
    assert_eq!(
        page.label(("broadcast-cell", 0usize)).as_deref(),
        Some("GM Carlsen (2750) – GM Caruana (2750)")
    );
    assert!(
        page.read(|page| page.broadcasts.ticking()),
        "the live board's clock runs"
    );

    page.emit(round_update(
        ROUND + 1,
        "round009",
        vec![board("other001", "A", "B", &[], true)],
        None,
    ));
    assert_eq!(page.read(|page| page.broadcasts.games.len()), 2);

    page.emit(round_update(ROUND, "round002", boards(), None));
    assert_eq!(page.read(|page| page.broadcasts.games.len()), 2);

    page.step_back();
    assert!(
        page.shows(("broadcast-card", 1usize)),
        "the directory again"
    );
    assert!(!page.read(|page| page.broadcasts.ticking()));
    assert!(page.script.count::<calls::StopWatching>() >= 1);
}

fn rounds_stopped(page: &Watch) -> Vec<Value> {
    page.script
        .calls::<calls::StopWatching>()
        .into_iter()
        .map(|args| args[0].clone())
        .filter(|session| session.as_u64() >= Some(FEED_SESSION))
        .collect()
}

fn listing_live_at(round: &'static str) -> impl Fn(&kchess_ui_app::scripted::Script) {
    move |script| {
        let mut live = summary(TOUR, "Live Open", "active", true);
        live["roundId"] = json!(round);
        script.answer::<calls::Broadcasts>(from(json!([live])));
    }
}

#[gpui_kit::test]
fn a_live_cards_round_is_followed_before_its_tournament_answers(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    let tournament = page.script.hold::<calls::BroadcastTour>();
    page.click(("broadcast-card", 1usize));
    assert_eq!(tournament.waiting(), 1);
    assert_eq!(rounds_followed(&page), [json!("round002")]);
    page.emit(round_update(FEED_SESSION, "round002", boards(), None));
    assert!(page.shows(("broadcast-card", 1usize)));
    let searches = page.script.count::<calls::StartAnalysis>();

    tournament.release();
    page.settle();
    assert_eq!(rounds_followed(&page).len(), 1, "the same stream goes on");
    assert!(rounds_stopped(&page).is_empty());
    assert!(page.shows(("broadcast-cell", 1usize)));
    let chosen = page.read_with(|page, cx| {
        let select = page.broadcasts.round_select.read(cx);
        select.selected_value().cloned()
    });
    assert_eq!(chosen.as_deref(), Some("round002"));
    assert!(
        page.script.count::<calls::StartAnalysis>() > searches,
        "the grid's boards are estimated"
    );
}

#[gpui_kit::test]
fn a_live_card_listed_at_another_round_moves_to_the_tournaments(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, listing_live_at("round001"));
    let tournament = page.script.hold::<calls::BroadcastTour>();
    page.click(("broadcast-card", 1usize));
    page.emit(round_update(FEED_SESSION, "round001", boards(), None));
    tournament.release();
    page.settle();
    assert_eq!(
        rounds_followed(&page),
        [json!("round001"), json!("round002")]
    );
    assert_eq!(page.read(|page| page.broadcast_round()), "round002");
    assert!(page.read(|page| page.broadcasts.games.is_empty()));
}

#[gpui_kit::test]
fn a_tournament_that_fails_stops_the_round_followed_beside_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.fail::<calls::BroadcastTour>("Lichess is not answering");
    });
    let tournament = page.script.hold::<calls::BroadcastTour>();
    page.click(("broadcast-card", 1usize));
    assert_eq!(rounds_followed(&page).len(), 1);
    tournament.release();
    page.settle();
    assert_eq!(rounds_stopped(&page), [json!(FEED_SESSION)]);
    assert!(page.shows("watch-error"));
    assert!(page.shows(("broadcast-card", 1usize)));
}

#[gpui_kit::test]
fn a_round_that_fails_beside_its_tournament_is_asked_for_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    let tournament = page.script.hold::<calls::BroadcastTour>();
    page.click(("broadcast-card", 1usize));
    page.emit(round_update(
        FEED_SESSION,
        "round002",
        Vec::new(),
        Some("The round's feed stopped"),
    ));
    assert!(!page.shows("watch-error"), "nothing said of a round unseen");
    tournament.release();
    page.settle();
    assert_eq!(rounds_followed(&page).len(), 2);
    assert!(!page.shows("watch-error"));

    page.step_back();
    page.script.fail::<calls::WatchBroadcast>("No stream");
    let tournament = page.script.hold::<calls::BroadcastTour>();
    page.click(("broadcast-card", 1usize));
    assert_eq!(rounds_followed(&page).len(), 3);
    assert!(!page.shows("watch-error"));
    tournament.release();
    page.settle();
    assert_eq!(rounds_followed(&page).len(), 4);
    assert!(page.shows("watch-error"), "the open round says why");
}

#[gpui_kit::test]
fn a_round_being_opened_again_keeps_its_games_and_says_so_until_it_is_back(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = broadcasts(cx);
    page.click(("broadcast-card", 1usize));
    page.emit(round_update(FEED_SESSION, "round002", boards(), None));
    let mut away = round_update(FEED_SESSION, "round002", Vec::new(), None);
    if let CoreEvent::WatchBroadcast(update) = &mut away {
        update.reconnecting = Some(kchess_contracts::said::Said::data("Reconnecting"));
    }
    page.emit(away);
    assert!(page.shows("watch-reconnecting"));
    assert!(!page.shows("watch-error"));
    assert_eq!(page.read(|page| page.broadcasts.games.len()), 2);
    page.emit(round_update(FEED_SESSION, "round002", Vec::new(), None));
    assert!(!page.shows("watch-reconnecting"));
}

#[gpui_kit::test]
fn a_second_card_clicked_quickly_leaves_nothing_of_the_first(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        let mut second = summary("tour0002", "Second Open", "active", true);
        second["roundId"] = json!("round003");
        script
            .answer::<calls::Broadcasts>(from(json!([
                summary(TOUR, "Live Open", "active", true),
                second,
                summary("tour0004", "Coming Cup", "upcoming", false),
            ])))
            .on::<calls::BroadcastTour>(|call| {
                let mut opened = tour(call.id.as_str(), false);
                if call.id.as_str() != TOUR {
                    opened["defaultRoundId"] = json!("round003");
                }
                Ok(from(opened))
            })
            .on::<calls::WatchBroadcast>(|call| {
                Ok(if call.round_id.as_str() == "round002" {
                    FEED_SESSION
                } else {
                    FEED_SESSION + 1
                })
            });
    });
    let tournament = page.script.hold::<calls::BroadcastTour>();
    page.click(("broadcast-card", 1usize));
    page.click(("broadcast-card", 2usize));
    assert_eq!(rounds_stopped(&page), [json!(FEED_SESSION)]);
    page.emit(round_update(FEED_SESSION, "round002", boards(), None));
    tournament.release();
    page.settle();
    assert_eq!(
        rounds_followed(&page),
        [json!("round002"), json!("round003")]
    );
    let opened = page.read(|page| page.broadcasts.tour.as_ref().map(|tour| tour.id.clone()));
    assert_eq!(opened.as_deref(), Some("tour0002"));
    assert!(page.read(|page| page.broadcasts.games.is_empty()));

    page.step_back();
    let stopped = rounds_stopped(&page).len();
    let starting = page.script.hold::<calls::WatchBroadcast>();
    let tournament = page.script.hold::<calls::BroadcastTour>();
    page.click(("broadcast-card", 1usize));
    page.click(("broadcast-card", 3usize));
    starting.release();
    page.settle();
    assert_eq!(
        rounds_stopped(&page)[stopped..],
        [json!(FEED_SESSION)],
        "a round still starting is stopped once it answers"
    );
    tournament.release();
    page.settle();
    assert_eq!(rounds_followed(&page).last(), Some(&json!("round003")));
}

#[gpui_kit::test]
fn a_card_that_is_not_live_waits_for_its_tournament(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    for id in [
        gpui_kit::ElementId::from(("broadcast-card", 2usize)),
        ("broadcast-row", 3usize).into(),
    ] {
        let before = rounds_followed(&page).len();
        let tournament = page.script.hold::<calls::BroadcastTour>();
        page.click(id);
        assert_eq!(tournament.waiting(), 1);
        assert_eq!(rounds_followed(&page).len(), before);
        tournament.release();
        page.settle();
        assert_eq!(rounds_followed(&page).len(), before + 1);
        page.step_back();
    }
}

#[gpui_kit::test]
fn a_board_is_followed_move_by_move(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    page.click(("broadcast-cell", 1usize));
    assert_eq!(
        page.read(|page| page.broadcasts.selected.clone()),
        "game0002"
    );
    assert!(page.shows("broadcast-moves"));
    assert_eq!(page.read(|page| page.broadcasts.steps()), Some((3, 3)));
    let actions = page.read_with(<WatchPage as PageView>::actions);
    assert!(actions.contains(&Action::Live(live::Action::AllBoards)));

    page.on_page(|page, window, cx| crate::game::surface::Steps::step_to(page, 1, window, cx));
    assert_eq!(page.read(|page| page.broadcasts.steps()), Some((1, 3)));
    page.on_page(|page, window, cx| crate::game::surface::Steps::step_to(page, 3, window, cx));
    assert_eq!(page.read(|page| page.broadcasts.steps()), Some((3, 3)));

    let before = page.read(|page| page.broadcasts.orientation);
    let watch = page.page.clone();
    page.in_window(move |window, cx| {
        <WatchPage as PageView>::act(&watch, Action::Live(live::Action::Flip), window, cx)
    });
    assert_ne!(page.read(|page| page.broadcasts.orientation), before);

    page.click("broadcast-analyse");
    let opened = page.opened_on_board();
    assert!(
        matches!(&opened[..], [Open::Pgn { opening, .. }] if opening.ply == 3),
        "{opened:?}"
    );
    drop(opened);

    page.click("broadcast-all");
    assert!(page.shows(("broadcast-cell", 0usize)));
    page.click(("broadcast-cell", 0usize));
    page.press("escape");
    assert_eq!(page.read(|page| page.broadcasts.selected.clone()), "");
    assert!(page.shows(("broadcast-cell", 0usize)));
    page.press("escape");
    assert!(page.read(|page| page.broadcasts.tour.is_none()));
    assert!(page.shows(("broadcast-card", 1usize)));
}

#[gpui_kit::test]
fn swipes_step_out_of_a_board_and_back(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    assert!(!page.read(|page| page.can_step(-1)));
    open_tour(&mut page);
    page.click(("broadcast-cell", 0usize));
    let (back, forward) = (-1, 1);
    assert!(page.read(|page| page.can_step(back)));
    assert!(!page.read(|page| page.can_step(forward)));
    page.on_page(|page, window, cx| page.step(back, window, cx));
    assert_eq!(page.read(|page| page.broadcasts.selected.clone()), "");
    assert!(page.read(|page| page.can_step(forward)));
    page.on_page(|page, window, cx| page.step(forward, window, cx));
    assert_eq!(
        page.read(|page| page.broadcasts.selected.clone()),
        "game0001"
    );

    page.on_page(|page, window, cx| {
        page.step(back, window, cx);
        page.step(back, window, cx);
    });
    assert!(page.read(|page| page.broadcasts.tour.is_none()));
    assert!(page.read(|page| page.can_step(forward)));
    page.on_page(|page, window, cx| page.step(forward, window, cx));
    assert_eq!(page.script.count::<calls::BroadcastTour>(), 2);
    assert!(page.read(|page| page.broadcasts.tour.is_some()));
}

#[gpui_kit::test]
fn another_round_is_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    choose_round(&mut page, "up", 1);
    assert_eq!(rounds_followed(&page).last(), Some(&json!("round001")));
    choose_round(&mut page, "up", 1);
    let whole = page.script.calls::<calls::WatchBroadcastTour>();
    assert_eq!(whole.len(), 1);
    assert_eq!(whole[0][0], json!(TOUR));
    assert_eq!(page.read(|page| page.broadcast_round()), "all-live-rounds");
}

fn choose_round(page: &mut Watch, key: &str, times: usize) {
    page.click_label("Round");
    for _ in 0..times {
        page.press(key);
    }
    page.press("enter");
}

#[gpui_kit::test]
fn a_rounds_feed_keeps_early_boards_and_says_when_it_ends(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    let held = page.script.hold::<calls::WatchBroadcast>();
    page.click(("broadcast-card", 1usize));
    page.emit(round_update(ROUND, "round002", boards(), None));
    assert!(!page.shows(("broadcast-cell", 0usize)));
    drop(held);
    page.settle();
    assert!(page.shows(("broadcast-cell", 1usize)));

    page.emit(round_update(
        ROUND,
        "round002",
        Vec::new(),
        Some("The round's feed stopped"),
    ));
    assert!(!page.read(|page| page.broadcasts.ticking()));
    assert_eq!(
        page.read(|page| page.error.as_ref().map(kchess_ui::text::said))
            .as_deref(),
        Some("The round's feed stopped")
    );

    choose_round(&mut page, "down", 1);
    assert_eq!(rounds_followed(&page).last(), Some(&json!("round003")));
    page.emit(round_update(ROUND, "round003", Vec::new(), Some("")));
    assert!(!page.shows(("broadcast-cell", 0usize)));
}

#[gpui_kit::test]
fn a_tournament_that_fails_to_open_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.fail::<calls::BroadcastTour>("Lichess is not answering");
    });
    page.click(("broadcast-card", 1usize));
    assert!(page.read(|page| page.broadcasts.tour.is_none()));
    assert!(page.shows("watch-error"));
}

#[gpui_kit::test]
fn a_broadcast_link_opens_its_round_and_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script
            .on::<calls::BroadcastRound>(|call| {
                Ok(from(json!({ "tourId": TOUR, "roundId": call.id.as_str() })))
            })
            .on::<calls::BroadcastTour>(|call| Ok(from(tour(call.id.as_str(), false))))
            .answer::<calls::WatchBroadcast>(ROUND);
    });
    page.show();
    page.on_page(|page, window, cx| {
        page.open_broadcast(
            crate::game::BroadcastLink::Round {
                round: "round001".into(),
                game: "game0002".into(),
            },
            window,
            cx,
        )
    });
    assert_eq!(page.read(|page| page.tab), Tab::Broadcasts);
    assert_eq!(rounds_followed(&page), [json!("round001")]);
    page.emit(round_update(ROUND, "round001", boards(), None));
    assert_eq!(
        page.read(|page| page.broadcasts.selected.clone()),
        "game0002"
    );
    assert!(page.shows("broadcast-moves"));

    page.on_page(|page, window, cx| {
        page.open_broadcast(crate::game::BroadcastLink::Tour(TOUR.into()), window, cx)
    });
    assert_eq!(rounds_followed(&page).last(), Some(&json!("round002")));

    page.script.fail::<calls::BroadcastRound>("No such round");
    page.on_page(|page, window, cx| {
        page.open_broadcast(
            crate::game::BroadcastLink::Round {
                round: "round404".into(),
                game: String::new(),
            },
            window,
            cx,
        )
    });
    assert!(page.read(|page| page.error.is_some()));
}

#[gpui_kit::test]
fn a_broadcast_link_stops_the_followed_players_games(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &["dave"], |script| {
        script
            .fail::<calls::Presence>("not asked about")
            .answer::<calls::WatchPlayersGames>(7)
            .on::<calls::BroadcastTour>(|call| Ok(from(tour(call.id.as_str(), false))))
            .answer::<calls::WatchBroadcast>(ROUND);
    });
    page.show();
    page.tab(Tab::Friends);
    let stopped = page.script.count::<calls::StopGames>();
    page.on_page(|page, window, cx| {
        page.open_broadcast(crate::game::BroadcastLink::Tour(TOUR.into()), window, cx)
    });
    assert_eq!(page.script.count::<calls::StopGames>(), stopped + 1);
}

#[gpui_kit::test]
fn the_round_is_followed_again_after_a_reconnection(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    page.reconnect();
    assert_eq!(rounds_followed(&page).len(), 2);
    page.tab(Tab::Tv);
    page.tab(Tab::Broadcasts);
    assert_eq!(rounds_followed(&page).len(), 3);
}

#[gpui_kit::test]
fn broadcasts_are_searched(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script
            .on::<calls::Broadcasts>(|call| {
                Ok(match call.query.map(|query| query.as_str().to_string()) {
                    None => from(listing()),
                    Some(query) if query == "open" => {
                        from(json!([summary("tour0009", "Found Open", "active", true)]))
                    }
                    Some(_) => Vec::new(),
                })
            })
            .on::<calls::UserBroadcasts>(|call| {
                let page = call.page.map_or(1, |page| page.get());
                Ok(BroadcastPage {
                    items: from(json!([summary(
                        "tour0007",
                        &format!("Maker's {page}"),
                        "past",
                        false
                    )])),
                    page: page as u32,
                    pages: 3,
                })
            });
    });
    page.click_label("Search broadcasts");
    let listed = page.script.count::<calls::Broadcasts>();
    page.type_text("open");
    assert_eq!(
        page.script.count::<calls::Broadcasts>(),
        listed,
        "not while typing"
    );
    page.wait(Duration::from_millis(400));
    assert_eq!(
        page.script.calls::<calls::Broadcasts>().last(),
        Some(&vec![json!("open")])
    );
    assert!(page.shows_label("Found Open"));
    assert!(!page.shows_label("Old Masters"), "the directory gives way");

    page.press("secondary-a");
    page.type_text("zzz");
    page.wait(Duration::from_millis(400));
    assert!(!page.shows_label("Found Open"));
    assert!(!page.shows(("broadcast-card", 1usize)), "nothing found");

    page.click_label("Search broadcasts");
    page.press("secondary-a");
    page.type_text("@maker");
    page.wait(Duration::from_millis(400));
    assert!(page.shows_label("Maker's 1"));
    assert!(page.shows("broadcast-creator-pages-page-2"));
    page.click("broadcast-creator-pages-page-2");
    assert!(page.shows_label("Maker's 2"));

    page.click_label("Search broadcasts");
    page.press("secondary-a");
    page.press("backspace");
    page.wait(Duration::from_millis(400));
    assert!(page.shows_label("Old Masters"), "the directory again");
}

#[gpui_kit::test]
fn a_list_that_fails_is_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.fail::<calls::Broadcasts>("Lichess is not answering");
    });
    assert!(page.shows("broadcasts-retry"));
    page.script.answer::<calls::Broadcasts>(from(listing()));
    page.click("broadcasts-retry");
    assert!(!page.shows("broadcasts-retry"));
    assert!(page.shows_label("Live Open"));
}

#[gpui_kit::test]
fn official_lists_lichesss_own(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.answer::<calls::OfficialBroadcasts>(from(json!([summary(
            "tour0005",
            "Official Open",
            "active",
            true
        )])));
    });
    page.click_label("Official");
    assert_eq!(page.script.count::<calls::OfficialBroadcasts>(), 1);
    assert!(page.shows_label("Official Open"));

    page.script
        .fail::<calls::OfficialBroadcasts>("Lichess is not answering");
    page.click_label("Top");
    page.click_label("Official");
    assert!(page.shows("broadcasts-filter-retry"));
}

#[gpui_kit::test]
fn round_alerts_are_set_and_removed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.on::<calls::SetBroadcastAlert>(|call| {
            let alert = json!({
                "tourId": call.tour_id.as_str(), "tourName": "Live Open",
                "roundId": call.round_id.map(|round| round.as_str().to_string()),
            });
            Ok(if call.on {
                vec![from(alert)]
            } else {
                Vec::new()
            })
        });
    });
    page.click(ElementId::NamedInteger("broadcast-bell".into(), 1));
    assert_eq!(alerts_set(&page), [(json!(TOUR), json!(true), Value::Null)]);
    assert!(page.shows(("broadcast-alert", 0usize)));
    assert_eq!(
        page.label(ElementId::NamedInteger("broadcast-bell".into(), 1))
            .as_deref(),
        Some("Stop round alerts")
    );

    page.click(("broadcast-alert", 0usize));
    assert!(page.read(|page| page.broadcasts.tour.is_some()));
    page.step_back();
    page.click(("broadcast-alert-remove", 0usize));
    assert_eq!(
        alerts_set(&page).last(),
        Some(&(json!(TOUR), json!(false), Value::Null))
    );
    assert!(!page.shows(("broadcast-alert", 0usize)));

    open_tour(&mut page);
    page.click("broadcast-alerts");
    page.click_label("Round 3");
    assert_eq!(
        alerts_set(&page).last(),
        Some(&(json!(TOUR), json!(true), json!("round003")))
    );

    let reads = page.script.count::<calls::BroadcastAlerts>();
    page.emit(CoreEvent::BroadcastRoundStarted(from(json!({
        "tourId": TOUR, "tourName": "Live Open", "roundId": "round003", "roundName": "Round 3",
    }))));
    assert_eq!(page.script.count::<calls::BroadcastAlerts>(), reads + 1);
}

#[gpui_kit::test]
fn an_alert_that_fails_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.fail::<calls::SetBroadcastAlert>("The alerts are full");
    });
    page.click(ElementId::NamedInteger("broadcast-bell".into(), 1));
    assert!(page.shows("broadcast-alert-error"));
    assert_eq!(
        page.label(ElementId::NamedInteger("broadcast-bell".into(), 1))
            .as_deref(),
        Some("Alert me when a round starts"),
        "no alert set"
    );
}

#[gpui_kit::test]
fn players_and_standings(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script
            .on::<calls::BroadcastTour>(|call| Ok(from(tour(call.id.as_str(), true))))
            .answer::<calls::BroadcastPlayers>(from(json!([
                { "id": "1503014", "name": "Carlsen", "title": "GM", "rating": 2830,
                  "federation": "NOR", "score": 4.5, "played": 6, "rank": 1 },
                { "id": "Nobody", "name": "Nobody" },
            ])))
            .answer::<calls::BroadcastPlayerGames>(from(json!({
                "player": { "id": "1503014", "name": "Carlsen", "title": "GM", "rating": 2830,
                            "federation": "NOR", "score": 0.5, "played": 1 },
                "games": [
                    { "roundId": "round001", "gameId": "game0002", "color": "black",
                      "opponent": { "id": "x", "name": "Ding", "rating": 2780 },
                      "points": "1/2", "ratingDiff": -2, "ongoing": false },
                    { "roundId": "round002", "gameId": "game0001", "color": "white",
                      "opponent": { "id": "y", "name": "Caruana", "title": "GM" },
                      "ratingDiff": 3, "ongoing": true },
                ],
            })))
            .answer::<calls::BroadcastTeams>(from(json!([
                { "name": "Norway", "matchPoints": 6.0, "gamePoints": 10.5,
                  "averageRating": 2700, "matches": 4 },
            ])));
    });
    open_tour(&mut page);
    page.click_label("Players");
    assert_eq!(
        page.script.calls::<calls::BroadcastPlayers>(),
        [[json!(TOUR)]]
    );
    assert!(page.shows(("broadcast-player", 1usize)));
    page.click(("broadcast-player", 0usize));
    assert_eq!(
        page.label("broadcast-player-summary").as_deref(),
        Some("GM · Carlsen · 2830 · NOR · ½/1")
    );
    assert!(page.shows_label("Round 1: Black against Ding (2780), 1/2"));
    page.click(("broadcast-player-game", 0usize));
    assert_eq!(rounds_followed(&page).last(), Some(&json!("round001")));
    assert_eq!(
        page.read(|page| page.broadcasts.selected.clone()),
        "game0002"
    );

    page.click_label("Standings");
    assert_eq!(
        page.script.calls::<calls::BroadcastTeams>(),
        [[json!(TOUR)]]
    );
    assert!(page.shows("broadcast-teams"));

    page.script
        .fail::<calls::BroadcastPlayers>("Lichess is not answering");
    page.click_label("Players");
    assert!(page.shows("broadcast-tab-retry"));
    page.script.answer::<calls::BroadcastPlayers>(Vec::new());
    page.click("broadcast-tab-retry");
    assert!(!page.shows("broadcast-tab-retry"));
    assert!(!page.shows(("broadcast-player", 0usize)), "no players yet");

    page.emit(round_update(ROUND, "round001", boards(), None));
    assert!(page.shows("broadcast-moves"));
}

fn waiting_rows(page: &mut Watch) -> usize {
    (0..5usize)
        .filter(|row| page.shows(("pv-pending", *row)))
        .count()
}

#[gpui_kit::test]
fn the_engine_follows_a_broadcast_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    page.on_page(|_, _, cx| {
        crate::prefs::set(
            cx,
            crate::ViewPreference::BroadcastGridEvaluations(Some(false)),
        )
    });
    let searched = page.script.count::<calls::StartAnalysis>();
    page.click(("broadcast-cell", 0usize));
    assert_eq!(
        page.script.count::<calls::StartAnalysis>(),
        searched,
        "off at first"
    );
    assert!(page.shows("broadcast-engine"));

    page.click("broadcast-engine");

    let bar = page.drawn(|window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.find("broadcast-eval-bar").bounds().size.height
    });
    assert!(bar > gpui_kit::px(100.), "the bar is {bar:?} tall");
    let request = last_analysis(&page);
    assert_eq!(request.lines, 3);
    assert_eq!(
        request.moves.as_deref(),
        Some(&["e2e4".to_string(), "e7e5".to_string()][..])
    );
    assert_eq!(waiting_rows(&mut page), 3);
    page.emit(analysis(&request, 18., &["g1f3", "b8c6"], None));
    assert!(page.shows(("pv-eval", 0usize)));
    assert_eq!(waiting_rows(&mut page), 2);

    page.click(("pv-eval", 0usize));
    let explored = last_analysis(&page);
    assert_eq!(explored.moves.as_ref().map(Vec::len), Some(3));
    assert!(page.shows("broadcast-return"));
    page.click("broadcast-return");
    assert_eq!(last_analysis(&page).moves.as_ref().map(Vec::len), Some(2));

    let request = last_analysis(&page);
    page.emit(analysis(&request, 1., &[], Some("Stockfish stopped")));
    assert!(page.shows("broadcast-engine-retry"));
    assert_eq!(waiting_rows(&mut page), 0, "nothing searches");
    let asked = page.script.count::<calls::StartAnalysis>();
    page.click("broadcast-engine-retry");
    assert_eq!(page.script.count::<calls::StartAnalysis>(), asked + 1);

    let stops = page.script.count::<calls::StopAnalysis>();
    page.press("l");
    assert!(page.script.count::<calls::StopAnalysis>() > stops);
    page.press("l");
    let asked = page.script.count::<calls::StartAnalysis>();
    assert!(asked > 0);

    page.own_game(true);
    assert!(page.script.count::<calls::StopAnalysis>() > stops + 1);
    assert!(!page.shows(("pv-eval", 0usize)), "no line while you play");
    page.own_game(false);
    assert!(page.script.count::<calls::StartAnalysis>() > asked);
}

fn exploring_a_line(cx: &mut gpui_kit::TestAppContext) -> Watch {
    let mut page = broadcasts_with(cx, |script| {
        script.on::<calls::BroadcastRound>(|call| {
            Ok(from(json!({ "tourId": TOUR, "roundId": call.id.as_str() })))
        });
    });
    open_tour(&mut page);
    page.on_page(|_, _, cx| {
        crate::prefs::set(cx, crate::ViewPreference::BroadcastEngine(Some(true)));
        crate::prefs::set(
            cx,
            crate::ViewPreference::BroadcastEngineInfinite(Some(true)),
        );
        crate::prefs::set(
            cx,
            crate::ViewPreference::BroadcastGridEvaluations(Some(false)),
        );
    });
    page.click(("broadcast-cell", 0usize));
    let request = last_analysis(&page);
    page.emit(analysis(&request, 18., &["g1f3", "b8c6"], None));
    page.click(("pv-eval", 0usize));
    assert!(page.shows("broadcast-return"));
    page
}

#[gpui_kit::test]
fn a_game_opened_by_a_link_leaves_the_line_explored_in_another(cx: &mut gpui_kit::TestAppContext) {
    let mut page = exploring_a_line(cx);
    page.on_page(|page, window, cx| {
        page.open_broadcast(
            crate::game::BroadcastLink::Round {
                round: "round002".into(),
                game: "game0002".into(),
            },
            window,
            cx,
        )
    });
    page.emit(round_update(FEED_SESSION, "round002", boards(), None));
    assert_eq!(
        page.read(|page| page.broadcasts.history()),
        ["d2d4", "d7d5", "c2c4"]
    );
    assert!(!page.shows("broadcast-return"));
}

#[gpui_kit::test]
fn a_reconnection_keeps_the_line_explored(cx: &mut gpui_kit::TestAppContext) {
    let mut page = exploring_a_line(cx);
    let explored = page.read(|page| page.broadcasts.history());
    page.reconnect();
    page.emit(round_update(FEED_SESSION, "round002", boards(), None));
    assert_eq!(page.read(|page| page.broadcasts.history()), explored);
}

#[gpui_kit::test]
fn a_player_or_game_opened_by_a_link_stops_the_broadcasts_engine(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = exploring_a_line(cx);
    page.script.fail::<calls::CurrentGame>("No game");
    for link in ["game", "player"] {
        page.tab(Tab::Broadcasts);
        page.emit(round_update(FEED_SESSION, "round002", boards(), None));
        assert!(page.read(|page| page.broadcasts.engine.engine.busy));
        let stops = page.script.count::<calls::StopAnalysis>();
        page.on_page(|page, _, cx| match link {
            "game" => page.watch_game("abcdefgh", cx),
            _ => page.watch_player("Carlsen", cx),
        });
        assert_eq!(page.read(|page| page.tab), Tab::Friends);
        assert_eq!(
            page.script.count::<calls::StopAnalysis>(),
            stops + 1,
            "a {link} opened"
        );
    }
}

#[gpui_kit::test]
fn the_engines_settings_change_its_search(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    page.on_page(|_, _, cx| {
        crate::prefs::set(cx, crate::ViewPreference::BroadcastEngine(Some(true)));
        crate::prefs::set(
            cx,
            crate::ViewPreference::BroadcastGridEvaluations(Some(false)),
        );
    });
    page.click(("broadcast-cell", 0usize));
    assert_eq!(last_analysis(&page).infinite, Some(false));
    page.click("broadcast-engine-settings-button");
    page.click("broadcast-infinite");
    assert_eq!(last_analysis(&page).infinite, Some(true));
    page.click("broadcast-arrows");
    page.click("broadcast-bar");
    let kept = page.read_with(|_, cx| {
        let prefs = crate::prefs::get(cx);
        (
            prefs.broadcast_engine_infinite,
            prefs.broadcast_engine_arrows,
            prefs.broadcast_engine_bar,
        )
    });
    assert_eq!(kept, (Some(true), Some(false), Some(false)));
    page.click_label("Broadcast engine lines");
    page.press("down");
    page.press("down");
    page.press("enter");
    assert_eq!(last_analysis(&page).lines, 5);
}

#[gpui_kit::test]
fn the_grid_estimates_each_live_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    let mut games = boards();
    games.push(board("game0003", "Gukesh", "Pragg", &["c2c4"], true));
    page.emit(round_update(ROUND, "round002", games, None));
    let first = last_analysis(&page);
    assert_eq!(first.lines, 1);
    assert_eq!(
        first.moves.as_ref().map(Vec::len),
        Some(2),
        "the first live board"
    );
    page.emit(analysis(&first, 8., &["g1f3"], None));
    assert!(page.shows(("broadcast-cell-eval", 0usize)));
    page.emit(analysis(&first, 12., &["g1f3"], None));
    let second = last_analysis(&page);
    assert_eq!(
        second.moves.as_ref().map(Vec::len),
        Some(1),
        "the next live board"
    );

    let asked = page.script.count::<calls::StartAnalysis>();
    page.wait(Duration::from_secs(25));
    assert_eq!(page.script.count::<calls::StartAnalysis>(), asked);
    assert!(page.shows(("broadcast-cell-eval", 0usize)));

    page.click("broadcast-grid-evaluations");
    let kept = page.read_with(|_, cx| crate::prefs::get(cx).broadcast_grid_evaluations);
    assert_eq!(kept, Some(false));
    assert!(!page.shows(("broadcast-cell-eval", 0usize)));
}

#[gpui_kit::test]
fn mine_lists_the_accounts_broadcasts(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.answer::<calls::UserBroadcasts>(BroadcastPage {
            items: from(json!([summary(TOUR, "My Open", "past", false)])),
            page: 1,
            pages: 2,
        });
    });
    page.in_window(|_, cx| accounts(cx, &[], Some("me")));
    page.click_label("Mine");
    assert_eq!(
        page.script
            .calls::<calls::UserBroadcasts>()
            .last()
            .map(|args| args[0].clone()),
        Some(json!("me"))
    );
    assert!(page.shows_label("My Open"));
    assert!(page.shows("broadcast-mine-pages-page-2"));
    assert!(page.shows("broadcast-new"));

    page.script
        .answer::<calls::UserBroadcasts>(BroadcastPage::default())
        .answer::<calls::MyBroadcastRounds>(Reply::NeedsReconnect);
    page.click_label("Top");
    page.click_label("Mine");
    assert!(page.shows("broadcast-mine-reconnect"));

    page.script
        .answer::<calls::MyBroadcastRounds>(Reply::Done(Vec::new()));
    page.sign_in_again("broadcast-mine-reconnect");
    assert!(!page.shows("broadcast-mine-reconnect"));
    assert!(!page.shows_label("My Open"), "no broadcasts yet");
    assert!(page.shows("broadcast-new"));
}

#[gpui_kit::test]
fn an_organiser_adds_a_round(cx: &mut gpui_kit::TestAppContext) {
    let mut page = organising(cx, |script| {
        script.answer::<calls::CreateBroadcastRound>(Reply::Done(from(json!({
            "id": "round004", "name": "Round 4", "ongoing": false, "finished": false,
        }))));
    });
    page.click("broadcast-menu");
    page.click_label("Add round");
    assert!(dialog_open(&mut page));
    page.click_label("Name");
    page.type_text("Round 4");
    page.click_label("Starts");
    page.type_text("tomorrow");
    page.click_label("Delay");
    page.type_text("4000");
    assert_eq!(
        page.disabled("broadcast-round-save"),
        Some(true),
        "neither can be read"
    );
    page.press("backspace");
    assert_eq!(
        page.disabled("broadcast-round-save"),
        Some(true),
        "the start cannot"
    );
    page.click_label("Starts");
    page.press("secondary-a");
    page.type_text("2027-01-02 15:00");
    assert!(page.enabled("broadcast-round-save"));
    page.click("broadcast-round-save");
    let added = page.script.calls::<calls::CreateBroadcastRound>();
    assert_eq!(added.len(), 1);
    assert_eq!(
        (added[0][0].clone(), added[0][1].clone()),
        (json!("me"), json!(TOUR))
    );
    assert_eq!(added[0][2]["name"], json!("Round 4"));
    assert_eq!(added[0][2]["delay"], json!(400));
    assert!(!dialog_open(&mut page));
    assert_eq!(rounds_followed(&page).last(), Some(&json!("round002")));
}

#[gpui_kit::test]
fn an_organiser_resets_and_downloads_a_round(cx: &mut gpui_kit::TestAppContext) {
    let mut page = organising(cx, |script| {
        script.fail::<calls::ResetBroadcastRound>("Lichess is not answering");
    });
    page.click("broadcast-menu");
    page.click_label("Reset round");
    assert!(dialog_open(&mut page));
    page.click_label("Reset");
    assert_eq!(page.script.count::<calls::ResetBroadcastRound>(), 1);
    assert_eq!(
        rounds_followed(&page).len(),
        1,
        "the round is not opened again"
    );

    page.click("broadcast-menu");
    page.click_label("Download round");
    assert!(dialog_open(&mut page));
}

#[gpui_kit::test]
fn a_swipe_takes_the_engine_with_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    page.on_page(|_, _, cx| {
        crate::prefs::set(cx, crate::ViewPreference::BroadcastEngine(Some(true)));
        crate::prefs::set(
            cx,
            crate::ViewPreference::BroadcastGridEvaluations(Some(false)),
        );
    });
    page.click(("broadcast-cell", 1usize));
    let board = last_analysis(&page);
    assert_eq!(board.moves.as_ref().map(Vec::len), Some(3));
    let (started, stopped) = (
        page.script.count::<calls::StartAnalysis>(),
        page.script.count::<calls::StopAnalysis>(),
    );

    page.on_page(|page, window, cx| page.step(-1, window, cx));
    assert_eq!(page.read(|page| page.broadcasts.selected.clone()), "");
    assert_eq!(
        page.script.count::<calls::StopAnalysis>(),
        stopped + 1,
        "the board left is no longer searched"
    );

    page.on_page(|page, window, cx| page.step(1, window, cx));
    assert_eq!(
        page.read(|page| page.broadcasts.selected.clone()),
        "game0002"
    );
    assert_eq!(page.script.count::<calls::StartAnalysis>(), started + 1);
    assert_eq!(last_analysis(&page).moves, board.moves);
}

#[gpui_kit::test]
fn broadcasts_left_unanswered_load_once_lichess_answers_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.fail_as::<calls::Broadcasts>(ErrorKind::Offline);
    });
    assert!(page.shows("broadcasts-retry"));
    let asked = page.script.count::<calls::Broadcasts>();
    page.when_lichess_answers_again(|script| {
        script.answer::<calls::Broadcasts>(from(listing()));
    });
    assert!(!page.shows("broadcasts-retry"));
    assert!(page.shows_label("Live Open"));
    assert_eq!(page.script.count::<calls::Broadcasts>(), asked + 1);
}

#[gpui_kit::test]
fn a_busy_lichess_is_not_asked_for_the_broadcasts_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.fail_as::<calls::Broadcasts>(ErrorKind::RateLimited);
    });
    assert!(page.shows("broadcasts-retry"));
    assert!(!page.waits_for_lichess());
}

#[gpui_kit::test]
fn a_page_of_mine_left_unanswered_does_not_turn_back_to_the_first(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = broadcasts_with(cx, |script| {
        script
            .answer::<calls::UserBroadcasts>(BroadcastPage {
                items: from(json!([summary(TOUR, "My Open", "past", false)])),
                page: 1,
                pages: 3,
            })
            .answer::<calls::MyBroadcastRounds>(Reply::Done(Vec::new()));
    });
    page.in_window(|_, cx| accounts(cx, &[], Some("me")));
    page.script
        .fail_as::<calls::UserBroadcasts>(ErrorKind::Offline);
    page.click_label("Mine");
    assert!(page.shows("broadcasts-filter-retry"));
    page.when_lichess_answers_again(|script| {
        script.answer::<calls::UserBroadcasts>(BroadcastPage {
            items: from(json!([summary(TOUR, "My Open", "past", false)])),
            page: 1,
            pages: 3,
        });
    });
    assert!(page.shows_label("My Open"));
    page.script
        .fail_as::<calls::UserBroadcasts>(ErrorKind::Offline);
    page.click("broadcast-mine-pages-page-2");
    assert!(page.shows("broadcasts-filter-retry") && page.shows_label("My Open"));
    assert!(!page.waits_for_lichess());
}
