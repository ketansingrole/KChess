use crate::fixtures;
use crate::support::{signed_out_service, until};

use std::sync::{Arc, Mutex};

use fixtures::{Recording, Reply, Request, serve};
use kchess_contracts::check::{BroadcastQuery, WatchSession, check};
use kchess_contracts::types::BroadcastSection;
use kchess_core_lichess::lichess::watch::{
    BroadcastUpdate, Spectator, TvMoves, WatchFrame, WatchSink, WatchState, WatchTarget,
    WatchTargetFields, align_tv_moves, broadcast_game, broadcast_summaries, parse_game_details,
    parse_tv_game, tv_moves, tv_moves_since,
};
use kchess_domain::perf::Speed;
use kchess_domain::replay;
use kchess_domain::variant::{Setup, Variant};
use serde_json::{Value, json};
use tokio::sync::mpsc;

const INITIAL: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[derive(Default)]
struct Sink {
    frames: Mutex<Vec<WatchFrame>>,
    states: Mutex<Vec<WatchState>>,
    broadcasts: Mutex<Vec<BroadcastUpdate>>,
}

impl WatchSink for Sink {
    fn frame(&self, frame: WatchFrame) {
        self.frames.lock().unwrap().push(frame);
    }

    fn state(&self, state: WatchState) {
        self.states.lock().unwrap().push(state);
    }

    fn broadcast(&self, update: BroadcastUpdate) {
        self.broadcasts.lock().unwrap().push(update);
    }
}

fn game_description(status: &str, winner: Option<&str>) -> Value {
    let mut description = json!({
        "id": "Game0001", "variant": { "key": "standard" }, "speed": "bullet",
        "status": { "name": status },
        "players": {
            "white": { "user": { "name": "donnyrules" }, "rating": 2550 },
            "black": { "user": { "name": "Solotorneos78" }, "rating": 2361 }
        }
    });
    if let Some(winner) = winner {
        description["winner"] = json!(winner);
    }
    description
}

#[tokio::test]
async fn a_game_that_ends_keeps_its_final_position() {
    let fixture = serve(|seen: &Request| {
        if seen.path() != "/api/stream/game/Game0001" {
            return Reply::Hang;
        }
        let (tx, rx) = mpsc::unbounded_channel::<String>();
        for record in [
            game_description("started", None),
            json!({ "fen": INITIAL, "wc": 60, "bc": 60 }),
            json!({
                "fen": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
                "lm": "e2e4", "wc": 59, "bc": 60
            }),
            game_description("resign", Some("white")),
        ] {
            tx.send(format!("{record}\n")).unwrap();
        }
        Reply::Stream(rx)
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let spectator = Spectator::new(
        signed_out_service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    spectator.watch(
        WatchTarget::new(WatchTargetFields::Game("Game0001".into())).expect("a game to watch"),
    );
    until("the final frame", || {
        sink.frames
            .lock()
            .unwrap()
            .iter()
            .any(|frame| frame.status.as_ref().map(|status| status.as_str()) == Some("resign"))
    })
    .await;
    let last = sink.frames.lock().unwrap().last().cloned().unwrap();
    spectator.stop();
    assert_eq!(
        last.status.as_ref().map(|status| status.as_str()),
        Some("resign")
    );
    assert!(
        last.fen.starts_with("rnbqkbnr/pppppppp/8/8/4P3/"),
        "the board went back to the start: {}",
        last.fen
    );
    assert_eq!(last.last_move.as_deref(), Some("e2e4"));
}

fn fen_after(ply: usize) -> String {
    let uci: Vec<String> = line_uci()[..ply].iter().map(|m| m.to_string()).collect();
    replay::replay_setup(Variant::Standard, INITIAL, &uci)
        .unwrap()
        .fen
}

#[test]
fn validates_watch_targets_and_broadcast_queries() {
    let target = |value: Value| check::<WatchTarget>(value);
    assert_eq!(
        target(json!({ "channel": "rapid" })),
        WatchTarget::new(WatchTargetFields::Channel("rapid".into())).map_err(|e| e.said)
    );
    assert_eq!(
        target(json!({ "gameId": "AbCd1234" })),
        WatchTarget::new(WatchTargetFields::Game("AbCd1234".into())).map_err(|e| e.said)
    );
    assert!(target(json!({ "channel": "../x" })).is_err());
    let query = |value: Option<Value>| check::<Option<BroadcastQuery>>(value.unwrap_or_default());
    assert_eq!(query(None), Ok(None));
    assert_eq!(
        query(Some(json!(" Open "))).map(|query| query.map(BroadcastQuery::into_string)),
        Ok(Some("Open".to_string()))
    );
    assert!(query(Some(json!("x".repeat(101)))).is_err());
    let session = |value: Value| check::<WatchSession>(value);
    assert_eq!(session(json!(3)).map(|session| session.get()), Ok(3));
    assert!(session(json!(0)).is_err());
    assert!(session(json!("3")).is_err());
}

#[test]
fn broadcast_covers_on_either_lichess_picture_host_are_kept() {
    let cover = "https://image.lichess.org/display?fmt=webp&h=400&op=thumbnail&path=l8Q7G0nSOaPd.webp&w=800&sig=0f0e6de6ad747cabe47e48b0f18eb43b46ffdc95";
    let entry = |id: &str, image: &str| {
        json!({
            "tour": { "id": id, "name": "Championship", "image": image },
            "round": { "id": "round123", "name": "Game 1", "ongoing": true }
        })
    };
    let found = broadcast_summaries(
        &[
            entry("tour0001", cover),
            entry(
                "tour0002",
                "https://image.lichess1.org/display?path=old.webp",
            ),
            entry(
                "tour0003",
                "http://image.lichess.org/display?path=plain.webp",
            ),
            entry(
                "tour0004",
                "https://image.lichess.org.example.com/cover.webp",
            ),
            entry("tour0005", "https://image.lichess.org:8443/cover.webp"),
        ],
        BroadcastSection::Active,
    );
    let images: Vec<_> = found.iter().map(|found| found.image.as_deref()).collect();
    assert_eq!(
        images,
        [
            Some(cover),
            Some("https://image.lichess1.org/display?path=old.webp"),
            None,
            None,
            None
        ]
    );
}

#[test]
fn broadcast_summaries_classify_scheduled_rounds_and_keep_trusted_images() {
    let entries = [
        json!({
            "tour": { "id": "tour1234", "name": "Open", "image": "https://image.lichess1.org/example.webp" },
            "round": { "id": "round123", "name": "Round 4", "startsAt": 1800000000000i64 }
        }),
        json!({
            "tour": { "id": "tour5678", "name": "Live", "image": "https://untrusted.example/image.jpg" },
            "round": { "id": "round456", "name": "Round 1", "ongoing": true }
        }),
        json!({
            "tour": { "id": "tour9012", "name": "Finished" },
            "round": { "id": "round789", "name": "Final", "finished": true }
        }),
    ];
    let found = broadcast_summaries(&entries, BroadcastSection::Past);
    crate::support::wire::assert_wire("broadcasts.summaries", &found);
    assert_eq!(found[0].section, BroadcastSection::Upcoming);
    assert_eq!(found[0].starts_at, Some(1800000000000));
    assert_eq!(
        found[0].image.as_deref(),
        Some("https://image.lichess1.org/example.webp")
    );
    assert_eq!(found[1].section, BroadcastSection::Active);
    assert!(found[1].ongoing);
    assert!(found[1].image.is_none());
    assert_eq!(found[2].section, BroadcastSection::Past);
    assert!(
        broadcast_summaries(
            &[json!({ "tour": { "id": 123 } })],
            BroadcastSection::Active
        )
        .is_empty()
    );
}

const PGN: &str = "[Event \"Test Open\"]
[White \"Alpha\"]
[Black \"Beta\"]
[WhiteElo \"2500\"]
[WhiteTitle \"GM\"]
[Result \"*\"]
[GameURL \"https://lichess.org/broadcast/test/round-1/Nhw57KE3/2AJYiCJG\"]

1. e4 { [%clk 0:30:00] } 1... e5 { [%clk 0:29:40] } 2. Nf3 { [%eval 0.2] [%clk 0:29:10] } *";

#[test]
fn reads_a_broadcast_board_players_clocks_moves_and_its_chapter_id() {
    let game = broadcast_game(PGN).unwrap();
    assert_eq!(game.id, "2AJYiCJG");
    assert_eq!(game.white.name, "Alpha");
    assert_eq!(game.white.title.as_deref(), Some("GM"));
    assert_eq!(game.white.rating, Some(2500.0));
    assert_eq!(game.black.name, "Beta");
    assert_eq!(game.moves, ["e2e4", "e7e5", "g1f3"]);
    assert_eq!(game.white_clock, Some(1750.0));
    assert_eq!(game.black_clock, Some(1780.0));
    assert!(game.ongoing);
    assert_eq!(game.start_fen, INITIAL);
    assert!(
        broadcast_game("not a game")
            .map(|g| g.moves)
            .unwrap_or_default()
            .is_empty()
    );
}

#[test]
fn keeps_the_time_control_and_rated_flag_the_tv_feed_leaves_out() {
    let details = parse_game_details(&json!({
        "id": "abcdefgh",
        "rated": true,
        "speed": "bullet",
        "clock": { "initial": 60, "increment": 0, "totalTime": 60 }
    }));
    assert_eq!(details.rated, Some(true));
    assert_eq!(details.speed, Some(Speed::Bullet.into()));
    assert_eq!(
        details.clock.map(|c| (c.initial, c.increment)),
        Some((60.0, 0.0))
    );
    let correspondence = parse_game_details(&json!({ "rated": false, "speed": "correspondence" }));
    assert_eq!(correspondence.rated, Some(false));
    assert!(correspondence.clock.is_none());
    assert_eq!(parse_game_details(&json!({ "rated": "yes" })).rated, None);
}

#[test]
fn reads_the_start_moves_and_result_from_a_game_export() {
    let game = parse_tv_game(&json!({
        "variant": "chess960",
        "initialFen": "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1",
        "moves": "e4 e5",
        "status": "mate",
        "winner": "black",
        "rated": true
    }));
    let setup = game.setup.clone().unwrap();
    assert_eq!(setup.variant, Variant::Chess960);
    assert_eq!(
        setup.fen,
        "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1"
    );
    assert_eq!(game.san, ["e4", "e5"]);
    assert_eq!(
        game.status.as_ref().map(|status| status.as_str()),
        Some("mate")
    );
    assert_eq!(game.winner, Some(kchess_domain::color::Color::Black));
    assert_eq!(game.details.rated, Some(true));
    let house = parse_tv_game(&json!({ "variant": "crazyhouse", "moves": "e4" }));
    assert_eq!(house.setup.unwrap().variant, Variant::Crazyhouse);
    let italian = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 0 1";
    let from_position = parse_tv_game(&json!({
        "variant": "fromPosition",
        "initialFen": italian,
        "moves": "Bc5"
    }));
    let setup = from_position.setup.unwrap();
    assert_eq!(setup.variant, Variant::Standard);
    assert_eq!(setup.fen, italian);
    assert_eq!(from_position.san, ["Bc5"]);
    assert!(
        parse_tv_game(&json!({ "variant": "bughouse", "moves": "e4" }))
            .setup
            .is_none()
    );
}

fn line_uci() -> Vec<&'static str> {
    vec!["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5"]
}

fn san() -> Vec<String> {
    ["e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn key(ply: usize) -> String {
    fen_after(ply)
        .split(' ')
        .take(2)
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn joins_a_lagging_export_to_the_moves_the_feed_sent_after_it() {
    let feed = vec![key(3), key(4), key(5), key(6)];
    let live = vec![
        Some("b8c6".to_string()),
        Some("f1c4".to_string()),
        Some("f8c5".to_string()),
    ];
    let moves = align_tv_moves(&Setup::standard(), &san()[..4], &feed, &live).unwrap();
    assert_eq!(moves, line_uci());
}

#[test]
fn waits_while_the_export_has_not_reached_anything_the_feed_showed() {
    let feed = vec![key(5), key(6)];
    assert!(
        align_tv_moves(
            &Setup::standard(),
            &san()[..3],
            &feed,
            &[Some("f8c5".to_string())]
        )
        .is_none()
    );
}

#[test]
fn refuses_a_list_with_a_gap_or_that_ends_somewhere_else_than_the_board() {
    let feed = vec![key(3), key(4), key(5)];
    assert!(
        align_tv_moves(
            &Setup::standard(),
            &san()[..3],
            &feed,
            &[Some("b8c6".to_string()), None]
        )
        .is_none()
    );
    assert!(
        align_tv_moves(
            &Setup::standard(),
            &san()[..3],
            &feed,
            &[Some("b8c6".to_string()), Some("f1b5".to_string())]
        )
        .is_none()
    );
}

#[test]
fn every_listed_tv_channel_is_a_valid_watch_target() {
    for (channel, _) in kchess_core_lichess::lichess::watch::TV_CHANNELS {
        assert!(
            check::<WatchTarget>(json!({ "channel": channel })).is_ok(),
            "{channel}"
        );
    }
}

fn feed_of(plies: &[usize], unnamed: &[usize]) -> (Vec<String>, Vec<String>, Vec<Option<String>>) {
    let keys = plies.iter().map(|ply| key(*ply)).collect();
    let raw = plies.iter().map(|ply| fen_after(*ply)).collect();
    let live = plies
        .windows(2)
        .map(|pair| {
            (pair[1] == pair[0] + 1 && !unnamed.contains(&pair[1]))
                .then(|| line_uci()[pair[1] - 1].to_string())
        })
        .collect();
    (keys, raw, live)
}

#[test]
fn the_moves_an_export_leaves_out_are_found_from_the_feeds_position() {
    let (feed, raw, live) = feed_of(&[3, 4], &[]);
    assert_eq!(
        tv_moves(&Setup::standard(), &san()[..1], &feed, &raw, &live),
        TvMoves::Lined(line_uci()[..4].iter().map(|m| m.to_string()).collect())
    );
    let (feed, raw, live) = feed_of(&[6], &[]);
    assert_eq!(
        tv_moves(&Setup::standard(), &san()[..3], &feed, &raw, &live),
        TvMoves::Behind(line_uci()[..3].iter().map(|m| m.to_string()).collect(), 3)
    );
    let (feed, raw, live) = feed_of(&[2], &[]);
    let other: Vec<String> = ["d4", "d5"].map(String::from).to_vec();
    assert_eq!(
        tv_moves(&Setup::standard(), &other, &feed, &raw, &live),
        TvMoves::Unknown
    );
}

#[test]
fn moves_brought_up_to_a_feed_that_reconnected_count_the_plies_it_missed() {
    let lined = TvMoves::Lined(line_uci()[..3].iter().map(|m| m.to_string()).collect());
    let (_, raw, live) = feed_of(&[3, 5], &[]);
    assert_eq!(
        tv_moves_since(lined.clone(), 1, &raw, &live),
        TvMoves::Behind(line_uci()[..3].iter().map(|m| m.to_string()).collect(), 2)
    );
    let (_, raw, live) = feed_of(&[3, 4, 5], &[]);
    assert_eq!(
        tv_moves_since(lined, 1, &raw, &live),
        TvMoves::Lined(line_uci()[..5].iter().map(|m| m.to_string()).collect())
    );
}
