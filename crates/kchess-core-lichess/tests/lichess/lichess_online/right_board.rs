use super::*;

async fn playing(
    extra: impl Fn(&Request) -> Option<Reply> + Send + 'static,
) -> (Arc<Recording>, fixtures::Fixture, OnlineSession) {
    let mut open = Vec::new();
    let fixture = serve(move |seen| {
        if let Some(reply) = extra(seen) {
            return reply;
        }
        match seen.path() {
            "/api/stream/event" => {
                let (events, stream) = tokio::sync::mpsc::unbounded_channel();
                open.push(events);
                Reply::Stream(stream)
            }
            "/api/account/playing" => Reply::Json(
                200,
                json!({
                    "nowPlaying": [
                        { "gameId": "Corr1234", "speed": "correspondence" },
                        { "gameId": "AbCd1234", "speed": "rapid" }
                    ]
                })
                .to_string(),
            ),
            _ => Reply::Hang,
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let tokens = Arc::new(ScriptedTokens::default());
    let online = session(&fixture.base, &host, &store, &tokens);
    let resumed = online.resume().await.unwrap();
    crate::support::wire::assert_wire("resumeOnline.live", &resumed);
    assert_eq!(
        resumed,
        Some(Resumed {
            id: "AbCd1234".into(),
            account: "Alice".into()
        })
    );
    assert!(online.playing());
    (host, fixture, online)
}

async fn recovering_from_a_protected_game(
    accounts: &[(&str, bool)],
    second: fn(&str) -> Reply,
) -> (
    Arc<Recording>,
    fixtures::Fixture,
    OnlineSession,
    CoreResult<Option<Resumed>>,
) {
    let again = Arc::new(AtomicBool::new(false));
    let answering = Arc::clone(&again);
    let fixture = serve(move |seen| {
        let account = seen
            .header("Authorization")
            .and_then(|value| value.strip_prefix("Bearer "))
            .and_then(|token| token.strip_suffix("-token"))
            .unwrap_or_default()
            .to_string();
        match seen.path() {
            "/api/account/playing" if answering.load(Ordering::SeqCst) => second(&account),
            "/api/account/playing" if account == "Alice" => Reply::Json(
                200,
                json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
            ),
            "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
            _ => Reply::Hang,
        }
    })
    .await;
    let (host, store, tokens) = rig(accounts);
    let online = session(&fixture.base, &host, &store, &tokens);
    let first = online.resume().await.unwrap();
    assert_eq!(first.map(|found| found.account), Some("Alice".to_string()));
    online.cancel();
    assert!(online.playing(), "the left game stays protected");
    again.store(true, Ordering::SeqCst);
    let second = online.resume().await;
    (host, fixture, online, second)
}

#[tokio::test]
async fn a_challenge_accepted_as_another_game_took_the_board_leaves_it_there() {
    let (gate, gated) = watch::channel(false);
    let streams: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> =
        Arc::new(Mutex::new(None));
    let slot = Arc::clone(&streams);
    let fixture = serve(move |seen| match seen.path() {
        "/api/challenge/Chal1234/accept" => Reply::Json(200, json!({ "ok": true }).to_string()),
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
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let token = || Some("Bob-token".to_string());
    tokens.queue(
        "Bob",
        vec![
            Script::Now(token()),
            Script::Gate(gated, token()),
            Script::Now(token()),
        ],
    );
    let online = session(&fixture.base, &host, &store, &tokens);
    let accepting = tokio::spawn({
        let online = online.clone();
        async move {
            online
                .accept_challenge(&incoming(json!({ "account": "Bob" })))
                .await
        }
    });
    until("the accepted game waits on its login", || {
        tokens.calls_for("Bob") == 2
    })
    .await;
    assert_eq!(fixture.to("/api/challenge/Chal1234/accept").len(), 1);
    let resumed = online.resume().await.unwrap();
    assert_eq!(resumed.map(|found| found.id), Some("Alice123".to_string()));
    gate.send(true).unwrap();
    let accepted = accepting.await.unwrap();
    assert!(accepted.is_err(), "the board was taken");
    assert_eq!(
        fixture.to("/api/board/game/stream/Chal1234").len(),
        0,
        "Bob's game is not opened over Alice's"
    );
    fixture.requested("/api/stream/event", 1).await;
    let sender = streams.lock().unwrap().clone().unwrap();
    let finish = json!({ "type": "gameFinish", "game": { "gameId": "Alice123" } });
    sender.send(format!("{finish}\n")).unwrap();
    until("Alice's game ends", || !online.playing()).await;
    assert_eq!(online.assistance(), Assistance::LiveGame, "Bob's game");
    online.close();
}

#[tokio::test]
async fn reattaches_to_the_live_game_not_a_correspondence_one() {
    let (_host, fixture, online) = playing(|_| None).await;
    assert!(online.playing());
    fixture
        .requested("/api/board/game/stream/AbCd1234", 1)
        .await;
    assert!(fixture.to("/api/board/game/stream/Corr1234").is_empty());
    online.cancel();
    online.close();
}

#[tokio::test]
async fn a_live_game_is_not_replaced_by_opening_another_game() {
    let (_host, _fixture, online) = playing(|_| None).await;
    let other = online.open("Alice", "Other123").await;
    assert!(other.unwrap_err().message.contains("Finish the live game"));
    online.cancel();
    online.close();
}

#[tokio::test]
async fn a_protected_game_is_not_replaced_by_opening_another_game() {
    let (_host, _fixture, online) = playing(|_| None).await;
    online.cancel();
    assert!(online.playing(), "the left game stays protected");
    let other = online.open("Alice", "Corr1234").await;
    assert!(
        other
            .unwrap_err()
            .message
            .contains("Reconnect to your current game")
    );
    assert!(online.assistance_blocked());
    online.close();
}

#[tokio::test]
async fn keeps_the_newer_attachment_when_an_older_account_login_arrives_late() {
    let fixture = serve(|_| Reply::Hang).await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let (alice_tx, alice) = watch::channel(false);
    tokens.set("Alice", Script::Gate(alice, Some("Alice-token".into())));
    let online = session(&fixture.base, &host, &store, &tokens);
    let older = online.clone();
    let pending = tokio::spawn(async move { older.attach("Alice", "AbCd1234").await });
    until("alice requested", || tokens.calls_for("Alice") >= 1).await;
    online.attach("Bob", "Other123").await.unwrap();
    fixture
        .requested("/api/board/game/stream/Other123", 1)
        .await;
    let games = fixture.to("/api/board/game/stream/Other123");
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].header("Authorization"), Some("Bearer Bob-token"));
    let _ = alice_tx.send(true);
    assert!(pending.await.unwrap().is_err_and(|cause| cause.aborted));
    assert_eq!(
        fixture.to("/api/board/game/stream/AbCd1234").len(),
        0,
        "the superseded attachment opened nothing"
    );
    assert!(online.playing());
    online.close();
}

#[tokio::test]
async fn recovery_goes_on_past_an_account_whose_check_failed() {
    let fixture = serve(|seen| match seen.path() {
        "/api/account/playing" if seen.header("Authorization") == Some("Bearer Alice-token") => {
            Reply::Json(404, json!({ "error": "Gone" }).to_string())
        }
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "rapid" }] }).to_string(),
        ),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let resumed = online.resume().await.unwrap();
    assert_eq!(
        resumed,
        Some(Resumed {
            id: "AbCd1234".into(),
            account: "Bob".into()
        })
    );
    assert_eq!(fixture.to("/api/account/playing").len(), 2);
    assert!(host.logged().contains("Game recovery check failed: Alice"));
    online.cancel();
    online.close();
}

#[tokio::test]
async fn the_protected_accounts_failed_check_ends_the_recovery() {
    let (host, fixture, online, second) = recovering_from_a_protected_game(
        &[("Alice", true), ("Bob", true)],
        |account| match account {
            "Alice" => Reply::Json(404, json!({ "error": "Gone" }).to_string()),
            _ => Reply::Json(
                200,
                json!({ "nowPlaying": [{ "gameId": "Bob12345", "speed": "rapid" }] }).to_string(),
            ),
        },
    )
    .await;
    assert!(second.is_err(), "{second:?}");
    let bob = fixture
        .to("/api/account/playing")
        .into_iter()
        .filter(|seen| seen.header("Authorization") == Some("Bearer Bob-token"))
        .count();
    assert_eq!(
        bob, 0,
        "the first recovery found Alice's game, and the second stops at her"
    );
    assert!(!host.logged().contains("Game recovery check failed: Alice"));
    online.close();
}

#[tokio::test]
async fn preserves_another_accounts_playing_session_when_logging_out_an_unrelated_account() {
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234" }] }).to_string(),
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
    let count = states(&host).len();
    online.logout(Some(&["Bob".to_string()]));
    assert!(online.playing());
    assert!(online.assistance_blocked());
    assert_eq!(states(&host).len(), count);
    online.logout(Some(&["Alice".to_string()]));
    assert!(!online.playing());
    let last = states(&host).pop().unwrap();
    assert_eq!(last["phase"], "idle");
    online.close();
}

#[tokio::test]
async fn forgets_account_and_game_recovery_on_explicit_logout_and_rejects_a_late_stream() {
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234" }] }).to_string(),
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
    online.logout(None);
    assert!(!online.playing());
    assert!(!online.assistance_blocked());
    let last = states(&host).pop().unwrap();
    assert_eq!(
        (
            last["account"].as_str(),
            last["gameId"].as_str(),
            last["phase"].as_str()
        ),
        (Some(""), Some(""), Some("idle"))
    );
    store.accounts.lock().unwrap().clear();
    assert_eq!(online.resume().await.unwrap(), None);
    assert!(!online.assistance_blocked());
    online.close();
}

#[tokio::test]
async fn a_game_stream_another_device_keeps_taking_is_left_to_it() {
    let opened = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&opened);
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" => Reply::Json(
            200,
            json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "blitz" }] }).to_string(),
        ),
        "/api/board/game/stream/AbCd1234" => {
            counted.fetch_add(1, Ordering::SeqCst);
            let full = json!({
                "type": "gameFull",
                "id": "AbCd1234",
                "white": {},
                "black": {},
                "speed": "blitz",
                "state": { "type": "gameState", "moves": "e2e4", "status": "started" },
            });

            Reply::Text(200, "application/x-ndjson", format!("{full}\n"))
        }
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let backoff = Backoff {
        first: Duration::from_millis(1),
        most: Duration::from_millis(1),
    };
    let online = session_with(&fixture.base, &host, &store, &tokens, backoff);
    online.resume().await.unwrap();
    until("the game is left to the other device", || {
        states(&host)
            .iter()
            .any(|state| state["kind"] == "elsewhere")
    })
    .await;
    let last = states(&host).last().unwrap().clone();
    assert_eq!(last["phase"], "disconnected");
    assert_eq!(last["gameId"], "AbCd1234");
    assert_eq!(
        last["message"]["id"],
        "core-this-game-is-open-on-another-device"
    );

    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(opened.load(Ordering::SeqCst), 2);
    assert!(emitted(&host, "online:error").is_empty());
    online.close();
}
