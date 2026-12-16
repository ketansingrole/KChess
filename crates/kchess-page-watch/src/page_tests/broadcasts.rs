use kchess_contracts::types::{BroadcastGame, BroadcastPage, GameResult, Reply, WatchPlayer};

use super::*;
use crate::Tab;

const FEED_SESSION: u64 = 20;
const TOUR: &str = "tour0001";

fn summary(id: &str, name: &str, section: &str, ongoing: bool) -> Value {
    json!({
        "tourId": id, "tourName": name, "section": section, "ongoing": ongoing,
        "roundName": "Round 2", "players": "Carlsen, Caruana",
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

fn board(id: &str, white: &str, black: &str, moves: &[&str], ongoing: bool) -> BroadcastGame {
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

fn boards() -> Vec<BroadcastGame> {
    vec![
        board("game0001", "Carlsen", "Caruana", &["e2e4", "e7e5"], true),
        board("game0002", "Ding", "Nepo", &["d2d4", "d7d5", "c2c4"], false),
    ]
}

fn round_update(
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
    })
}

fn broadcasts_with(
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

fn open_tour(page: &mut Watch) {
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
    page.click_label("Location");
    page.type_text("Wijk aan Zee");
    page.click("broadcast-event-save");
    let sent = page.script.calls::<calls::UpdateBroadcast>();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][1], json!(TOUR));
    assert_eq!(sent[0][2]["info"]["location"], json!("Wijk aan Zee"));
    assert_eq!(sent[0][2]["visibility"], json!("private"));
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
    assert_eq!(page.in_window(|_, cx| crate::covers_shown(cx)), 1);
    assert_eq!(
        page.script.calls::<calls::LichessPicture>(),
        [[json!(cover)], [json!(refused)]]
    );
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
