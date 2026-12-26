use super::*;

#[tokio::test]
async fn a_check_that_finds_a_live_game_played_elsewhere_keeps_assistance_locked() {
    let checks = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&checks);
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" => {
            let now_playing = if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                json!([{ "gameId": "Else1234", "fullId": "Else1234abcd", "speed": "bullet",
                    "compat": { "board": false } }])
            } else {
                json!([])
            };
            Reply::Json(200, json!({ "nowPlaying": now_playing }).to_string())
        }
        _ => Reply::Hang,
    })
    .await;
    let (_host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &_host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap(), None);
    assert_eq!(online.assistance(), Assistance::LiveGame);
    assert!(!online.playing(), "it does not open here");
    assert_eq!(online.resume().await.unwrap(), None);
    assert_eq!(online.assistance(), Assistance::Allowed);
    online.close();
}

#[tokio::test]
async fn a_live_game_played_elsewhere_locks_assistance_until_it_finishes() {
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let changes = |host: &Recording| emitted(host, "online:ongoing-changed").len();
    let send = |event: Value| sender.send(format!("{event}\n")).unwrap();

    send(json!({ "type": "gameStart", "game":
        { "gameId": "Corr1234", "speed": "correspondence", "compat": { "board": false } } }));
    until("the correspondence game is listed", || changes(&host) > 0).await;
    assert_ne!(online.assistance(), Assistance::LiveGame);

    send(json!({ "type": "gameStart", "game":
        { "gameId": "Else1234", "speed": "bullet", "compat": { "board": false } } }));
    until("the bullet game is listed", || changes(&host) > 1).await;
    assert_eq!(online.assistance(), Assistance::LiveGame);
    assert!(!online.playing(), "it does not open here");

    send(json!({ "type": "gameFinish", "game": { "gameId": "Else1234" } }));
    until("the finish is seen", || changes(&host) > 2).await;
    assert_ne!(online.assistance(), Assistance::LiveGame);
    online.close();
}

#[tokio::test]
async fn a_game_started_while_a_check_runs_stays_locked_after_it() {
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let (release, gate) = watch::channel(false);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        "/api/account/playing" => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(200, json!({ "nowPlaying": [] }).to_string())),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let checking = online.clone();
    let check = tokio::spawn(async move { checking.resume().await });
    fixture.requested("/api/account/playing", 1).await;
    let start = json!({ "type": "gameStart", "game":
        { "gameId": "Else1234", "speed": "bullet", "compat": { "board": false } } });
    sender.send(format!("{start}\n")).unwrap();
    until("the bullet game locks help", || {
        online.assistance() == Assistance::LiveGame
    })
    .await;
    let _ = release.send(true);
    assert_eq!(check.await.unwrap().expect("the check"), None);
    assert_eq!(online.assistance(), Assistance::LiveGame);
    online.close();
}

#[tokio::test]
async fn a_seeks_game_starting_during_a_check_stays_on_the_board() {
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let (release, gate) = watch::channel(false);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        (_, "/api/stream/event") => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        ("GET", "/api/account/playing") => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(200, json!({ "nowPlaying": [] }).to_string())),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let seeking = online.clone();
    let seek = tokio::spawn(async move { seeking.start(&seek_options(None)).await });
    fixture.requested("/api/board/seek", 1).await;
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let checking = online.clone();
    let check = tokio::spawn(async move { checking.resume().await });
    fixture.requested("/api/account/playing", 1).await;
    let start = json!({ "type": "gameStart", "game": { "gameId": "Seek1234", "speed": "rapid" } });
    sender.send(format!("{start}\n")).unwrap();
    until("the seek's game opens", || online.playing()).await;
    let _ = release.send(true);
    let checked = check.await.unwrap();
    assert!(checked.is_err(), "{checked:?}");
    assert!(online.playing(), "the game stays on the board");
    assert_eq!(online.assistance(), Assistance::LiveGame);
    online.close();
    let _ = seek.await;
}

#[tokio::test]
async fn an_older_check_answering_last_keeps_a_game_a_newer_one_found() {
    let (release, gate) = watch::channel(false);
    let started = Arc::new(AtomicBool::new(false));
    let playing = Arc::clone(&started);
    let mut open = Vec::new();
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (events, stream) = tokio::sync::mpsc::unbounded_channel();
            open.push(events);
            Reply::Stream(stream)
        }
        "/api/account/playing" => {
            let alice = seen.header("Authorization") == Some("Bearer Alice-token");
            let games = if alice && playing.load(Ordering::SeqCst) {
                json!([{ "gameId": "Else1234", "speed": "bullet", "compat": { "board": false } }])
            } else {
                json!([])
            };
            Reply::Json(200, json!({ "nowPlaying": games }).to_string())
        }
        "/api/challenge" => no_challenges(),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let token = || Some("Bob-token".to_string());
    tokens.queue(
        "Bob",
        vec![Script::Gate(gate, token()), Script::Now(token())],
    );
    let online = session(&fixture.base, &host, &store, &tokens);
    let older = tokio::spawn({
        let online = online.clone();
        async move { online.ongoing().await }
    });
    until("the older check has read Alice and waits on Bob", || {
        tokens.calls_for("Bob") == 1
    })
    .await;
    started.store(true, Ordering::SeqCst);
    online.ongoing().await.expect("the newer check");
    assert_eq!(online.assistance(), Assistance::LiveGame);
    let _ = release.send(true);
    let found = older.await.unwrap().expect("the older check");
    assert!(found.is_empty(), "the older check saw no game");
    assert_eq!(online.assistance(), Assistance::LiveGame);
    online.close();
}

#[tokio::test]
async fn recovery_that_stops_at_a_game_keeps_help_locked_for_the_unchecked_accounts() {
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let bob_playing = Arc::new(AtomicBool::new(true));
    let bob = Arc::clone(&bob_playing);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" if seen.header("Authorization") == Some("Bearer Alice-token") => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        "/api/account/playing" if seen.header("Authorization") == Some("Bearer Alice-token") => {
            Reply::Json(
                200,
                json!({ "nowPlaying": [{ "gameId": "Alice123", "speed": "rapid" }] }).to_string(),
            )
        }
        "/api/account/playing" => {
            let games = if bob.load(Ordering::SeqCst) {
                json!([{ "gameId": "Bob12345", "speed": "rapid" }])
            } else {
                json!([])
            };
            Reply::Json(200, json!({ "nowPlaying": games }).to_string())
        }
        "/api/challenge" => no_challenges(),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let resumed = online.resume().await.unwrap();
    assert_eq!(resumed.map(|found| found.id), Some("Alice123".to_string()));
    assert_eq!(
        fixture.to("/api/account/playing").len(),
        1,
        "Bob is unchecked"
    );
    until("Alice's events are followed", || {
        streams.lock().unwrap().is_some()
    })
    .await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let finish = json!({ "type": "gameFinish", "game": { "gameId": "Alice123" } });
    sender.send(format!("{finish}\n")).unwrap();
    until("the board's game ends", || !online.playing()).await;
    assert_ne!(online.assistance(), Assistance::Allowed);
    online.ongoing().await.expect("every account");
    assert_eq!(online.assistance(), Assistance::LiveGame, "Bob's game");
    bob_playing.store(false, Ordering::SeqCst);
    online.ongoing().await.expect("every account");
    assert_eq!(online.assistance(), Assistance::Allowed);
    online.close();
}

#[tokio::test]
async fn keeps_assistance_blocked_after_a_failed_game_stream_and_cancellation_until_the_server_confirms_no_game()
 {
    let playing = Arc::new(Mutex::new(
        json!({ "nowPlaying": [{ "gameId": "AbCd1234" }] }),
    ));
    let shared = Arc::clone(&playing);
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" => Reply::Json(200, shared.lock().unwrap().to_string()),
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);

    assert_eq!(
        online.resume().await.unwrap(),
        Some(Resumed {
            id: "AbCd1234".into(),
            account: "Alice".into()
        })
    );
    until("auth-required", || {
        has_state(&host, "auth-required", "AbCd1234")
    })
    .await;
    assert!(online.playing());
    online.cancel();
    assert!(
        online.playing(),
        "a cancelled session keeps the game protected"
    );

    *playing.lock().unwrap() = json!({ "nowPlaying": [] });
    assert_eq!(online.resume().await.unwrap(), None);
    assert!(!online.playing());
    online.close();
}

#[tokio::test]
async fn retains_live_game_protection_when_the_owning_credentials_or_account_disappear() {
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.resume().await.unwrap();
    until("auth-required", || {
        has_state(&host, "auth-required", "AbCd1234")
    })
    .await;
    online.cancel();
    tokens.set("Alice", Script::Now(None));
    store.accounts.lock().unwrap().clear();
    let before = fixture.requests().len();
    let error = online.resume().await.unwrap_err();
    assert!(error.message.contains("login is unavailable"));
    assert_eq!(fixture.requests().len(), before, "no request was made");
    assert!(online.playing());
    let last = states(&host).pop().unwrap();
    assert_eq!(
        (
            last["phase"].as_str(),
            last["gameId"].as_str(),
            last["account"].as_str()
        ),
        (Some("auth-required"), Some("AbCd1234"), Some("Alice"))
    );
    online.close();
}

#[tokio::test]
async fn a_game_starting_on_the_idle_stream_locks_help_at_once() {
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap().map(|found| found.id), None);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    assert_eq!(online.assistance(), Assistance::Allowed);
    let (release, gate) = watch::channel(false);
    tokens.set("Alice", Script::Fail(gate));
    let before = tokens.calls_for("Alice");
    let sender = streams.lock().unwrap().clone().unwrap();
    sender
        .send(format!(
            "{}\n",
            json!({ "type": "gameStart", "game": { "gameId": "Live1234", "speed": "rapid" } })
        ))
        .unwrap();
    until("the board reads the login", || {
        tokens.calls_for("Alice") > before
    })
    .await;
    assert_eq!(
        online.assistance(),
        Assistance::LiveGame,
        "while the login is read"
    );
    let changes = emitted(&host, "online:ongoing-changed").len();
    release.send(true).unwrap();
    until("the failed read asks for the games in progress", || {
        emitted(&host, "online:ongoing-changed").len() > changes
    })
    .await;
    assert_eq!(
        online.assistance(),
        Assistance::LiveGame,
        "after the read failed"
    );
    online.close();
}

#[tokio::test]
async fn an_account_whose_games_cannot_be_followed_keeps_help_locked() {
    let refused = Reply::Json(401, json!({ "error": "No such token" }).to_string());
    let (fixture, _alice, bob) = two_accounts(Some(refused)).await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap().map(|found| found.id), None);
    online.stay_connected("Alice");
    until("Bob's refused stream locks help", || {
        online.assistance() == Assistance::Unverified
    })
    .await;
    online.ongoing().await.expect("the games in progress");
    until("Bob's games are followed again", || {
        !bob.lock().unwrap().is_empty()
    })
    .await;
    assert_eq!(online.assistance(), Assistance::Allowed);
    online.close();
}

#[tokio::test]
async fn an_invalid_ongoing_answer_keeps_a_game_played_elsewhere() {
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        "/api/account/playing" => Reply::Json(200, json!({}).to_string()),
        "/api/challenge" => no_challenges(),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let start = json!({ "type": "gameStart", "game":
        { "gameId": "Else1234", "speed": "bullet", "compat": { "board": false } } });
    sender.send(format!("{start}\n")).unwrap();
    until("the bullet game locks help", || {
        online.assistance() == Assistance::LiveGame
    })
    .await;
    assert!(online.ongoing().await.is_err(), "the answer is refused");
    assert_eq!(online.assistance(), Assistance::LiveGame);
    online.close();
}

#[tokio::test]
async fn a_recovery_that_finds_a_game_played_elsewhere_never_lends_help() {
    let fixture = serve(|seen| match seen.path() {
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "Bull1234", "speed": "bullet", "compat": { "board": false } }] })
                .to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap().map(|found| found.id), None);
    let reported: Vec<Value> = host
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "online:assistance")
        .map(|(_, payload)| payload.clone())
        .collect();
    assert!(!reported.contains(&json!("allowed")), "{reported:?}");
    assert_eq!(online.assistance(), Assistance::LiveGame);
    online.cancel();
    online.close();
}

#[tokio::test]
async fn a_recovery_that_finds_a_game_never_lends_help() {
    let fixture = serve(|seen| match seen.path() {
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let resumed = online.resume().await.unwrap();
    assert_eq!(resumed.map(|found| found.id), Some("AbCd1234".to_string()));
    let reported: Vec<Value> = host
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "online:assistance")
        .map(|(_, payload)| payload.clone())
        .collect();
    assert!(!reported.contains(&json!("allowed")), "{reported:?}");
    online.cancel();
    online.close();
}

#[tokio::test]
async fn keeps_startup_protection_when_any_account_is_unverified_or_the_response_is_malformed() {
    let phase = Arc::new(AtomicUsize::new(0));
    let switch = Arc::clone(&phase);
    let fixture = serve(move |seen| {
        if seen.path() != "/api/account/playing" {
            return refuse(seen);
        }
        let stage = switch.load(Ordering::SeqCst);
        match (stage, seen.header("Authorization")) {
            (0, Some("Bearer Bob-token")) => {
                Reply::Json(503, json!({ "error": "offline" }).to_string())
            }
            (0, _) => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
            _ => Reply::Json(200, json!({}).to_string()),
        }
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert!(online.resume().await.is_err());
    assert!(online.assistance_blocked());
    phase.store(1, Ordering::SeqCst);
    let error = online.resume().await.unwrap_err();
    assert!(error.message.contains("invalid ongoing-game response"));
    assert!(online.assistance_blocked());
    online.close();
}
