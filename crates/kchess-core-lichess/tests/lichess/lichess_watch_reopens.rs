use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt;
use kchess_contracts::ErrorKind;
use kchess_contracts::types::WatchPhase;
use kchess_core_base::net::{Answer, Http, NetError, Transport, answer};
use kchess_core_lichess::lichess::accounts::Lichess;
use kchess_core_lichess::lichess::client::{LichessClient, http_client_builder};
use kchess_core_lichess::lichess::policy::Policy;
use kchess_core_lichess::lichess::watch::{
    BroadcastUpdate, GameStreams, Spectator, WatchFrame, WatchSink, WatchState, WatchTarget,
    WatchTargetFields,
};
use serde_json::{Value, json};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::fixtures::{MemoryStore, MemoryTokens, Recording, capabilities_for};

const TV: &str = "/api/tv/best/feed";
const GAME: &str = "/api/stream/game/Game0001";
const ROUND: &str = "/api/stream/broadcast/round/Round001.pgn";
const PLAYERS: &str = "/api/stream/games-by-users";
const BOARDS: &str = "/api/stream/games/";
const EXPORT: &str = "/api/games/export/_ids";

const AFTER_E4: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
const AFTER_E5: &str = "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2";
const AFTER_NF3: &str = "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2";
const AFTER_C5: &str = "rnbqkbnr/pp1ppppp/8/2p5/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2";
const RECONNECTING: &str = "Connection interrupted. Reconnecting…";

#[derive(Clone)]
enum Feed {
    DropsAfter(u64, String),
    StaysOpen(String),
    GoesOn(String, u64, String),
    Closes(String),
    Refused(u16),
    BusyFor(u32),
    Unreachable,
}

type Watch = fn(Watching) -> Watching;
type Script = Box<dyn Fn(&str, usize) -> Feed + Send + Sync>;

struct Wire {
    script: Script,
    began: Instant,
    asked: Mutex<Vec<(String, u64)>>,
}

impl Wire {
    fn asked(&self, path: &str) -> Vec<u64> {
        let asked = self.asked.lock().unwrap();
        let to = asked.iter().filter(|(known, _)| known.starts_with(path));
        to.map(|(_, at)| *at).collect()
    }
}

impl Transport for Wire {
    fn execute(&self, request: reqwest::Request) -> Answer {
        let url = request.url().clone();
        let path = url.path().to_string();
        let nth = {
            let mut asked = self.asked.lock().unwrap();
            asked.push((path.clone(), self.began.elapsed().as_secs()));
            asked.iter().filter(|(known, _)| *known == path).count()
        };
        let sent = |body: String| futures_util::stream::iter([Ok(Bytes::from(body))]);
        let answered = match (self.script)(&path, nth) {
            Feed::DropsAfter(seconds, body) => {
                let dropped = futures_util::stream::once(async move {
                    tokio::time::sleep(Duration::from_secs(seconds)).await;
                    Err(std::io::Error::other("dropped"))
                });
                answer(url, 200, &[], sent(body).chain(Box::pin(dropped)))
            }
            Feed::StaysOpen(body) => {
                let open = futures_util::stream::pending();
                answer(url, 200, &[], sent(body).chain(open))
            }
            Feed::GoesOn(body, seconds, next) => {
                let later = futures_util::stream::once(async move {
                    tokio::time::sleep(Duration::from_secs(seconds)).await;
                    Ok(Bytes::from(next))
                });
                let open = futures_util::stream::pending();
                answer(url, 200, &[], sent(body).chain(Box::pin(later)).chain(open))
            }
            Feed::Closes(body) => answer(url, 200, &[], sent(body)),
            Feed::Refused(status) => answer(url, status, &[], sent("{}".into())),
            Feed::BusyFor(seconds) => {
                let wait = seconds.to_string();
                answer(url, 429, &[("retry-after", &wait)], sent("{}".into()))
            }
            Feed::Unreachable => Err(NetError::Transport {
                timeout: false,
                message: "no route".into(),
            }),
        };
        Box::pin(async move { answered })
    }
}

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

struct Watching {
    wire: Arc<Wire>,
    sink: Arc<Sink>,
    host: Arc<Recording>,
    lichess: Arc<Lichess>,
    spectator: Spectator,
}

fn over(script: impl Fn(&str, usize) -> Feed + Send + Sync + 'static) -> Watching {
    let wire = Arc::new(Wire {
        script: Box::new(script),
        began: Instant::now(),
        asked: Mutex::default(),
    });
    let host = Arc::new(Recording::default());
    let transport = Arc::clone(&wire) as Arc<dyn Transport>;
    let http = Http::build(http_client_builder(), None, None, Some(transport)).unwrap();
    let policy = Policy::new(host.clone(), host.clone(), http, CancellationToken::new());
    let lichess = Arc::new(Lichess::new(
        LichessClient::with_base("http://lichess.test", policy),
        capabilities_for(&host),
        MemoryStore::with_accounts(&[]),
        MemoryTokens::with(&[]),
        host.clone(),
    ));
    let sink = Arc::new(Sink::default());
    let spectator = Spectator::new(
        Arc::clone(&lichess),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    Watching {
        wire,
        sink,
        host,
        lichess,
        spectator,
    }
}

impl Watching {
    fn tv(self) -> Watching {
        let best = WatchTargetFields::Channel("best".into());
        self.spectator.watch(WatchTarget::new(best).unwrap());
        self
    }

    fn game(self) -> Watching {
        let game = WatchTargetFields::Game("Game0001".into());
        self.spectator.watch(WatchTarget::new(game).unwrap());
        self
    }

    fn round(self) -> Watching {
        self.spectator.watch_round("Round001");
        self
    }

    fn told(&self) -> Vec<(WatchPhase, Option<String>)> {
        let states = self.sink.states.lock().unwrap();
        let mut told: Vec<_> = states
            .iter()
            .map(|state| {
                (
                    state.phase,
                    state.message.as_ref().map(|said| said.english()),
                )
            })
            .collect();
        told.dedup();
        told
    }

    fn positions(&self) -> Vec<String> {
        let frames = self.sink.frames.lock().unwrap();
        let mut shown: Vec<String> = frames
            .iter()
            .map(|frame| frame.fen.split(' ').next().unwrap().to_string())
            .collect();
        shown.dedup();
        shown
    }

    fn last_frame(&self) -> WatchFrame {
        self.sink.frames.lock().unwrap().last().cloned().unwrap()
    }

    fn round_said(&self) -> Vec<(Option<bool>, Option<String>, Option<String>)> {
        let updates = self.sink.broadcasts.lock().unwrap();
        let mut said: Vec<_> = updates
            .iter()
            .map(|update| {
                let error = update.error.as_ref().map(|said| said.english());
                let reconnecting = update.reconnecting.as_ref().map(|said| said.english());
                (update.ended, error, reconnecting)
            })
            .collect();
        said.dedup();
        said
    }

    fn games_said(&self) -> Vec<Value> {
        let events = self.host.events.lock().unwrap();
        let updates = events.iter().filter(|(name, _)| name == "watch:games");
        updates.map(|(_, update)| update.clone()).collect()
    }
}

async fn pass(seconds: u64) {
    tokio::time::sleep(Duration::from_secs(seconds)).await;
}

fn lines(records: &[Value]) -> String {
    records.iter().map(|record| format!("{record}\n")).collect()
}

fn board(fen: &str) -> String {
    fen.split(' ').next().unwrap().to_string()
}

fn featured(fen: &str, white: u32, black: u32) -> Value {
    json!({ "t": "featured", "d": {
        "id": "TvGame01", "orientation": "white", "fen": fen,
        "players": [
            { "color": "white", "user": { "name": "Ann" }, "rating": 2800, "seconds": white },
            { "color": "black", "user": { "name": "Ben" }, "rating": 2700, "seconds": black },
        ],
    }})
}

fn tv_move(fen: &str, uci: &str) -> Value {
    json!({ "t": "fen", "d": { "fen": fen, "lm": uci, "wc": 170, "bc": 175 } })
}

fn described(status: &str) -> Value {
    json!({
        "id": "Game0001", "variant": { "key": "standard" }, "speed": "blitz",
        "status": { "name": status },
        "players": {
            "white": { "user": { "name": "Ann" }, "rating": 2550 },
            "black": { "user": { "name": "Ben" }, "rating": 2361 },
        },
    })
}

fn played(fen: &str, uci: &str, white: u32, black: u32) -> Value {
    json!({ "fen": fen, "lm": uci, "wc": white, "bc": black })
}

fn pgn(id: &str, moves: &str) -> String {
    format!(
        "[Event \"Round\"]\n[White \"Ann\"]\n[Black \"Ben\"]\n[Result \"*\"]\n\
         [GameURL \"https://lichess.org/broadcast/a/b/Round001/{id}\"]\n\n{moves} *\n\n\n"
    )
}

fn exported(moves: &str) -> Feed {
    Feed::Closes(lines(&[json!({
        "id": "TvGame01", "variant": "standard", "speed": "blitz", "rated": true,
        "status": "started", "moves": moves,
    })]))
}

#[tokio::test(start_paused = true)]
async fn a_dropped_tv_feed_is_opened_again_and_the_moves_played_meanwhile_are_shown_once() {
    let watching = over(|path, nth| match (path, nth) {
        (TV, 1) => Feed::DropsAfter(
            20,
            lines(&[featured(AFTER_E4, 180, 180), tv_move(AFTER_E5, "e7e5")]),
        ),
        (TV, 2) => Feed::StaysOpen(lines(&[featured(AFTER_NF3, 165, 171)])),
        (EXPORT, _) => exported("e4 e5 Nf3"),
        _ => Feed::Refused(404),
    })
    .tv();
    pass(40).await;
    assert_eq!(watching.wire.asked(TV), [0, 21]);
    assert_eq!(
        watching.told(),
        [
            (WatchPhase::Connecting, None),
            (WatchPhase::Connected, None),
            (WatchPhase::Connecting, None),
            (WatchPhase::Connected, None),
        ],
        "a short drop says nothing"
    );
    assert_eq!(
        watching.positions(),
        [AFTER_E4, AFTER_E5, AFTER_NF3].map(board)
    );
    let last = watching.last_frame();
    assert_eq!(
        (last.white_clock, last.black_clock),
        (Some(165.0), Some(171.0))
    );
    let moves = ["e2e4", "e7e5", "g1f3"].map(String::from).to_vec();
    assert_eq!((last.moves, last.moves_behind), (Some(moves), None));
}

#[tokio::test(start_paused = true)]
async fn a_tv_games_moves_that_fail_with_its_feed_show_no_error() {
    let watching = over(|path, nth| match (path, nth) {
        (TV, 1) => Feed::DropsAfter(3, lines(&[featured(AFTER_E5, 180, 180)])),
        (TV, nth) if nth > 12 => Feed::StaysOpen(lines(&[featured(AFTER_E5, 160, 180)])),
        (EXPORT, nth) if nth > 4 => exported("e4 e5"),
        _ => Feed::Unreachable,
    })
    .tv();
    pass(120).await;
    let frames = watching.sink.frames.lock().unwrap().clone();
    assert!(frames.iter().all(|frame| frame.moves_error.is_none()));
    let last = frames.last().unwrap();
    assert_eq!(last.moves.as_ref().map(Vec::len), Some(2));
    assert_eq!(last.white_clock, Some(160.0));
}

#[tokio::test(start_paused = true)]
async fn a_dropped_games_replay_never_takes_the_board_back_and_its_clock_ran_on() {
    let start = [
        described("started"),
        played(AFTER_E4, "e2e4", 180, 180),
        played(AFTER_E5, "e7e5", 180, 178),
    ];
    let watching = over(move |path, nth| match (path, nth) {
        (GAME, 1) => Feed::DropsAfter(20, lines(&start)),
        (GAME, 2) => Feed::DropsAfter(20, lines(&start)),
        (GAME, 3) => {
            let next = [played(AFTER_NF3, "g1f3", 130, 178)];
            Feed::StaysOpen(lines(&[&start[..], &next[..]].concat()))
        }
        _ => Feed::Refused(404),
    })
    .game();
    pass(30).await;
    let thinking = watching.last_frame();
    assert_eq!(thinking.white_clock.map(f64::round), Some(159.0));
    assert_eq!(thinking.black_clock, Some(178.0));
    pass(30).await;
    assert_eq!(
        watching.positions(),
        [board(kchess_domain::rules::INITIAL_FEN)]
            .into_iter()
            .chain([AFTER_E4, AFTER_E5, AFTER_NF3].map(board))
            .collect::<Vec<_>>()
    );
    assert_eq!(watching.last_frame().white_clock, Some(130.0));
}

#[tokio::test(start_paused = true)]
async fn a_move_played_after_a_takeback_during_a_drop_is_shown_at_once() {
    let one = [described("started"), played(AFTER_E4, "e2e4", 180, 180)];
    let three = [
        &one[..],
        &[
            played(AFTER_E5, "e7e5", 180, 178),
            played(AFTER_NF3, "g1f3", 170, 178),
        ],
    ]
    .concat();
    let watching = over(move |path, nth| match (path, nth) {
        (GAME, 1) => Feed::DropsAfter(20, lines(&three)),
        (GAME, 2) => Feed::GoesOn(
            lines(&one),
            30,
            lines(&[played(AFTER_C5, "c7c5", 180, 140)]),
        ),
        _ => Feed::Refused(404),
    })
    .game();
    pass(40).await;
    assert_eq!(
        watching.last_frame().fen.split(' ').next(),
        Some(&*board(AFTER_NF3))
    );
    pass(12).await;
    let shown = watching.last_frame();
    assert_eq!(shown.fen.split(' ').next(), Some(&*board(AFTER_C5)));
    assert_eq!(shown.black_clock, Some(140.0));
}

#[tokio::test(start_paused = true)]
async fn a_tv_feed_lichess_closes_is_opened_again() {
    let watching = over(|path, nth| match (path, nth) {
        (TV, 1) => Feed::Closes(lines(&[featured(AFTER_E4, 180, 180)])),
        (TV, _) => Feed::StaysOpen(lines(&[featured(AFTER_E5, 180, 170)])),
        (EXPORT, _) => exported("e4 e5"),
        _ => Feed::Refused(404),
    })
    .tv();
    pass(600).await;
    assert_eq!(
        watching.wire.asked(TV)[..3],
        [0, 1, 46],
        "then only on silence"
    );
    assert_eq!(watching.told().last(), Some(&(WatchPhase::Connected, None)));
    assert_eq!(watching.positions(), [AFTER_E4, AFTER_E5].map(board));

    let watching = over(|path, _| match path {
        TV => Feed::Closes(String::new()),
        _ => Feed::Refused(404),
    })
    .tv();
    pass(600).await;
    let asked = watching.wire.asked(TV).len();
    assert!(asked < 45, "{asked} requests in ten minutes");
}

#[tokio::test(start_paused = true)]
async fn a_dropped_round_is_sent_again_whole_and_a_game_cut_short_is_left_out() {
    let boards = |moves: &str| -> String {
        (0..64)
            .map(|n| pgn(&format!("Game{n:04}"), moves))
            .collect()
    };
    let half = pgn("Game0000", "1. e4 e5 2. Nf3");
    let first = [boards("1. e4").as_str(), &half[..half.len() - 12]].concat();
    let second = boards("1. e4 e5");
    let watching = over(move |path, nth| match (path, nth) {
        (ROUND, 1) => Feed::DropsAfter(3600, first.clone()),
        (ROUND, 2) => Feed::StaysOpen(second.clone()),
        _ => Feed::Refused(404),
    })
    .round();
    pass(3700).await;
    assert_eq!(watching.wire.asked(ROUND), [0, 3601], "one request a drop");
    assert_eq!(watching.round_said(), [(None, None, None)]);
    let updates = watching.sink.broadcasts.lock().unwrap().clone();
    let games: Vec<_> = updates.iter().flat_map(|update| &update.games).collect();
    assert_eq!(games.len(), 128);
    assert!(games[64..].iter().all(|game| game.moves.len() == 2));
}

#[tokio::test(start_paused = true)]
async fn a_long_outage_says_so_then_ends_once_its_time_is_up() {
    let tv = lines(&[featured(AFTER_E4, 180, 180)]);
    let round = pgn("Game0000", "1. e4");
    let script = move |path: &str, nth: usize| match (path, nth) {
        (TV, 1) => Feed::DropsAfter(20, tv.clone()),
        (ROUND, 1) => Feed::DropsAfter(20, round.clone()),
        (EXPORT, _) => exported("e4"),
        _ => Feed::Unreachable,
    };
    let watching = over(script.clone()).tv();
    pass(300).await;
    let waiting = (WatchPhase::Connecting, Some(RECONNECTING.to_string()));
    assert_eq!(watching.told().last(), Some(&waiting));
    pass(500).await;
    let ended = watching
        .sink
        .states
        .lock()
        .unwrap()
        .last()
        .cloned()
        .unwrap();
    assert_eq!(ended.phase, WatchPhase::Error);
    assert_eq!(ended.kind, Some(ErrorKind::Offline));
    let asked = watching.wire.asked(TV);
    assert!(asked.len() < 140, "{} requests", asked.len());
    pass(3600).await;
    assert_eq!(watching.wire.asked(TV), asked);

    let watching = over(script).round();
    pass(800).await;
    let said = watching.round_said();
    let away = (None, None, Some(RECONNECTING.to_string()));
    assert_eq!(said[..2], [(None, None, None), away]);
    assert_eq!(said.len(), 3);
    assert!(said[2].0 == Some(true) && said[2].1.is_some() && said[2].2.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_feed_that_was_never_open_ends_at_once() {
    let watching = over(|_, _| Feed::Unreachable).tv();
    pass(10).await;
    let told = watching.told();
    assert_eq!(told.last().unwrap().0, WatchPhase::Error);
    let asked = watching.wire.asked(TV).len();
    pass(600).await;
    assert_eq!(watching.wire.asked(TV).len(), asked);
}

#[tokio::test(start_paused = true)]
async fn an_end_for_good_after_a_drop_is_told_at_once() {
    for (status, kind) in [
        (404, ErrorKind::NotFound),
        (401, ErrorKind::Login),
        (403, ErrorKind::Refused),
    ] {
        let watching = over(move |path, nth| match (path, nth) {
            (TV, 1) => Feed::DropsAfter(20, lines(&[featured(AFTER_E4, 180, 180)])),
            (EXPORT, _) => exported("e4"),
            _ => Feed::Refused(status),
        })
        .tv();
        pass(600).await;
        let last = watching.sink.states.lock().unwrap().last().cloned();
        assert_eq!(last.and_then(|state| state.kind), Some(kind));
        assert_eq!(watching.wire.asked(TV), [0, 21]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_game_that_is_over_and_a_round_that_closed_are_not_opened_again() {
    let over_game = lines(&[
        described("started"),
        played(AFTER_E4, "e2e4", 180, 180),
        described("resign"),
    ]);
    let watching = over(move |_, _| Feed::DropsAfter(1, over_game.clone())).game();
    pass(600).await;
    assert_eq!(watching.wire.asked(GAME), [0]);
    assert_eq!(watching.told().last(), Some(&(WatchPhase::Ended, None)));

    let watching = over(|_, _| Feed::Closes(pgn("Game0000", "1. e4"))).round();
    pass(600).await;
    assert_eq!(watching.wire.asked(ROUND), [0]);
    assert_eq!(
        watching.round_said().last(),
        Some(&(Some(true), None, None))
    );
}

#[tokio::test(start_paused = true)]
async fn a_busy_lichess_is_left_alone_for_as_long_as_it_asks() {
    let watching = over(|path, nth| match (path, nth) {
        (ROUND, 1) => Feed::DropsAfter(20, pgn("Game0000", "1. e4")),
        (ROUND, 2) => Feed::BusyFor(200),
        _ => Feed::StaysOpen(pgn("Game0000", "1. e4 e5")),
    })
    .round();
    pass(600).await;
    let asked = watching.wire.asked(ROUND);
    assert_eq!(asked[..2], [0, 21]);
    assert_eq!(asked.len(), 3);
    assert!(asked[2] >= 221, "{asked:?}");
}

#[tokio::test(start_paused = true)]
async fn a_feed_left_while_it_is_away_is_not_opened_again() {
    let script = |path: &str, _: usize| match path {
        EXPORT => Feed::Refused(404),
        ROUND => Feed::DropsAfter(20, pgn("Game0000", "1. e4")),
        TV => Feed::DropsAfter(20, lines(&[featured(AFTER_E4, 180, 180)])),
        _ => Feed::DropsAfter(20, lines(&[described("started")])),
    };
    let feeds: [(&str, Watch); 3] = [
        (TV, Watching::tv),
        (GAME, Watching::game),
        (ROUND, Watching::round),
    ];
    for (path, watch) in feeds {
        let watching = watch(over(script));
        pass(20).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        watching.spectator.stop();
        let told = watching.told();
        pass(600).await;
        assert_eq!(watching.wire.asked(path).len(), 1, "{path}");
        assert_eq!(watching.told(), told, "{path}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_link_that_keeps_dropping_is_asked_for_less_and_less_often() {
    let watching = over(|_, _| Feed::DropsAfter(1, pgn("Game0000", "1. e4"))).round();
    pass(600).await;
    let asked = watching.wire.asked(ROUND);
    assert_eq!(asked[..5], [0, 2, 5, 10, 19]);
    assert!(asked.len() < 45, "{} requests in ten minutes", asked.len());
}

fn streamed(id: &str) -> Value {
    json!({
        "id": id, "variant": "standard", "speed": "blitz", "statusName": "started",
        "players": { "white": { "userId": "ann" }, "black": { "userId": "ben" } },
    })
}

#[tokio::test(start_paused = true)]
async fn the_boards_and_the_players_games_come_back_after_a_drop() {
    let script = |path: &str, nth: usize| match path {
        EXPORT => Feed::Closes(lines(&[json!({
            "id": "Game0001", "variant": "standard", "status": "started",
            "moves": if nth > 2 { "e4 e5" } else { "e4" },
        })])),
        _ => match nth {
            1 => Feed::DropsAfter(4, lines(&[streamed("Game0001")])),
            2..6 => Feed::Unreachable,
            _ => Feed::StaysOpen(lines(&[streamed("Game0001")])),
        },
    };
    let boards = over(script);
    let streams = GameStreams::new(Arc::clone(&boards.lichess), boards.host.clone());
    streams.follow_boards(vec!["Game0001".into()]).unwrap();
    pass(25).await;
    assert_eq!(
        boards.wire.asked(EXPORT).len(),
        2,
        "positions are not asked for while the feed is away"
    );
    pass(40).await;
    assert_eq!(boards.wire.asked(BOARDS), [0, 5, 7, 11, 19, 34]);
    let said = boards.games_said();
    assert!(
        said.iter().any(
            |update| update["reconnecting"]["id"] == "core-connection-interrupted-reconnecting"
        )
    );
    let last = said.last().unwrap();
    assert!(last.get("reconnecting").is_none() && last.get("ended").is_none());
    assert_eq!(last["games"][0]["lastMove"], "e7e5");

    let players = over(script);
    let streams = GameStreams::new(Arc::clone(&players.lichess), players.host.clone());
    let session = streams.follow_players(vec!["ann".into()]);
    pass(60).await;
    assert_eq!(players.wire.asked(PLAYERS), [0, 5, 7, 11, 19, 34]);
    let said = players.games_said();
    let last = said.last().unwrap();
    assert!(last.get("reconnecting").is_none() && last.get("ended").is_none());
    assert_eq!(last["games"].as_array().unwrap().len(), 1);
    streams.stop(session);
}

fn a_day_of_trouble(path: &str, nth: usize) -> Feed {
    let shown = match path {
        TV => lines(&[featured(AFTER_E4, 180, 180)]),
        GAME => lines(&[described("started"), played(AFTER_E4, "e2e4", 180, 180)]),
        ROUND => (0..64)
            .map(|n| pgn(&format!("Game{n:04}"), "1. e4"))
            .collect(),
        EXPORT => return Feed::Refused(404),
        _ => lines(
            &(0..12)
                .map(|n| streamed(&format!("Game{n:04}")))
                .collect::<Vec<_>>(),
        ),
    };
    match nth % 5 {
        1 => Feed::DropsAfter(2, shown),
        2 => Feed::Unreachable,
        3 => Feed::BusyFor(5),
        4 => Feed::Closes(shown),
        _ => Feed::DropsAfter(3, shown),
    }
}

#[tokio::test(start_paused = true)]
async fn a_feed_left_at_any_moment_asks_and_says_nothing_more() {
    let feeds: [(&str, Watch); 3] = [
        (TV, Watching::tv),
        (GAME, Watching::game),
        (ROUND, Watching::round),
    ];
    for moment in (0..40).map(|n| Duration::from_millis(100 + 700 * n)) {
        for (path, watch) in feeds {
            let watching = watch(over(a_day_of_trouble));
            tokio::time::sleep(moment).await;
            watching.spectator.stop();
            let seen = |watching: &Watching| {
                let frames = watching.sink.frames.lock().unwrap().len();
                let rounds = watching.sink.broadcasts.lock().unwrap().len();
                (
                    watching.wire.asked(path).len(),
                    watching.told(),
                    frames,
                    rounds,
                )
            };
            let left = seen(&watching);
            pass(700).await;
            assert_eq!(seen(&watching), left, "{path} after {moment:?}");
        }
        let watching = over(a_day_of_trouble);
        let streams = GameStreams::new(Arc::clone(&watching.lichess), watching.host.clone());
        let boards = (0..12).map(|n| format!("Game{n:04}")).collect();
        let sessions = [
            streams.follow_boards(boards).unwrap(),
            streams.follow_players(vec!["ann".into()]),
        ];
        tokio::time::sleep(moment).await;
        for session in sessions {
            streams.stop(session);
        }
        let left = (watching.wire.asked("/").len(), watching.games_said().len());
        pass(700).await;
        let after = (watching.wire.asked("/").len(), watching.games_said().len());
        assert_eq!(after, left, "the boards after {moment:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn many_boards_on_a_flapping_link_ask_for_little_and_lose_no_board() {
    let watching = over(|path, _| match path {
        EXPORT => Feed::Closes(lines(
            &(0..12)
                .map(|n| {
                    json!({ "id": format!("Game{n:04}"), "variant": "standard",
                        "status": "started", "moves": "e4" })
                })
                .collect::<Vec<_>>(),
        )),
        _ => Feed::DropsAfter(
            1,
            lines(
                &(0..12)
                    .map(|n| streamed(&format!("Game{n:04}")))
                    .collect::<Vec<_>>(),
            ),
        ),
    });
    let streams = GameStreams::new(Arc::clone(&watching.lichess), watching.host.clone());
    let boards = (0..12).map(|n| format!("Game{n:04}")).collect();
    streams.follow_boards(boards).unwrap();
    pass(600).await;
    let (opened, read) = (
        watching.wire.asked(BOARDS).len(),
        watching.wire.asked(EXPORT).len(),
    );
    assert!(
        opened < 45 && read <= 2 * opened + 1,
        "{opened} and {read} in ten minutes"
    );
    let said = watching.games_said();
    let first = said
        .iter()
        .position(|update| update["games"].as_array().unwrap().len() == 12)
        .expect("all the boards");
    for update in &said[first..] {
        assert_eq!(update["games"].as_array().unwrap().len(), 12);
        assert!(update.get("ended").is_none());
    }
}
