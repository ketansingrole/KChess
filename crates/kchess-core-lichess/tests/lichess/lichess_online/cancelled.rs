use super::*;

#[tokio::test]
async fn aborts_an_outstanding_challenge_and_sends_no_more_once_cancelled() {
    let (gate_tx, gate) = watch::channel(false);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(
                200,
                json!({ "id": "AbCd1234", "url": "https://lichess.org/AbCd1234" }).to_string(),
            )),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let starting = online.clone();
    let result = tokio::spawn(async move { starting.start(&seek_options(Some("Bob"))).await });
    fixture.requested("/api/challenge/Bob", 1).await;
    online.cancel();

    let _ = gate_tx.send(true);
    let outcome = result.await.unwrap();
    assert!(outcome.as_ref().is_err_and(|cause| cause.aborted));
    fixture.requested("/api/challenge/AbCd1234/cancel", 1).await;
    assert_eq!(fixture.to("/api/challenge/Bob").len(), 1);
    assert_eq!(fixture.to("/api/challenge/AbCd1234/cancel").len(), 1);
    online.cancel();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fixture.to("/api/challenge/Bob").len(), 1);
    assert_eq!(fixture.to("/api/challenge/AbCd1234/cancel").len(), 1);
    online.close();
}

#[tokio::test]
async fn a_challenge_whose_start_is_dropped_is_withdrawn() {
    let (gate_tx, gate) = watch::channel(false);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(
                200,
                json!({ "id": "AbCd1234", "url": "https://lichess.org/AbCd1234" }).to_string(),
            )),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let starting = online.clone();
    let result = tokio::spawn(async move { starting.start(&seek_options(Some("Bob"))).await });
    fixture.requested("/api/challenge/Bob", 1).await;
    result.abort();
    assert!(result.await.is_err_and(|joined| joined.is_cancelled()));
    let _ = gate_tx.send(true);
    fixture.requested("/api/challenge/AbCd1234/cancel", 1).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fixture.to("/api/challenge/AbCd1234/cancel").len(), 1);
    online.close();
}

#[tokio::test]
async fn a_refused_start_leaves_the_pending_challenge_running() {
    let (gate_tx, gate) = watch::channel(false);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(
                200,
                json!({ "id": "AbCd1234", "url": "https://lichess.org/AbCd1234" }).to_string(),
            )),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (_host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &_host, &store, &tokens);
    let starting = online.clone();
    let result = tokio::spawn(async move { starting.start(&seek_options(Some("Bob"))).await });
    fixture.requested("/api/challenge/Bob", 1).await;
    let mut bullet = seek_options(Some("Carol"));
    bullet.minutes = 1;
    let refused = online.start(&bullet).await;
    assert!(refused.is_err_and(|cause| !cause.aborted));
    let _ = gate_tx.send(true);
    assert!(
        result.await.unwrap().is_ok(),
        "the first challenge was not aborted"
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(fixture.to("/api/challenge/AbCd1234/cancel").is_empty());
    online.close();
}

#[tokio::test]
async fn rejects_an_attachment_whose_credentials_arrive_after_cancel_close_or_logout() {
    for action in ["cancel", "close", "logout"] {
        let fixture = serve(|_| Reply::Hang).await;
        let (host, store, tokens) = rig(&[("Alice", true)]);
        let (token_tx, token) = watch::channel(false);
        tokens.set("Alice", Script::Gate(token, Some("Alice-token".into())));
        let online = session(&fixture.base, &host, &store, &tokens);
        let attaching = online.clone();
        let pending = tokio::spawn(async move { attaching.attach("Alice", "AbCd1234").await });
        until("credentials requested", || tokens.calls_for("Alice") >= 1).await;
        match action {
            "cancel" => online.cancel(),
            "close" => online.close(),
            _ => online.logout(Some(&["Alice".to_string()])),
        }
        let _ = token_tx.send(true);
        let outcome = pending.await.unwrap();
        assert!(outcome.is_err_and(|cause| cause.aborted), "{action}");
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(
            fixture.to("/api/board/game/stream/AbCd1234").is_empty(),
            "{action}"
        );
        assert!(!online.playing(), "{action}");
        online.close();
    }
}

#[tokio::test]
async fn prevents_streams_and_challenges_when_cancelled_before_credentials_arrive() {
    let fixture = serve(|_| Reply::Json(200, json!({ "ok": true }).to_string())).await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let (login_tx, login) = watch::channel(false);
    tokens.set("Alice", Script::Gate(login, Some("Alice-token".into())));
    let online = session(&fixture.base, &host, &store, &tokens);
    let starting = online.clone();
    let result = tokio::spawn(async move { starting.start(&seek_options(Some("Bob"))).await });
    until("credentials requested", || tokens.calls_for("Alice") >= 1).await;
    online.cancel();
    let _ = login_tx.send(true);
    let outcome = result.await.unwrap();
    assert!(outcome.is_err_and(|cause| cause.aborted));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        fixture.requests().is_empty(),
        "nothing was opened or posted"
    );
    online.close();
}

#[tokio::test]
async fn reopens_the_idle_event_stream_after_it_ended_on_its_own() {
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => Reply::Hang,
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    tokens.queue(
        "Alice",
        vec![Script::Now(None), Script::Now(Some("Alice-token".into()))],
    );
    let online = session(&fixture.base, &host, &store, &tokens);
    online.stay_connected("Alice");
    until("auth-required", || {
        emitted(&host, "online:lobby")
            .iter()
            .any(|state| state["phase"] == "auth-required")
    })
    .await;

    online.stay_connected("Alice");
    fixture.requested("/api/stream/event", 1).await;
    assert_eq!(tokens.calls_for("Alice"), 2);
    online.close();
}

#[tokio::test]
async fn a_quiet_event_stream_that_kept_alive_reconnects_after_every_drop() {
    const CONNECTIONS: usize = 10;
    let (senders, mut connections): (Vec<_>, VecDeque<_>) = (0..CONNECTIONS)
        .map(|_| tokio::sync::mpsc::unbounded_channel::<String>())
        .unzip();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => connections.pop_front().map_or(Reply::Hang, Reply::Stream),
        _ => refuse(seen),
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let backoff = Backoff {
        first: Duration::from_millis(1),
        most: Duration::from_millis(5),
    };
    let online = session_with(&fixture.base, &host, &store, &tokens, backoff);
    online.stay_connected("Alice");
    for (connection, keep_alive) in senders.into_iter().enumerate() {
        fixture.requested("/api/stream/event", connection + 1).await;
        keep_alive
            .send("\n".to_string())
            .expect("the stream is open");

        drop(keep_alive);
    }
    fixture
        .requested("/api/stream/event", CONNECTIONS + 1)
        .await;
    let lobby = emitted(&host, "online:lobby");
    assert!(
        lobby.iter().all(|state| state["phase"] != "disconnected"),
        "the stream gave up: {lobby:?}"
    );
    online.close();
}

#[tokio::test]
async fn keeps_the_idle_event_stream_open_for_challenges_and_closes_it_on_request() {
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
    let call = fixture.to("/api/stream/event").remove(0);
    assert_eq!(call.header("Authorization"), Some("Bearer Alice-token"));
    let sender = streams.lock().unwrap().clone().unwrap();
    online.stay_connected("");

    until("the client to close the stream", || {
        let _ = sender.send("\n".into());
        sender.is_closed()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fixture.to("/api/stream/event").len(), 1, "no reconnect");
    online.close();
}
