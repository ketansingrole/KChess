use crate::fixtures::{Reply, serve};
use crate::signed_in;

use serde_json::json;

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_games_calls_reach_lichess_until_it_is_left() {
    let mut open = Vec::new();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event" | "/api/board/game/stream/AbCd1234") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel();
            open.push(sender);
            Reply::Stream(stream)
        }
        (_, "/api/account/playing") => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        ("GET", "/api/board/game/AbCd1234/chat") => Reply::Json(
            200,
            json!([{ "user": "Bob", "text": "You too" }]).to_string(),
        ),
        ("GET", "/api/game/AbCd1234/chat") => Reply::Json(200, json!({ "lines": [] }).to_string()),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        ("GET", "/api/challenge") => crate::fixtures::no_challenges(),
        _ => Reply::Hang,
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let resumed = core.call("resumeOnline", vec![]).await.unwrap();
    assert_eq!(resumed["id"], json!("AbCd1234"));

    let game = json!("AbCd1234");
    for (method, args, path) in [
        (
            "playOnline",
            vec![game.clone(), json!("e2e4")],
            "/api/board/game/AbCd1234/move/e2e4",
        ),
        (
            "onlineAction",
            vec![game.clone(), json!("resign")],
            "/api/board/game/AbCd1234/resign",
        ),
        (
            "sendChat",
            vec![game.clone(), json!("player"), json!("Good luck")],
            "/api/board/game/AbCd1234/chat",
        ),
    ] {
        core.call(method, args).await.expect(method);
        let posted = fixture
            .to(path)
            .into_iter()
            .filter(|seen| seen.method == "POST");
        assert_eq!(posted.count(), 1, "{method}");
    }
    let chat = core.call("onlineChat", vec![game.clone()]).await.unwrap();
    assert_eq!(chat[0]["text"], json!("You too"));
    let gone = core
        .call(
            "playCorrespondence",
            vec![
                json!("Alice"),
                json!("Gone1234"),
                json!(START),
                json!(0),
                json!("e2e4"),
            ],
        )
        .await
        .expect_err("a game no longer in progress");
    assert_eq!(gone.message, "This game is no longer in progress.");

    let seek = json!({ "minutes": 10, "increment": 0, "color": "random", "rated": false });
    let refused = core
        .call("startOnline", vec![seek])
        .await
        .expect_err("a second game");
    assert_eq!(
        refused.message,
        "Reconnect to your current game before finding another."
    );
    let refused = core
        .call("watch", vec![json!({ "channel": "best" })])
        .await
        .expect_err("watching while playing");
    assert_eq!(refused.message, "Finish your game before watching another.");
    let before = fixture.requests().len();
    for (method, args) in [
        ("watchPlayersGames", vec![json!(["Bob"])]),
        ("watchGames", vec![json!(["Game0001"])]),
        ("addWatchedGames", vec![json!(1), json!(["Game0002"])]),
        (
            "watchBroadcastTour",
            vec![json!("EUHb3ssn"), json!("grpAAAAA")],
        ),
    ] {
        let refused = core.call(method, args).await.expect_err(method);
        assert_eq!(
            refused.message, "Finish your game before watching another.",
            "{method}"
        );
    }
    assert!(
        fixture.requests()[before..]
            .iter()
            .all(|seen| !seen.path().starts_with("/api/stream/")),
        "no games or broadcast stream opened"
    );
    let last_phase = || {
        profile
            .events()
            .into_iter()
            .rev()
            .find(|(name, _)| name == "online:state")
            .map(|(_, state)| state["phase"].clone())
    };
    assert_ne!(last_phase(), Some(json!("disconnected")));
    core.call("cancelOnline", vec![]).await.unwrap();
    assert_eq!(last_phase(), Some(json!("disconnected")));
    core.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_challenge_lichess_no_longer_has_leaves_the_inbox_on_its_answer() {
    let mut open = Vec::new();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel();
            open.push(sender);
            Reply::Stream(stream)
        }
        ("GET", "/api/account/playing") => {
            Reply::Json(200, json!({ "nowPlaying": [] }).to_string())
        }
        ("GET", "/api/challenge") => Reply::Json(
            200,
            json!({
                "in": [{
                    "id": "AbCd1234",
                    "status": "created",
                    "challenger": { "id": "bob", "name": "Bob", "rating": 1700 },
                    "destUser": { "id": "alice", "name": "Alice", "rating": 1650 },
                    "variant": { "key": "standard", "name": "Standard" },
                    "rated": true,
                    "speed": "rapid",
                    "timeControl": { "type": "clock", "limit": 600, "increment": 5 },
                    "color": "white",
                    "compat": { "board": true },
                }],
                "out": [],
            })
            .to_string(),
        ),
        ("POST", "/api/challenge/AbCd1234/decline") => {
            Reply::Json(404, json!({ "error": "Not found" }).to_string())
        }
        _ => Reply::Hang,
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    core.call("stayConnected", vec![json!("Alice")])
        .await
        .unwrap();
    kchess_core_testkit::waits::until("the inbox lists the challenge", || {
        profile
            .events()
            .iter()
            .any(|(name, payload)| name == "challenge:received" && payload["id"] == "AbCd1234")
    })
    .await;
    let listed = core.call("challenges", vec![]).await.unwrap();
    assert_eq!(listed.as_array().map(Vec::len), Some(1));

    let refused = core
        .call(
            "declineChallenge",
            vec![json!("AbCd1234"), json!("generic")],
        )
        .await
        .expect_err("Lichess no longer has the challenge");

    assert_eq!(refused.message, "That challenge is no longer open.");
    let listed = core.call("challenges", vec![]).await.unwrap();
    assert_eq!(listed, json!([]));
    assert_eq!(fixture.to("/api/challenge/AbCd1234/decline").len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_windows_moving_from_one_position_send_one_move() {
    let (release, held) = tokio::sync::watch::channel(false);
    let mut open = Vec::new();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event" | "/api/board/game/stream/AbCd1234") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel();
            open.push(sender);
            Reply::Stream(stream)
        }
        (_, "/api/account/playing") => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        ("POST", path) if path.starts_with("/api/board/game/AbCd1234/move/") => Reply::Gated(
            held.clone(),
            Box::new(Reply::Json(200, json!({ "ok": true }).to_string())),
        ),
        ("GET", "/api/challenge") => crate::fixtures::no_challenges(),
        _ => Reply::Hang,
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let resumed = core.call("resumeOnline", vec![]).await.unwrap();
    assert_eq!(resumed["id"], json!("AbCd1234"));
    let game = json!("AbCd1234");

    let first = core.call("playOnline", vec![game.clone(), json!("e2e4")]);
    let second = async {
        fixture
            .requested("/api/board/game/AbCd1234/move/e2e4", 1)
            .await;
        let second = core
            .call("playOnline", vec![game.clone(), json!("d2d4")])
            .await;
        release.send(true).expect("released");
        second
    };
    let (first, second) = tokio::join!(first, second);

    first.expect("the first move is sent");
    let second = second.expect_err("a second move from the same position");
    assert_eq!(second.message, "A move is already being sent.");
    let moves: Vec<_> = fixture
        .requests()
        .into_iter()
        .filter(|seen| seen.method == "POST" && seen.path().contains("/move/"))
        .map(|seen| seen.path().to_string())
        .collect();
    assert_eq!(moves, ["/api/board/game/AbCd1234/move/e2e4"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_move_whose_answer_is_lost_is_not_sent_again() {
    let mut open = Vec::new();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event" | "/api/board/game/stream/AbCd1234") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel();
            open.push(sender);
            Reply::Stream(stream)
        }
        (_, "/api/account/playing") => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        ("POST", "/api/board/game/AbCd1234/move/e2e4") => {
            Reply::Script(vec![kchess_testkit::loopback::Step::Close])
        }
        ("GET", "/api/challenge") => crate::fixtures::no_challenges(),
        _ => Reply::Hang,
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let resumed = core.call("resumeOnline", vec![]).await.unwrap();
    assert_eq!(resumed["id"], json!("AbCd1234"));

    core.call("playOnline", vec![json!("AbCd1234"), json!("e2e4")])
        .await
        .expect_err("the answer was lost");
    let game = core.call("watchOnlineGame", vec![]).await.unwrap();
    assert_eq!(game["value"]["phase"], json!("disconnected"));
    assert_eq!(game["value"]["id"], json!("AbCd1234"));
    let looked = fixture.to("/api/account/playing").len();
    core.call("resumeOnline", vec![]).await.unwrap();
    assert!(
        fixture.to("/api/account/playing").len() > looked,
        "reconnecting after a lost move asks Lichess what happened"
    );
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;

    let sent = fixture
        .to("/api/board/game/AbCd1234/move/e2e4")
        .into_iter()
        .filter(|seen| seen.method == "POST")
        .count();
    assert_eq!(sent, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_move_made_on_a_board_lichess_has_moved_past_is_refused() {
    let games = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let streams = games.clone();
    let mut open = Vec::new();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel();
            open.push(sender);
            Reply::Stream(stream)
        }
        ("GET", "/api/board/game/stream/AbCd1234") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel::<String>();
            streams.lock().unwrap().push(sender);
            Reply::Stream(stream)
        }
        (_, "/api/account/playing") => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        ("POST", "/api/board/game/AbCd1234/move/a2a5") => {
            Reply::Json(400, json!({"error":"Illegal move"}).to_string())
        }
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        ("GET", "/api/challenge") => crate::fixtures::no_challenges(),
        _ => Reply::Hang,
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    core.call("resumeOnline", vec![]).await.unwrap();
    let full = json!({
        "type": "gameFull",
        "id": "AbCd1234",
        "rated": false,
        "variant": { "key": "standard", "name": "Standard" },
        "speed": "rapid",
        "white": { "id": "alice", "name": "Alice", "rating": 1500 },
        "black": { "id": "bob", "name": "Bob", "rating": 1500 },
        "initialFen": "startpos",
        "clock": { "initial": 600000, "increment": 0 },
        "state": { "type": "gameState", "moves": "e2e4 e7e5", "wtime": 600000,
                   "btime": 600000, "winc": 0, "binc": 0, "status": "started" },
    });
    let sent_full = async {
        loop {
            if let Some(stream) = games.lock().unwrap().first() {
                stream.send(format!("{full}\n")).unwrap();
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), sent_full)
        .await
        .expect("the game stream opens");
    let arrived = async {
        while !profile
            .events()
            .iter()
            .any(|(_, payload)| payload.to_string().contains("e7e5"))
        {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), arrived)
        .await
        .expect("the game's moves reach the core");

    let game = json!("AbCd1234");
    let stale = core
        .call("playOnline", vec![game.clone(), json!("d2d4"), json!(0)])
        .await
        .expect_err("a move from the starting position");
    assert_eq!(
        stale.message,
        "The game has moved on. Open it to see where it stands."
    );
    let refused = core
        .call("playOnline", vec![game.clone(), json!("a2a5"), json!(2)])
        .await
        .expect_err("the provider refused the move");
    assert_eq!(refused.kind, Some(kchess_contracts::ErrorKind::Refused));
    core.call("playOnline", vec![game.clone(), json!("g1f3"), json!(2)])
        .await
        .expect("a move from the position Lichess has");
    for args in [
        vec![game.clone(), json!("d2d4"), json!(2)],
        vec![game.clone(), json!("b1c3")],
    ] {
        let blocked = core
            .call("playOnline", args)
            .await
            .expect_err("the stream still shows the same position");
        assert_eq!(blocked.message, "A move is already being sent.");
    }
    assert_eq!(fixture.to("/api/board/game/AbCd1234/move/d2d4").len(), 0);
    let update = |moves: &str| {
        let state = json!({"type":"gameState","moves":moves,"status":"started","wtime":590000,"btime":590000});
        games.lock().unwrap()[0]
            .send(format!(
                "{state}
"
            ))
            .unwrap();
    };
    update("e2e4 e7e5");
    let reported = async |marker: &str| {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !profile
                .events()
                .iter()
                .any(|(_, payload)| payload.to_string().contains(marker))
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap()
    };
    reported("590000").await;
    core.call("playOnline", vec![game.clone(), json!("b1c3")])
        .await
        .expect_err("a clock change cannot unlock a move");
    update("e2e4 e7e5 g1f3 b8c6");
    reported("b8c6").await;
    core.call("playOnline", vec![game.clone(), json!("b1c3")])
        .await
        .expect("an older client can play from a new position");
    update("d2d4 d7d5 g1f3 g8f6");
    reported("g8f6").await;
    core.call("playOnline", vec![game, json!("c2c4"), json!(4)])
        .await
        .expect("the replacement line has the same ply but a different position");
    let moves: Vec<_> = fixture
        .requests()
        .into_iter()
        .filter(|seen| seen.method == "POST" && seen.path().contains("/move/"))
        .map(|seen| seen.path().to_string())
        .collect();
    assert_eq!(
        moves,
        [
            "/api/board/game/AbCd1234/move/a2a5",
            "/api/board/game/AbCd1234/move/g1f3",
            "/api/board/game/AbCd1234/move/b1c3",
            "/api/board/game/AbCd1234/move/c2c4"
        ]
    );
}

fn paths(fixture: &crate::fixtures::Fixture) -> Vec<String> {
    let seen = fixture.requests();
    seen.iter().map(|seen| seen.path().to_string()).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_window_reading_the_online_state_asks_lichess_nothing() {
    let mut open = Vec::new();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel();
            open.push(sender);
            Reply::Stream(stream)
        }
        (_, "/api/account/playing") => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        (_, "/api/challenge") => Reply::Json(200, json!({ "in": [], "out": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let cold = core.call("watchOnline", vec![]).await.unwrap();
    assert_eq!(cold, json!({ "revision": 0, "value": null }));
    assert!(fixture.requests().is_empty());

    core.call("resumeOnline", vec![]).await.unwrap();
    fixture.requested("/api/stream/event", 1).await;
    let asked = paths(&fixture);
    assert_eq!(
        asked,
        ["/api/account/playing", "/api/stream/event"],
        "resuming asks for the game, then opens the lobby"
    );
    let watched = core.call("watchOnline", vec![]).await.unwrap();
    let again = core.call("watchOnline", vec![]).await.unwrap();
    assert_eq!(watched, again);
    assert_eq!(paths(&fixture), asked);
    let last = profile
        .events()
        .into_iter()
        .rev()
        .find(|(name, _)| name == "online:revised")
        .map(|(_, revised)| revised)
        .expect("each state is numbered");
    assert_eq!(watched, last);
    assert!(watched["revision"].as_u64().unwrap() > 0);
    assert_eq!(watched["value"]["phase"], json!("idle"));
    core.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_game_left_says_nothing_more_from_its_old_stream() {
    let games = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let streams = games.clone();
    let mut open = Vec::new();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel();
            open.push(sender);
            Reply::Stream(stream)
        }
        ("GET", "/api/board/game/stream/AbCd1234") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel::<String>();
            streams.lock().unwrap().push(sender);
            Reply::Stream(stream)
        }
        (_, "/api/account/playing") => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        ("GET", "/api/challenge") => crate::fixtures::no_challenges(),
        _ => Reply::Hang,
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    core.call("resumeOnline", vec![]).await.unwrap();
    let opened = async {
        loop {
            if let Some(stream) = games.lock().unwrap().first().cloned() {
                return stream;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    let stream = tokio::time::timeout(std::time::Duration::from_secs(5), opened)
        .await
        .expect("the game stream opens");
    let spoken = json!({ "type": "gameState", "moves": "", "wtime": 1, "btime": 1,
                         "winc": 0, "binc": 0, "status": "started" });
    stream.send(format!("{spoken}\n")).unwrap();
    let heard = async {
        while !profile
            .events()
            .iter()
            .any(|(name, _)| name == "online:event")
        {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), heard)
        .await
        .expect("the stream speaks while the game is open");

    core.call("cancelOnline", vec![]).await.unwrap();
    let before = profile.events().len();
    let late = json!({ "type": "gameState", "moves": "e2e4", "wtime": 1, "btime": 1,
                       "winc": 0, "binc": 0, "status": "started" });
    stream.send(format!("{late}\n")).ok();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let after: Vec<String> = profile.events()[before..]
        .iter()
        .map(|(name, _)| name.clone())
        .filter(|name| name.starts_with("online:"))
        .collect();
    assert!(
        !after.contains(&"online:event".to_string()),
        "a left game's stream still spoke: {after:?}"
    );
    core.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_game_stops_the_analysis_running_and_refuses_another() {
    use crate::support::{copy_log, engine_copy, received, save_engine_path, wait_until};
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let senders = events.clone();
    let mut games = Vec::new();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel::<String>();
            senders.lock().unwrap().push(sender);
            Reply::Stream(stream)
        }
        ("GET", "/api/board/game/stream/AbCd1234") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel();
            games.push(sender);
            Reply::Stream(stream)
        }
        (_, "/api/account/playing") => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        (_, "/api/challenge") => Reply::Json(200, json!({ "in": [], "out": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let dir = tempfile::tempdir().unwrap();
    let engine = engine_copy(dir.path(), "stall");
    save_engine_path(core, &engine);
    core.call("resumeOnline", vec![]).await.unwrap();
    let request = json!({ "fen": START, "lines": 1, "infinite": true, "clientId": 7 });
    core.call("startAnalysis", vec![request.clone()])
        .await
        .expect("analysis starts while no game is live");
    let log = copy_log(&engine);
    let wait = std::time::Duration::from_secs(30);
    wait_until(wait, "the engine to search", || {
        received(&log)
            .iter()
            .any(|line| line.starts_with("go"))
            .then_some(())
    })
    .await;

    wait_until(wait, "an evaluation before play", || {
        profile
            .events()
            .iter()
            .any(|(name, update)| {
                name == "engine:analysis"
                    && update["lines"]
                        .as_array()
                        .is_some_and(|lines| !lines.is_empty())
            })
            .then_some(())
    })
    .await;

    let archive = dir.path().join("games.pgn.7z");
    std::fs::write(
        &archive,
        include_bytes!("../../../kchess-core-gamedb/src/gamedb/fixtures/many.7z"),
    )
    .unwrap();
    let importing = core.call("gameDbImport", vec![json!(archive)]);
    let restrict = async {
        let started = json!({ "type": "gameStart", "game": {
        "gameId": "AbCd1234", "fullId": "AbCd1234wxyz", "speed": "rapid", "color": "white",
        "rated": false, "compat": { "board": true },
        "opponent": { "id": "bob", "username": "Bob" } } });
        wait_until(wait, "the event stream", || {
            events.lock().unwrap().first().cloned()
        })
        .await
        .send(format!("{started}\n"))
        .unwrap();
        wait_until(wait, "the engine to stop", || {
            received(&log)
                .iter()
                .any(|line| line == "stop")
                .then_some(())
        })
        .await;
        let refused = core
            .call("startAnalysis", vec![request])
            .await
            .expect_err("analysis during a live game");
        assert_eq!(
            refused.message,
            "Analysis is unavailable during a live Lichess game."
        );
    };
    let (imported, ()) = tokio::join!(importing, restrict);
    assert_eq!(imported.unwrap()["added"], 120);
    wait_until(wait, "the interrupted analysis", || {
        profile
            .events()
            .iter()
            .any(|(name, update)| name == "engine:analysis" && update["done"] == true)
            .then_some(())
    })
    .await;
    let events = profile.events();
    let restricted = events
        .iter()
        .position(|(name, value)| name == "online:assistance" && value == "liveGame")
        .unwrap();
    for (name, update) in &events[restricted..] {
        if name == "engine:analysis" {
            assert_eq!(update["done"], true);
            assert_eq!(update["reason"], "interrupted");
            assert_eq!(update["lines"], json!([]));
        }
    }
    core.close().await;
}

fn observed_by_a_window(events: &[(String, serde_json::Value)]) -> serde_json::Value {
    use kchess_domain::online_game::connection::OnlineConnection;
    use kchess_domain::online_game::model::{Ctx, Model};
    use kchess_domain::online_game::server::ServerEvent;
    let ctx = Ctx {
        now: 0.0,
        active_account: "Alice".into(),
        chat_enabled: false,
    };
    let mut model = Model::idle();
    for (name, payload) in events {
        match name.as_str() {
            "online:event" => {
                let event: ServerEvent = serde_json::from_value(payload.clone()).unwrap();
                model.event(&event, &ctx);
            }
            "online:state" => {
                let report: OnlineConnection = serde_json::from_value(payload.clone()).unwrap();
                model.connection(&report, &ctx);
            }
            _ => {}
        }
    }
    played(&serde_json::to_value(model.facts(0.0)).unwrap())
}

fn played(facts: &serde_json::Value) -> serde_json::Value {
    let told = [
        "phase",
        "id",
        "shown",
        "account",
        "setup",
        "moves",
        "color",
        "opponent",
        "opponentId",
        "result",
        "rated",
        "status",
        "drawOffer",
        "lastGame",
    ];
    told.into_iter()
        .map(|fact| (fact.to_string(), facts[fact].clone()))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_core_follows_the_game_as_a_window_reading_the_same_stream_does() {
    let games = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let streams = games.clone();
    let mut open = Vec::new();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel();
            open.push(sender);
            Reply::Stream(stream)
        }
        ("GET", "/api/board/game/stream/AbCd1234") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel::<String>();
            streams.lock().unwrap().push(sender);
            Reply::Stream(stream)
        }
        (_, "/api/account/playing") => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        ("GET", "/api/challenge") => crate::fixtures::no_challenges(),
        _ => Reply::Hang,
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let before = core.call("watchOnlineGame", vec![]).await.unwrap();
    assert_eq!(before["revision"], json!(0));
    assert_eq!(before["value"]["phase"], json!("idle"));
    core.call("resumeOnline", vec![]).await.unwrap();
    let full = json!({
        "type": "gameFull",
        "id": "AbCd1234",
        "rated": true,
        "variant": { "key": "standard", "name": "Standard" },
        "speed": "rapid",
        "white": { "id": "alice", "name": "Alice", "rating": 1500 },
        "black": { "id": "bob", "name": "Bob", "rating": 1500 },
        "initialFen": "startpos",
        "clock": { "initial": 600000, "increment": 0 },
        "state": { "type": "gameState", "moves": "e2e4 e7e5", "wtime": 600000,
                   "btime": 600000, "winc": 0, "binc": 0, "status": "started" },
    });
    let ended = json!({
        "type": "gameState", "moves": "e2e4 e7e5 g1f3", "wtime": 590000, "btime": 600000,
        "winc": 0, "binc": 0, "status": "resign", "winner": "white",
    });
    let stream = async {
        loop {
            if let Some(stream) = games.lock().unwrap().first() {
                return stream.clone();
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    let stream = tokio::time::timeout(std::time::Duration::from_secs(5), stream)
        .await
        .expect("the game stream opens");
    let followed = |moves: usize, phase: &'static str| async move {
        loop {
            let game = core.call("watchOnlineGame", vec![]).await.unwrap();
            if game["value"]["moves"].as_array().map(Vec::len) == Some(moves)
                && game["value"]["phase"] == json!(phase)
            {
                return game;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    stream.send(format!("{full}\n")).unwrap();
    let playing = tokio::time::timeout(std::time::Duration::from_secs(5), followed(2, "playing"))
        .await
        .expect("the core follows the game");
    assert_eq!(playing["value"]["id"], json!("AbCd1234"));
    assert_eq!(playing["value"]["color"], json!("white"));
    assert_eq!(playing["value"]["rated"], json!(true));
    assert_eq!(
        played(&playing["value"]),
        observed_by_a_window(&profile.events())
    );

    core.call("onlineAction", vec![json!("AbCd1234"), json!("offerDraw")])
        .await
        .unwrap();
    let offered = core.call("watchOnlineGame", vec![]).await.unwrap();
    assert_ne!(
        offered["value"]["drawOffer"], playing["value"]["drawOffer"],
        "an offer made by one window is known to all"
    );

    stream.send(format!("{ended}\n")).unwrap();
    let finished = tokio::time::timeout(std::time::Duration::from_secs(5), followed(3, "finished"))
        .await
        .expect("the core follows the game to its end");
    assert!(finished["revision"].as_u64() > playing["revision"].as_u64());
    assert_eq!(
        played(&finished["value"]),
        observed_by_a_window(&profile.events())
    );
    let last = profile
        .events()
        .into_iter()
        .rev()
        .find(|(name, _)| name == "online-game:revised")
        .map(|(_, revised)| revised)
        .expect("each change is numbered");
    assert_eq!(last, finished);
    core.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_client_joining_a_live_game_starts_no_recovery_of_its_own() {
    let games = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let streams_opened = games.clone();
    let mut open = Vec::new();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel();
            open.push(sender);
            Reply::Stream(stream)
        }
        ("GET", "/api/board/game/stream/AbCd1234") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel::<String>();
            streams_opened.lock().unwrap().push(sender);
            Reply::Stream(stream)
        }
        (_, "/api/account/playing") => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        (_, "/api/challenge") => Reply::Json(200, json!({ "in": [], "out": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let first = core.call("resumeOnline", vec![]).await.unwrap();
    assert_eq!(first["id"], json!("AbCd1234"));
    let checks = || {
        profile
            .events()
            .into_iter()
            .filter(|(name, state)| name == "online:state" && state["phase"] == json!("checking"))
            .count()
    };
    let streams = || fixture.to("/api/board/game/stream/AbCd1234").len();
    let attaching = || {
        profile.events().into_iter().any(|(name, state)| {
            name == "online:state"
                && state["lane"] == json!("game")
                && state["gameId"] == json!("AbCd1234")
                && state["phase"] == json!("connecting")
        })
    };
    let settled = std::time::Instant::now();
    while streams() == 0 || fixture.to("/api/challenge").is_empty() || !attaching() {
        assert!(
            settled.elapsed() < std::time::Duration::from_secs(20),
            "the game streams"
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let full = json!({
        "type": "gameFull", "id": "AbCd1234", "rated": true,
        "variant": { "key": "standard", "name": "Standard" }, "speed": "rapid",
        "white": { "id": "alice", "name": "Alice", "rating": 1500 },
        "black": { "id": "bob", "name": "Bob", "rating": 1500 },
        "initialFen": "startpos", "clock": { "initial": 600000, "increment": 0 },
        "state": { "type": "gameState", "moves": "e2e4", "wtime": 600000, "btime": 600000,
                   "winc": 0, "binc": 0, "status": "started" },
    });
    let moved = json!({
        "type": "gameState", "moves": "e2e4 e7e5", "wtime": 600000, "btime": 598000,
        "winc": 0, "binc": 0, "status": "started",
    });
    let stream = games
        .lock()
        .unwrap()
        .last()
        .cloned()
        .expect("the game's stream");
    stream.send(format!("{full}\n")).unwrap();
    stream.send(format!("{moved}\n")).unwrap();
    let sent = |kind: &'static str| {
        let profile = &profile;
        move || {
            profile
                .events()
                .into_iter()
                .filter(|(name, event)| name == "online:event" && event["type"] == json!(kind))
                .count()
        }
    };
    let (fulls, states) = (sent("gameFull"), sent("gameState"));
    let settled = std::time::Instant::now();
    while fulls() == 0 || states() == 0 {
        assert!(
            settled.elapsed() < std::time::Duration::from_secs(20),
            "the game is read"
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let (fulls_before, states_before) = (fulls(), states());
    let looked = || fixture.to("/api/account/playing").len();
    let (checked, asked) = (checks(), looked());
    let reported = profile.events().len();

    let joined = core.call("resumeOnline", vec![]).await.unwrap();
    assert_eq!(joined, first);
    assert_eq!(
        fulls(),
        fulls_before + 1,
        "the joining client is told the game"
    );
    assert_eq!(states(), states_before, "told once, as it stands");
    let replayed = profile
        .events()
        .into_iter()
        .rev()
        .find(|(name, _)| name == "online:event")
        .map(|(_, event)| event["state"]["moves"].clone());
    assert_eq!(replayed, Some(json!("e2e4 e7e5")));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(checks(), checked, "{:?}", &profile.events()[reported..]);
    assert_eq!(
        looked(),
        asked,
        "Lichess is not asked for games in progress again"
    );

    core.call("cancelOnline", vec![]).await.unwrap();
    core.call("resumeOnline", vec![]).await.unwrap();
    assert!(checks() > checked, "a game left is looked for again");
    core.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_move_that_never_arrived_can_be_made_again_once_the_game_reconnects() {
    let games = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let streams = games.clone();
    let mut open = Vec::new();
    let mut posts = 0;
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel();
            open.push(sender);
            Reply::Stream(stream)
        }
        ("GET", "/api/board/game/stream/AbCd1234") => {
            let (sender, stream) = tokio::sync::mpsc::unbounded_channel::<String>();
            let full = json!({
                "type": "gameFull", "id": "AbCd1234", "rated": false,
                "variant": { "key": "standard", "name": "Standard" }, "speed": "rapid",
                "white": { "id": "alice", "name": "Alice", "rating": 1500 },
                "black": { "id": "bob", "name": "Bob", "rating": 1500 },
                "initialFen": "startpos",
                "clock": { "initial": 600000, "increment": 0 },
                "state": { "type": "gameState", "moves": "e2e4 e7e5", "wtime": 600000,
                           "btime": 600000, "winc": 0, "binc": 0, "status": "started" },
            });
            sender.send(format!("{full}\n")).unwrap();
            streams.lock().unwrap().push(sender);
            Reply::Stream(stream)
        }
        (_, "/api/account/playing") => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        ("POST", "/api/board/game/AbCd1234/move/g1f3") => {
            posts += 1;
            if posts == 1 {
                Reply::Script(vec![kchess_testkit::loopback::Step::Close])
            } else {
                Reply::Json(200, json!({ "ok": true }).to_string())
            }
        }
        _ => Reply::Hang,
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    core.call("resumeOnline", vec![]).await.unwrap();
    let phase = async |wanted: &str| {
        tokio::time::timeout(std::time::Duration::from_secs(20), async {
            loop {
                let game = core.call("watchOnlineGame", vec![]).await.unwrap();
                if game["value"]["phase"] == json!(wanted) {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("never {wanted}"));
    };
    phase("playing").await;
    let play = || {
        core.call(
            "playOnline",
            vec![json!("AbCd1234"), json!("g1f3"), json!(2)],
        )
    };
    play().await.expect_err("the connection dropped");
    phase("disconnected").await;
    play()
        .await
        .expect_err("nothing says yet whether the move arrived");
    games.lock().unwrap().remove(0);
    fixture
        .requested("/api/board/game/stream/AbCd1234", 2)
        .await;
    phase("playing").await;
    play()
        .await
        .expect("Lichess says the move never arrived, so it can be made again");
    let sent = fixture
        .to("/api/board/game/AbCd1234/move/g1f3")
        .into_iter()
        .filter(|seen| seen.method == "POST")
        .count();
    assert_eq!(sent, 2);
    core.close().await;
}
