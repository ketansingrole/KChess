use crate::fixtures;
use crate::support::until;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fixtures::{
    MemoryStore, Recording, Reply, Request, capabilities_for, http_client, no_challenges, serve,
};
use futures_util::future::BoxFuture;
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{Assistance, ChallengeColor};
use kchess_core_base::host::Host;
use kchess_core_lichess::lichess::accounts::Lichess;
use kchess_core_lichess::lichess::challenges::{ChallengeInfo, PlayerRef, TimeControl};
use kchess_core_lichess::lichess::client::{LichessClient, TokenSource};
use kchess_core_lichess::lichess::online::{OnlineOptions, OnlineSession, Resumed};
use kchess_core_lichess::lichess::policy::Policy;
use kchess_core_lichess::lichess::stream::Backoff;
use kchess_domain::online_game::model::GamePhase;
use serde_json::{Number, Value, json};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

mod cancelled;
mod help_locked;
mod right_board;

#[derive(Clone)]
enum Script {
    Now(Option<String>),
    Gate(watch::Receiver<bool>, Option<String>),
    Fail(watch::Receiver<bool>),
}

async fn opened(mut gate: watch::Receiver<bool>) {
    let _ = gate.wait_for(|open| *open).await;
}

#[derive(Default)]
struct ScriptedTokens {
    queued: Mutex<HashMap<String, VecDeque<Script>>>,
    calls: Mutex<HashMap<String, usize>>,
}

impl ScriptedTokens {
    fn set(&self, account: &str, script: Script) {
        self.queue(account, vec![script]);
    }

    fn queue(&self, account: &str, scripts: Vec<Script>) {
        self.queued
            .lock()
            .unwrap()
            .insert(account.to_lowercase(), VecDeque::from(scripts));
    }

    fn calls_for(&self, account: &str) -> usize {
        self.calls
            .lock()
            .unwrap()
            .get(&account.to_lowercase())
            .copied()
            .unwrap_or(0)
    }
}

impl TokenSource for ScriptedTokens {
    fn token<'a>(&'a self, account: &'a str) -> BoxFuture<'a, CoreResult<Option<String>>> {
        Box::pin(async move {
            let key = account.to_lowercase();
            *self.calls.lock().unwrap().entry(key.clone()).or_default() += 1;
            let script = {
                let mut queued = self.queued.lock().unwrap();
                match queued.get_mut(&key) {
                    Some(queue) if queue.len() > 1 => queue.pop_front(),
                    Some(queue) => queue.front().cloned(),
                    None => None,
                }
            };
            match script.unwrap_or_else(|| Script::Now(Some(format!("{account}-token")))) {
                Script::Now(token) => Ok(token),
                Script::Gate(gate, token) => {
                    opened(gate).await;
                    Ok(token)
                }
                Script::Fail(gate) => {
                    opened(gate).await;
                    Err(CoreError::new(
                        kchess_contracts::said::OS_CREDENTIAL_ENCRYPTION_IS_UNAVAILABLE,
                    ))
                }
            }
        })
    }
}

fn policy(host: &Arc<Recording>) -> Arc<Policy> {
    Policy::with_timeout(
        Arc::clone(host) as Arc<dyn Host>,
        Arc::clone(host) as Arc<dyn kchess_core_store::usage::Meter>,
        http_client(),
        CancellationToken::new(),
        Duration::from_secs(5),
    )
}

fn session(
    base: &str,
    host: &Arc<Recording>,
    store: &Arc<MemoryStore>,
    tokens: &Arc<ScriptedTokens>,
) -> OnlineSession {
    session_with(base, host, store, tokens, Backoff::default())
}

fn session_with(
    base: &str,
    host: &Arc<Recording>,
    store: &Arc<MemoryStore>,
    tokens: &Arc<ScriptedTokens>,
    backoff: Backoff,
) -> OnlineSession {
    let client = LichessClient::with_base(base, policy(host));
    session_over(client, host, store, tokens, backoff)
}

fn session_over(
    client: LichessClient,
    host: &Arc<Recording>,
    store: &Arc<MemoryStore>,
    tokens: &Arc<ScriptedTokens>,
    backoff: Backoff,
) -> OnlineSession {
    let lichess = Arc::new(Lichess::new(
        client,
        capabilities_for(host),
        Arc::clone(store) as Arc<dyn kchess_core_lichess::lichess::accounts::LichessStore>,
        Arc::clone(tokens) as Arc<dyn TokenSource>,
        Arc::clone(host) as Arc<dyn Host>,
    ));
    OnlineSession::with_backoff(lichess, backoff)
}

fn rig(accounts: &[(&str, bool)]) -> (Arc<Recording>, Arc<MemoryStore>, Arc<ScriptedTokens>) {
    (
        Arc::new(Recording::default()),
        MemoryStore::with_accounts(accounts),
        Arc::new(ScriptedTokens::default()),
    )
}

fn emitted(host: &Recording, event: &str) -> Vec<Value> {
    host.events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == event)
        .map(|(_, payload)| payload.clone())
        .collect()
}

fn states(host: &Recording) -> Vec<Value> {
    emitted(host, "online:state")
}

fn has_state(host: &Recording, phase: &str, game: &str) -> bool {
    states(host)
        .iter()
        .any(|state| state["phase"] == phase && state["gameId"] == game)
}

fn refuse(seen: &Request) -> Reply {
    Reply::Json(
        401,
        json!({ "error": format!("refused {}", seen.path()) }).to_string(),
    )
}

fn incoming(overrides: Value) -> ChallengeInfo {
    let mut info = ChallengeInfo {
        id: "Chal1234".into(),
        account: "Alice".into(),
        direction: kchess_contracts::types::ChallengeDirection::In,
        opponent: PlayerRef {
            name: "Bob".into(),
            rating: None,
            title: None,
            provisional: None,
            online: None,
        },
        variant: "standard".into(),
        variant_name: "Standard".into(),
        rated: false,
        speed: "rapid".into(),
        time_control: TimeControl::Clock {
            limit: Number::from(600),
            increment: Number::from(0),
        },
        color: kchess_contracts::types::ChallengeColor::Random,
        rematch_of: None,
        initial_fen: None,
        playable: true,
        problem: None,
        received_at: 0,
    };
    if let Some(id) = overrides.get("id").and_then(Value::as_str) {
        info.id = id.into();
    }
    if let Some(account) = overrides.get("account").and_then(Value::as_str) {
        info.account = account.into();
    }
    if overrides.get("correspondence").is_some() {
        info.time_control = TimeControl::Correspondence {
            days: Number::from(3),
        };
    }
    info
}

fn seek_options(target: Option<&str>) -> OnlineOptions {
    OnlineOptions {
        minutes: 10,
        increment: 0,
        days: None,
        variant: None,
        fen: None,
        color: ChallengeColor::Random,
        rated: false,
        target: target.map(str::to_string),
        account: None,
        ai_level: None,
    }
}

#[tokio::test]
async fn a_challenge_sent_or_declined_goes_before_the_reads_a_page_has_waiting() {
    for sent in [true, false] {
        let (gate_tx, gate) = watch::channel(false);
        let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
            ("GET", "/api/user/reading") => {
                Reply::Gated(gate.clone(), Box::new(Reply::Json(200, "{}".into())))
            }
            ("GET", "/api/stream/event") => Reply::Hang,
            _ => Reply::Json(200, json!({ "id": "AbCd1234" }).to_string()),
        })
        .await;
        let (host, store, tokens) = rig(&[("Alice", true)]);
        let client = LichessClient::with_base(&fixture.base, policy(&host));
        let online = session_over(client.clone(), &host, &store, &tokens, Backoff::default());
        let read = |path: &'static str| {
            let client = client.clone();
            async move {
                let nobody = client.anonymous(kchess_contracts::types::UsageKind::Other);
                client.get(path, &nobody).read_text(None).await
            }
        };
        let reading = tokio::spawn(read("/api/user/reading"));
        fixture.requested("/api/user/reading", 1).await;
        let mut waiting = Box::pin(read("/api/user/waiting"));
        assert!(futures_util::poll!(&mut waiting).is_pending());
        let asked = async {
            if sent {
                online.start(&seek_options(Some("Bob"))).await.map(drop)
            } else {
                online
                    .decline_challenge(&incoming(json!({})), "later")
                    .await
            }
        };
        let opened = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let _ = gate_tx.send(true);
        };
        let (asked, waited, ()) = tokio::join!(asked, waiting, opened);
        asked.unwrap();
        waited.unwrap();
        reading.await.unwrap().unwrap();
        let order: Vec<_> = fixture
            .requests()
            .iter()
            .map(|seen| seen.path().to_string())
            .filter(|path| path != "/api/stream/event")
            .collect();
        let challenge = if sent {
            "/api/challenge/Bob"
        } else {
            "/api/challenge/Chal1234/decline"
        };
        assert_eq!(order, ["/api/user/reading", challenge, "/api/user/waiting"]);
        online.close();
    }
}

#[tokio::test]
async fn a_seek_started_right_after_cancel_still_withdraws_the_challenge() {
    let fixture = serve(|seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Json(
            200,
            json!({ "id": "AbCd1234", "url": "https://lichess.org/AbCd1234" }).to_string(),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online
        .start(&seek_options(Some("Bob")))
        .await
        .expect("the challenge is sent");
    online.cancel();
    let seeking = online.clone();
    let mut seek_before_cancel_runs =
        Box::pin(async move { seeking.start(&seek_options(None)).await });
    let _ = futures_util::poll!(&mut seek_before_cancel_runs);
    fixture.requested("/api/challenge/AbCd1234/cancel", 1).await;
    online.close();
    drop(seek_before_cancel_runs);
}

#[tokio::test]
async fn each_change_of_the_assistance_lock_is_reported_once() {
    let failing = Arc::new(AtomicBool::new(true));
    let fails = Arc::clone(&failing);
    let fixture = serve(move |seen| match seen.path() {
        "/api/account/playing" if fails.load(Ordering::SeqCst) => {
            Reply::Json(503, json!({ "error": "Unavailable" }).to_string())
        }
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let reported = || -> Vec<Value> {
        host.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, _)| name == "online:assistance")
            .map(|(_, payload)| payload.clone())
            .collect()
    };
    assert!(online.resume().await.is_err());
    assert_eq!(online.assistance(), Assistance::Unverified);
    assert!(online.resume().await.is_err());
    assert_eq!(
        reported(),
        [json!("unverified")],
        "a failure again changes nothing"
    );
    failing.store(false, Ordering::SeqCst);
    assert_eq!(online.resume().await.unwrap(), None);
    assert_eq!(online.assistance(), Assistance::Allowed);
    assert_eq!(reported(), [json!("unverified"), json!("allowed")]);
    online.close();
}

struct Rechecked {
    playing: Mutex<VecDeque<Value>>,
    asked: Mutex<Vec<Duration>>,
    began: tokio::time::Instant,
}

impl Rechecked {
    fn answering(playing: Vec<Value>) -> Arc<Rechecked> {
        Arc::new(Rechecked {
            playing: Mutex::new(playing.into()),
            asked: Mutex::default(),
            began: tokio::time::Instant::now(),
        })
    }

    fn asked_at(&self) -> Vec<u64> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .map(Duration::as_secs)
            .collect()
    }
}

impl kchess_core_base::net::Transport for Rechecked {
    fn execute(&self, request: reqwest::Request) -> kchess_core_base::net::Answer {
        let url = request.url().clone();
        let answered = if url.path() == "/api/account/playing" {
            self.asked.lock().unwrap().push(self.began.elapsed());
            let next = self.playing.lock().unwrap().pop_front();
            let (status, body) = match next {
                Some(Value::Null) | None => (503, json!({ "error": "Unavailable" })),
                Some(playing) => (200, json!({ "nowPlaying": playing })),
            };
            kchess_core_base::net::answer(
                url,
                status,
                &[("content-type", "application/json")],
                futures_util::stream::iter([Ok(body.to_string().into())]),
            )
        } else {
            kchess_core_base::net::answer(url, 200, &[], futures_util::stream::pending())
        };
        Box::pin(async move { answered })
    }
}

fn rechecked_session(transport: &Arc<Rechecked>, host: &Arc<Recording>) -> OnlineSession {
    let (_, store, tokens) = rig(&[("Alice", true)]);
    let http = kchess_core_base::net::Http::build(
        kchess_core_lichess::lichess::client::http_client_builder(),
        None,
        None,
        Some(Arc::clone(transport) as Arc<dyn kchess_core_base::net::Transport>),
    )
    .unwrap();
    let policy = Policy::with_timeout(
        Arc::clone(host) as Arc<dyn Host>,
        Arc::clone(host) as Arc<dyn kchess_core_store::usage::Meter>,
        http,
        CancellationToken::new(),
        Duration::from_secs(5),
    );
    let lichess = Arc::new(Lichess::new(
        LichessClient::with_base("http://lichess.test", policy),
        capabilities_for(host),
        store as Arc<dyn kchess_core_lichess::lichess::accounts::LichessStore>,
        tokens as Arc<dyn TokenSource>,
        Arc::clone(host) as Arc<dyn Host>,
    ));
    OnlineSession::with_backoff(lichess, Backoff::default())
}

fn rechecks(host: &Recording) -> Vec<Value> {
    host.events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "online:rechecked")
        .map(|(_, payload)| payload.clone())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_check_that_fails_for_now_is_tried_again_by_the_core_after_a_growing_wait() {
    let transport = Rechecked::answering(vec![Value::Null, Value::Null, Value::Null, json!([])]);
    let host = Arc::new(Recording::default());
    let online = rechecked_session(&transport, &host);
    let failed = online.resume_until_answered().await.unwrap_err();
    assert!(failed.is_transient(), "{failed:?}");
    assert_eq!(online.assistance(), Assistance::Unverified);
    until("a check answers", || !rechecks(&host).is_empty()).await;
    assert_eq!(transport.asked_at(), [0, 15, 45, 105]);
    assert_eq!(rechecks(&host), [Value::Null]);
    assert_eq!(online.assistance(), Assistance::Allowed);
    tokio::time::sleep(Duration::from_secs(60 * 60)).await;
    assert_eq!(transport.asked.lock().unwrap().len(), 4);
    online.close();
}

#[tokio::test(start_paused = true)]
async fn a_check_that_fails_for_now_is_tried_again_once_the_network_returns() {
    static ROUTE: AtomicBool = AtomicBool::new(true);
    let connectivity =
        kchess_core_base::connectivity::Connectivity::looking_with(|| ROUTE.load(Ordering::SeqCst));
    let game = json!([{ "gameId": "AbCd1234", "speed": "rapid" }]);
    let transport = Rechecked::answering(vec![Value::Null, game]);
    let host = Arc::new(Recording::default());
    *host.connectivity.lock().unwrap() = Some(Arc::clone(&connectivity));
    let online = rechecked_session(&transport, &host);
    online.resume_until_answered().await.unwrap_err();
    ROUTE.store(false, Ordering::SeqCst);
    connectivity.unreached();
    until("the network is down", || !connectivity.state().online).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(transport.asked_at(), [0]);
    ROUTE.store(true, Ordering::SeqCst);
    connectivity.answered();
    until("a check answers", || !rechecks(&host).is_empty()).await;
    let asked = transport.asked_at();
    assert_eq!(asked.len(), 2);
    assert!(
        asked[1] < 15,
        "asked again at {asked:?}, not when the network returned"
    );
    assert_eq!(
        rechecks(&host),
        [json!({ "id": "AbCd1234", "account": "Alice" })]
    );
    online.close();
}

#[tokio::test(start_paused = true)]
async fn a_check_asked_for_again_replaces_the_cores_own() {
    let transport = Rechecked::answering(vec![Value::Null, json!([])]);
    let host = Arc::new(Recording::default());
    let online = rechecked_session(&transport, &host);
    online.resume_until_answered().await.unwrap_err();
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(online.resume_until_answered().await.unwrap(), None);
    tokio::time::sleep(Duration::from_secs(60 * 60)).await;
    assert_eq!(transport.asked_at(), [0, 5]);
    assert!(rechecks(&host).is_empty());
    online.close();
}

struct Served {
    asked: Mutex<Vec<(String, String, Duration)>>,
    began: tokio::time::Instant,
}

impl Served {
    fn asked(&self, path: &str) -> Vec<(String, Duration)> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|(seen, _, _)| seen == path)
            .map(|(_, token, at)| (token.clone(), *at))
            .collect()
    }
}

impl kchess_core_base::net::Transport for Served {
    fn execute(&self, request: reqwest::Request) -> kchess_core_base::net::Answer {
        let url = request.url().clone();
        let token = request
            .headers()
            .get("Authorization")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        self.asked
            .lock()
            .unwrap()
            .push((url.path().to_string(), token, self.began.elapsed()));
        let json = [("content-type", "application/json")];
        let answered = match url.path() {
            "/api/account/playing" => kchess_core_base::net::answer(
                url,
                200,
                &json,
                futures_util::stream::iter([Ok(json!({ "nowPlaying": [] }).to_string().into())]),
            ),
            "/api/challenge" => kchess_core_base::net::answer(
                url,
                200,
                &json,
                futures_util::stream::iter([Ok(json!({ "in": [], "out": [] }).to_string().into())]),
            ),
            _ => kchess_core_base::net::answer(url, 200, &[], futures_util::stream::pending()),
        };
        Box::pin(async move { answered })
    }
}

fn served_session(served: &Arc<Served>, host: &Arc<Recording>) -> OnlineSession {
    let (_, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let http = kchess_core_base::net::Http::build(
        kchess_core_lichess::lichess::client::http_client_builder(),
        None,
        None,
        Some(Arc::clone(served) as Arc<dyn kchess_core_base::net::Transport>),
    )
    .unwrap();
    let policy = Policy::with_timeout(
        Arc::clone(host) as Arc<dyn Host>,
        Arc::clone(host) as Arc<dyn kchess_core_store::usage::Meter>,
        http,
        CancellationToken::new(),
        Duration::from_secs(5),
    );
    let lichess = Arc::new(Lichess::new(
        LichessClient::with_base("http://lichess.test", policy),
        capabilities_for(host),
        store as Arc<dyn kchess_core_lichess::lichess::accounts::LichessStore>,
        tokens as Arc<dyn TokenSource>,
        Arc::clone(host) as Arc<dyn Host>,
    ));
    OnlineSession::with_backoff(lichess, Backoff::default())
}

#[tokio::test(start_paused = true)]
async fn each_account_stream_opens_at_once_and_the_lobby_takes_over_the_open_one() {
    let served = Arc::new(Served {
        asked: Mutex::default(),
        began: tokio::time::Instant::now(),
    });
    let host = Arc::new(Recording::default());
    let online = served_session(&served, &host);
    assert_eq!(online.resume().await.unwrap().map(|found| found.id), None);
    until("both accounts' streams open", || {
        served.asked("/api/stream/event").len() == 2
    })
    .await;
    online.stay_connected("Alice");
    until("the lobby lists Alice's challenges", || {
        !served.asked("/api/challenge").is_empty()
    })
    .await;
    let lobby: Vec<Value> = host
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "online:lobby")
        .map(|(_, payload)| payload.clone())
        .collect();
    assert_eq!(
        lobby.last().map(|state| state["phase"].clone()),
        Some(json!("connected"))
    );
    let mut streams = served.asked("/api/stream/event");
    streams.sort();
    assert_eq!(
        streams,
        [
            ("Bearer Alice-token".to_string(), Duration::ZERO),
            ("Bearer Bob-token".to_string(), Duration::ZERO),
        ]
    );
    online.close();
}

type Senders = Arc<Mutex<Vec<tokio::sync::mpsc::UnboundedSender<String>>>>;

async fn two_accounts(bob: Option<Reply>) -> (fixtures::Fixture, Senders, Senders) {
    let (alice_streams, bob_streams): (Senders, Senders) = Default::default();
    let (alice_slot, bob_slot) = (Arc::clone(&alice_streams), Arc::clone(&bob_streams));
    let bob = Arc::new(Mutex::new(bob));
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => {
            let is_bob = seen.header("Authorization") == Some("Bearer Bob-token");
            if is_bob && let Some(reply) = bob.lock().unwrap().take() {
                return reply;
            }
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            if is_bob { &bob_slot } else { &alice_slot }
                .lock()
                .unwrap()
                .push(tx);
            Reply::Stream(rx)
        }
        "/api/account/playing" => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        "/api/challenge" => no_challenges(),
        _ => Reply::Hang,
    })
    .await;
    (fixture, alice_streams, bob_streams)
}

#[tokio::test]
async fn games_paired_before_the_lobby_took_the_stream_over_are_opened_by_it() {
    let (fixture, alice, _bob) = two_accounts(None).await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap().map(|found| found.id), None);
    until("Alice's games are followed", || {
        !alice.lock().unwrap().is_empty()
    })
    .await;
    let sender = alice.lock().unwrap()[0].clone();
    let tell = |kind: &str, id: &str| {
        let game = json!({ "gameId": id, "speed": "rapid", "compat": { "board": true } });
        sender
            .send(format!("{}\n", json!({ "type": kind, "game": game })))
            .unwrap();
    };
    tell("gameStart", "Ended123");
    tell("gameFinish", "Ended123");
    tell("gameStart", "Paired12");
    until("the pairing locks help", || {
        online.assistance() == Assistance::LiveGame
    })
    .await;
    let opened = |id: &str| {
        !fixture
            .to(&format!("/api/board/game/stream/{id}"))
            .is_empty()
    };
    assert!(!opened("Paired12"), "a watched game is not opened");

    online.stay_connected("Alice");

    until("the paired game is opened", || opened("Paired12")).await;
    assert!(!opened("Ended123"), "a finished game is not opened");
    online.close();
}

#[tokio::test]
async fn a_game_heard_of_before_the_connection_dropped_is_not_opened_on_its_word() {
    let first: Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>> = Arc::default();
    let slot = Arc::clone(&first);
    let mut asked = false;
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" if !std::mem::replace(&mut asked, true) => {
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
    until("Alice's games are followed", || {
        first.lock().unwrap().is_some()
    })
    .await;
    let sender = first.lock().unwrap().take().unwrap();
    let game = json!({ "gameId": "Paired12", "speed": "rapid", "compat": { "board": true } });
    sender
        .send(format!(
            "{}\n",
            json!({ "type": "gameStart", "game": game })
        ))
        .unwrap();
    until("the game locks help", || {
        online.assistance() == Assistance::LiveGame
    })
    .await;
    drop(sender);
    fixture.requested("/api/stream/event", 2).await;

    online.stay_connected("Alice");

    until("the lobby says it is not connected", || {
        host.events
            .lock()
            .unwrap()
            .iter()
            .any(|(name, _)| name == "online:lobby")
    })
    .await;
    let opening = tokio::time::timeout(
        Duration::from_millis(300),
        fixture.requested("/api/board/game/stream/Paired12", 1),
    )
    .await;
    assert!(opening.is_err(), "Lichess says it again if it is still on");
    online.close();
}

#[tokio::test]
async fn a_game_started_on_another_account_locks_help_at_once() {
    let (fixture, _alice, bob) = two_accounts(None).await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    assert_eq!(online.resume().await.unwrap().map(|found| found.id), None);
    online.stay_connected("Alice");
    until("Bob's games are followed", || {
        !bob.lock().unwrap().is_empty()
    })
    .await;
    assert_eq!(online.assistance(), Assistance::Allowed);
    let sender = bob.lock().unwrap()[0].clone();
    let game = json!({ "gameId": "Phone123", "speed": "rapid" });
    sender
        .send(format!(
            "{}\n",
            json!({ "type": "gameStart", "game": game })
        ))
        .unwrap();
    until("the game on Bob locks help", || {
        online.assistance() == Assistance::LiveGame
    })
    .await;
    assert!(!online.playing(), "it is not opened on Alice's board");
    sender
        .send(format!(
            "{}\n",
            json!({ "type": "gameFinish", "game": game })
        ))
        .unwrap();
    until("its end lends help again", || {
        online.assistance() == Assistance::Allowed
    })
    .await;
    let streams = |token: &str| {
        fixture
            .to("/api/stream/event")
            .iter()
            .filter(|seen| seen.header("Authorization") == Some(token))
            .count()
    };
    assert_eq!(
        streams("Bearer Alice-token"),
        1,
        "Alice's is the lobby's alone"
    );
    assert_eq!(streams("Bearer Bob-token"), 1);
    online.close();
}

#[tokio::test]
async fn accepts_a_challenge_as_its_account_and_opens_the_game_at_once() {
    let fixture = serve(|seen| match seen.path() {
        "/api/challenge/Chal1234/accept" => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online.accept_challenge(&incoming(json!({}))).await.unwrap();
    assert_eq!(fixture.to("/api/challenge/Chal1234/accept").len(), 1);
    assert!(online.playing());
    online.cancel();
    online.close();
}

struct Outage {
    down: AtomicBool,
    streams: Mutex<Vec<Duration>>,
    began: tokio::time::Instant,
}

impl kchess_core_base::net::Transport for Outage {
    fn execute(&self, request: reqwest::Request) -> kchess_core_base::net::Answer {
        let url = request.url().clone();
        if url.path() == "/api/stream/event" {
            self.streams.lock().unwrap().push(self.began.elapsed());
        }
        if self.down.load(Ordering::SeqCst) {
            return Box::pin(async {
                Err(kchess_core_base::net::NetError::Transport {
                    timeout: false,
                    message: "network is unreachable".into(),
                })
            });
        }
        let json = [("content-type", "application/json")];
        let answered = match url.path() {
            "/api/account/playing" => kchess_core_base::net::answer(
                url,
                200,
                &json,
                futures_util::stream::iter([Ok(json!({ "nowPlaying": [] }).to_string().into())]),
            ),
            "/api/challenge" => kchess_core_base::net::answer(
                url,
                200,
                &json,
                futures_util::stream::iter([Ok(json!({ "in": [], "out": [] }).to_string().into())]),
            ),
            _ => kchess_core_base::net::answer(
                url,
                200,
                &[],
                futures_util::StreamExt::chain(
                    futures_util::stream::iter([Ok("\n".into())]),
                    futures_util::stream::pending(),
                ),
            ),
        };
        Box::pin(async move { answered })
    }
}

fn lobby_phases(host: &Recording) -> Vec<Value> {
    host.events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "online:lobby")
        .map(|(_, payload)| payload["phase"].clone())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn the_event_stream_rides_out_a_long_outage_and_reconnects_once_the_network_returns() {
    static ROUTE: AtomicBool = AtomicBool::new(true);
    let connectivity =
        kchess_core_base::connectivity::Connectivity::looking_with(|| ROUTE.load(Ordering::SeqCst));
    let outage = Arc::new(Outage {
        down: AtomicBool::new(false),
        streams: Mutex::default(),
        began: tokio::time::Instant::now(),
    });
    let host = Arc::new(Recording::default());
    *host.connectivity.lock().unwrap() = Some(Arc::clone(&connectivity));
    let (_, store, tokens) = rig(&[("Alice", true)]);
    let http = kchess_core_base::net::Http::build(
        kchess_core_lichess::lichess::client::http_client_builder(),
        None,
        None,
        Some(Arc::clone(&outage) as Arc<dyn kchess_core_base::net::Transport>),
    )
    .unwrap();
    let policy = Policy::with_timeout(
        Arc::clone(&host) as Arc<dyn Host>,
        Arc::clone(&host) as Arc<dyn kchess_core_store::usage::Meter>,
        http,
        CancellationToken::new(),
        Duration::from_secs(5),
    );
    let lichess = Arc::new(Lichess::new(
        LichessClient::with_base("http://lichess.test", policy),
        capabilities_for(&host),
        store as Arc<dyn kchess_core_lichess::lichess::accounts::LichessStore>,
        tokens as Arc<dyn TokenSource>,
        Arc::clone(&host) as Arc<dyn Host>,
    ));
    let online = OnlineSession::with_backoff(lichess, Backoff::default());
    online.resume().await.unwrap();
    online.stay_connected("Alice");
    until("the lobby connects", || {
        lobby_phases(&host).last() == Some(&json!("connected"))
    })
    .await;
    outage.down.store(true, Ordering::SeqCst);
    ROUTE.store(false, Ordering::SeqCst);
    connectivity.unreached();
    let failing = outage.streams.lock().unwrap().len();
    tokio::time::sleep(Duration::from_secs(2 * 60)).await;
    assert!(
        outage.streams.lock().unwrap().len() > failing + 6,
        "the stream stopped trying"
    );
    assert!(
        !lobby_phases(&host).contains(&json!("disconnected")),
        "{:?}",
        lobby_phases(&host)
    );
    let back = outage.began.elapsed();
    outage.down.store(false, Ordering::SeqCst);
    ROUTE.store(true, Ordering::SeqCst);
    connectivity.answered();
    until("the lobby connects again", || {
        lobby_phases(&host).last() == Some(&json!("connected"))
    })
    .await;
    assert!(
        outage.began.elapsed() - back < Duration::from_secs(2),
        "reconnected {:?} after the network returned",
        outage.began.elapsed() - back
    );
    online.close();
}

type SeekStream = Arc<Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>>;

async fn seeking_alice() -> (fixtures::Fixture, SeekStream) {
    let seek: SeekStream = Arc::default();
    let seek_slot = Arc::clone(&seek);
    let events: Senders = Arc::default();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/board/seek") => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *seek_slot.lock().unwrap() = Some(tx);
            Reply::Stream(rx)
        }
        (_, "/api/stream/event") => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            events.lock().unwrap().push(tx);
            Reply::Stream(rx)
        }
        (_, "/api/account/playing") => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        (_, "/api/challenge") => Reply::Json(200, json!({ "in": [], "out": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    (fixture, seek)
}

async fn still_streaming(stream: &tokio::sync::mpsc::UnboundedSender<String>) -> bool {
    for _ in 0..20 {
        if stream.send("\n".into()).is_err() {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    !stream.is_closed()
}

#[tokio::test]
async fn a_second_window_checking_for_a_game_leaves_the_first_windows_seek_open() {
    let (fixture, seek) = seeking_alice().await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let started = online
        .start(&seek_options(None))
        .await
        .expect("the seek starts");
    assert_eq!(started.seeking, Some(true));
    fixture.requested("/api/board/seek", 1).await;
    let stream = seek.lock().unwrap().clone().expect("the seek streams");
    let seeking = online.game();
    assert_eq!(seeking.value.phase, GamePhase::Seeking);

    let found = online.resume().await.expect("the check is answered");

    assert_eq!(found.map(|found| found.id), None);
    let told: Vec<_> = host
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "online-game:revised")
        .map(|(_, told)| told)
        .filter(|told| told["revision"].as_u64() > Some(seeking.revision))
        .map(|told| told["value"]["phase"].clone())
        .collect();
    assert!(
        told.iter().all(|phase| *phase == json!("seeking")),
        "the seek every window shows was replaced: {told:?}"
    );
    assert_eq!(online.game().value.phase, GamePhase::Seeking);
    assert!(still_streaming(&stream).await, "the check closed the seek");
    assert_eq!(fixture.to("/api/board/seek").len(), 1);
    online.cancel();
    assert_eq!(online.game().value.phase, GamePhase::Idle);
    online.close();
}

#[tokio::test]
async fn a_second_window_checking_for_a_game_leaves_the_first_windows_challenge_waiting() {
    let events: Senders = Arc::default();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Json(
            200,
            json!({ "id": "AbCd1234", "url": "https://lichess.org/AbCd1234" }).to_string(),
        ),
        (_, "/api/stream/event") => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            events.lock().unwrap().push(tx);
            Reply::Stream(rx)
        }
        (_, "/api/account/playing") => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        (_, "/api/challenge") => Reply::Json(200, json!({ "in": [], "out": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online
        .start(&seek_options(Some("Bob")))
        .await
        .expect("the challenge is sent");

    let found = online.resume().await.expect("the check is answered");

    assert_eq!(found.map(|found| found.id), None);
    let withdrawn = tokio::time::timeout(
        Duration::from_millis(500),
        fixture.requested("/api/challenge/AbCd1234/cancel", 1),
    )
    .await;
    assert!(withdrawn.is_err(), "the check withdrew the challenge");
    assert_eq!(online.game().value.phase, GamePhase::Seeking);
    online.cancel();
    fixture.requested("/api/challenge/AbCd1234/cancel", 1).await;
    assert_eq!(fixture.to("/api/challenge/AbCd1234/cancel").len(), 1);
    online.close();
}

#[tokio::test]
async fn two_windows_checking_at_once_share_one_check() {
    let (open, gate) = tokio::sync::watch::channel(false);
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        (_, "/api/account/playing") => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(200, json!({ "nowPlaying": [] }).to_string())),
        ),
        (_, "/api/challenge") => Reply::Json(200, json!({ "in": [], "out": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);

    let first = tokio::spawn({
        let online = online.clone();
        async move { online.resume().await }
    });
    fixture.requested("/api/account/playing", 1).await;
    let second = tokio::spawn({
        let online = online.clone();
        async move { online.resume().await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    open.send(true).unwrap();

    let first = first.await.unwrap().expect("the first window's check");
    let second = second.await.unwrap().expect("the second window's check");
    assert_eq!(first, None);
    assert_eq!(second, None);
    assert_eq!(fixture.to("/api/account/playing").len(), 1);

    online.resume().await.expect("a later check");
    assert_eq!(fixture.to("/api/account/playing").len(), 2);
    online.close();
}

#[tokio::test]
async fn withdrawing_a_challenge_during_a_check_cancels_only_that_one_as_its_own_account() {
    let (open, gate) = tokio::sync::watch::channel(false);
    let mut gated = true;
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        (_, "/api/account/playing") if std::mem::take(&mut gated) => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Json(200, json!({ "nowPlaying": [] }).to_string())),
        ),
        (_, "/api/account/playing") => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        (_, "/api/challenge") => Reply::Json(200, json!({ "in": [], "out": [] }).to_string()),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true), ("Bob", false)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    let check = tokio::spawn({
        let online = online.clone();
        async move { online.resume().await }
    });
    fixture.requested("/api/account/playing", 1).await;

    assert_eq!(
        fixture.to("/api/account/playing")[0].header("Authorization"),
        Some("Bearer Alice-token")
    );
    {
        let mut accounts = store.accounts.lock().unwrap();
        accounts[0].connected = false;
        accounts[1].connected = true;
    }
    let bobs = incoming(json!({ "id": "BobChal1", "account": "Bob" }));
    let withdrawn = tokio::spawn({
        let online = online.clone();
        async move { online.withdraw_challenge(&bobs).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    open.send(true).unwrap();
    check.await.unwrap().expect("the check answers");
    withdrawn
        .await
        .unwrap()
        .expect("Bob's challenge is withdrawn");

    let cancels: Vec<_> = fixture
        .requests()
        .into_iter()
        .filter(|seen| seen.method == "POST" && seen.path().ends_with("/cancel"))
        .collect();
    assert_eq!(cancels.len(), 1);
    assert_eq!(cancels[0].path(), "/api/challenge/BobChal1/cancel");
    assert_eq!(cancels[0].header("Authorization"), Some("Bearer Bob-token"));
    online.close();
}

#[tokio::test]
async fn a_challenge_withdrawn_from_the_inbox_ends_the_wait_for_it() {
    let events: Senders = Arc::default();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/challenge/Bob") => Reply::Json(
            200,
            json!({ "id": "AbCd1234", "url": "https://lichess.org/AbCd1234" }).to_string(),
        ),
        ("POST", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        (_, "/api/stream/event") => {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            events.lock().unwrap().push(tx);
            Reply::Stream(rx)
        }
        (_, "/api/challenge") => no_challenges(),
        _ => Reply::Hang,
    })
    .await;
    let (host, store, tokens) = rig(&[("Alice", true)]);
    let online = session(&fixture.base, &host, &store, &tokens);
    online
        .start(&seek_options(Some("Bob")))
        .await
        .expect("the challenge is sent");
    let mut waiting = incoming(json!({}));
    for (id, phase) in [
        ("Other123", GamePhase::Seeking),
        ("AbCd1234", GamePhase::Idle),
    ] {
        waiting.id = id.into();
        online.withdraw_challenge(&waiting).await.unwrap();
        assert_eq!(online.game().value.phase, phase, "{id}");
    }
    online.close();
}
