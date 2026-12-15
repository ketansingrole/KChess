#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_client::{CoreHandle, Embedding, Mode, Options};
use kchess_contracts::{HostReply, HostRequest};
use kchess_core::{Config, TestSwitches};
use kchess_core_store::store::{self, games};
use kchess_service::server::{ServeOptions, start};
use kchess_service::{Capability, Hello};
use kchess_testkit::loopback::{Fixture, Reply, serve};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

const WAIT: Duration = Duration::from_secs(15);
const GAME: &str = "AbCd1234";

type Stream = Arc<Mutex<Vec<UnboundedSender<String>>>>;

struct Lichess {
    fixture: Fixture,
    seeks: Stream,
    events: Stream,
    paired: Arc<Mutex<bool>>,
}

async fn lichess() -> Lichess {
    let (seeks, events) = (Stream::default(), Stream::default());
    let paired = Arc::new(Mutex::new(false));
    let (seeking, telling, playing) = (seeks.clone(), events.clone(), paired.clone());
    let mut games = Vec::new();
    let stream = |kept: &Stream| {
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        kept.lock().unwrap().push(sender);
        Reply::Stream(receiver)
    };
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", "/api/board/seek") => stream(&seeking),
        (_, "/api/stream/event") => {
            let opened = stream(&telling);
            if *playing.lock().unwrap() {
                let streams = telling.lock().unwrap();
                let newest = streams.last().expect("the stream just opened");
                newest.send(format!("{}\n", game_start())).ok();
            }
            opened
        }
        (_, "/api/board/game/stream/AbCd1234") => {
            let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
            sender
                .send(format!("{}\n", full_game("e2e4")))
                .expect("the game starts");
            games.push(sender);
            Reply::Stream(receiver)
        }
        (_, "/api/account/playing") => {
            let now = if *playing.lock().unwrap() {
                json!([{ "gameId": GAME, "speed": "rapid" }])
            } else {
                json!([])
            };
            Reply::Json(200, json!({ "nowPlaying": now }).to_string())
        }
        (_, "/api/challenge") => Reply::Json(200, json!({ "in": [], "out": [] }).to_string()),
        _ => Reply::Hang,
    })
    .await;
    Lichess {
        fixture,
        seeks,
        events,
        paired,
    }
}

fn game_start() -> Value {
    json!({ "type": "gameStart", "game": {
        "gameId": GAME, "fullId": GAME, "color": "white", "speed": "rapid", "source": "lobby",
    }})
}

fn full_game(moves: &str) -> Value {
    json!({
        "type": "gameFull", "id": GAME, "rated": false,
        "variant": { "key": "standard", "name": "Standard" }, "speed": "rapid",
        "white": { "id": "alice", "name": "Alice", "rating": 1500 },
        "black": { "id": "bob", "name": "Bob", "rating": 1500 },
        "initialFen": "startpos", "clock": { "initial": 600_000, "increment": 0 },
        "state": { "type": "gameState", "moves": moves, "wtime": 600_000, "btime": 600_000,
                   "winc": 0, "binc": 0, "status": "started" },
    })
}

impl Lichess {
    fn pair(&self) {
        *self.paired.lock().unwrap() = true;
        for stream in self.events.lock().unwrap().iter() {
            stream.send(format!("{}\n", game_start())).ok();
        }
    }

    fn open_seeks(&self) -> usize {
        self.seeks
            .lock()
            .unwrap()
            .iter()
            .filter(|seek| seek.send("\n".into()).is_ok() && !seek.is_closed())
            .count()
    }

    fn withdrawn(&self) -> bool {
        !self
            .fixture
            .to(&format!("/api/challenge/{GAME}/cancel"))
            .is_empty()
    }
}

fn signed_in(profile: &Path, lichess: Option<&str>) -> Config {
    let mut config = Config::new(profile.to_path_buf());
    let database = store::Database::new(config.clone(), Arc::new(Quiet));
    database
        .write(|c| {
            games::add_account(c.db, "Alice", true)?;
            games::import_token_ciphertext(c.db, Some("Alice"), "lip_alice")
        })
        .expect("a signed-in profile");
    database.close();
    config.test = Some(TestSwitches {
        lichess_origin: lichess.map(str::to_string),
        ..TestSwitches::default()
    });
    config
}

struct Quiet;

impl kchess_core::Host for Quiet {
    fn log(&self, _: kchess_core::Level, _: &str, _: &str) {}
    fn emit(&self, _: kchess_contracts::CoreEvent) {}
}

enum Shared {
    Service(tokio::task::JoinHandle<()>),
    Embedded(Arc<dyn kchess_client::InProcessCore>),
}

struct Setting {
    shared: Shared,
    profile: tempfile::TempDir,
}

impl Setting {
    async fn service(lichess: Option<&str>, idle: Duration) -> Setting {
        let profile = tempfile::tempdir().expect("profile");
        let config = signed_in(profile.path(), lichess);
        let serving = start(ServeOptions { config, idle })
            .await
            .expect("the service starts");
        Setting {
            shared: Shared::Service(tokio::spawn(serving.run())),
            profile,
        }
    }

    fn embedded(lichess: Option<&str>) -> Setting {
        let profile = tempfile::tempdir().expect("profile");
        let config = signed_in(profile.path(), lichess);
        let core = kchess_service::embed()(Embedding {
            config,
            log: Arc::new(|_, _, _| {}),
        })
        .expect("the core opens in this process");
        Setting {
            shared: Shared::Embedded(core),
            profile,
        }
    }

    async fn window(&self) -> Window {
        let (mode, embed): (Mode, kchess_client::Embed) = match &self.shared {
            Shared::Service(_) => (
                Mode::Service {
                    binary: "the service already runs".into(),
                },
                kchess_service::embed(),
            ),
            Shared::Embedded(core) => {
                let core = Arc::clone(core);
                (Mode::Embedded, Arc::new(move |_| Ok(Arc::clone(&core))))
            }
        };
        let (core, mut events) = CoreHandle::open(Options {
            config: Config::new(self.profile.path().to_path_buf()),
            hello: Hello {
                kind: "gpui".into(),
                capabilities: vec![Capability::Browser, Capability::Focus, Capability::Secrets],
            },
            mode,
            embed,
            reconnect: false,
            log: Arc::new(|_, _, _| {}),
            answer: Some(Arc::new(|request| match request {
                HostRequest::SecretsAvailable => HostReply::Value(json!(true)),
                HostRequest::SecretsEncrypt(text) | HostRequest::SecretsDecrypt(text) => {
                    HostReply::Value(json!(text))
                }
                _ => HostReply::done(),
            })),
        })
        .await
        .unwrap_or_else(|error| panic!("could not open a window: {error}"));
        let reading = tokio::spawn(async move { while events.recv().await.is_some() {} });
        Window { core, reading }
    }

    async fn end(self) {
        match self.shared {
            Shared::Service(task) => task.abort(),
            Shared::Embedded(core) => core.close().await,
        }
    }
}

struct Window {
    core: CoreHandle,
    reading: tokio::task::JoinHandle<()>,
}

impl Window {
    async fn call(&self, name: &str, args: Vec<Value>) -> Value {
        self.core
            .call(name, args)
            .await
            .unwrap_or_else(|error| panic!("{name}: {error}"))
    }

    async fn game(&self) -> Value {
        self.call("watchOnlineGame", vec![]).await["value"].clone()
    }

    async fn until(&self, phase: &str) -> Value {
        tokio::time::timeout(WAIT, async {
            loop {
                let game = self.game().await;
                if game["phase"] == phase {
                    return game;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("the game never became {phase}"))
    }

    fn leave(self) {
        self.reading.abort();
        drop(self.core);
    }
}

async fn both_show_the_game(first: &Window, second: &Window, lichess: &Lichess) {
    let waiting = tokio::time::Instant::now();
    loop {
        let (one, other) = (first.game().await, second.game().await);
        if one == other && one["phase"] == "playing" && one["moves"] == json!(["e2e4"]) {
            return;
        }
        let asked: Vec<String> = lichess
            .fixture
            .requests()
            .into_iter()
            .map(|request| request.target)
            .collect();
        assert!(
            waiting.elapsed() < WAIT,
            "one game, two windows:\n{one}\n{other}\nasked: {asked:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn two_windows_share_one_seek_and_one_game(setting: Setting, lichess: &Lichess) {
    let first = setting.window().await;
    let seek = json!({ "minutes": 10, "increment": 0, "color": "random", "rated": false });
    let started = first.call("startOnline", vec![seek]).await;
    assert_eq!(started["seeking"], json!(true));
    first.until("seeking").await;
    lichess.fixture.requested("/api/board/seek", 1).await;
    assert_eq!(lichess.open_seeks(), 1, "the first window opened one seek");

    for _ in 0..2 {
        let second = setting.window().await;
        assert_eq!(second.call("resumeOnline", vec![]).await, Value::Null);
        assert_eq!(second.game().await["phase"], json!("seeking"));
        second.leave();
        assert_eq!(first.game().await["phase"], json!("seeking"));
        assert_eq!(lichess.open_seeks(), 1, "a window leaving ended the seek");
    }

    let second = setting.window().await;
    lichess.pair();
    both_show_the_game(&first, &second, lichess).await;
    second.leave();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(first.game().await["phase"], json!("playing"));

    assert_eq!(lichess.fixture.to("/api/board/seek").len(), 1);
    assert!(!lichess.withdrawn());
    first.leave();
    setting.end().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replacement_service_recovers_the_accepted_move_without_replaying_it() {
    const MOVE: &str = "/api/board/game/AbCd1234/move/e2e4";
    let mut accepted = false;
    let mut streams = Vec::new();
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        ("POST", MOVE) => {
            accepted = true;
            Reply::Script(vec![kchess_testkit::loopback::Step::Close])
        }
        (_, "/api/account/playing") => Reply::Json(
            200,
            json!({"nowPlaying":[{"gameId":GAME,"speed":"rapid"}]}).to_string(),
        ),
        (_, "/api/challenge") => Reply::Json(200, json!({"in":[],"out":[]}).to_string()),
        (_, "/api/stream/event" | "/api/board/game/stream/AbCd1234") => {
            let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
            if seen.path().ends_with(GAME) {
                sender
                    .send(format!(
                        "{}\n",
                        full_game(if accepted { "e2e4" } else { "" })
                    ))
                    .unwrap();
            }
            streams.push(sender);
            Reply::Stream(receiver)
        }
        _ => Reply::Hang,
    })
    .await;
    let mut setting = Setting::service(Some(&fixture.base), Duration::from_secs(1)).await;
    let first = setting.window().await;
    first.call("resumeOnline", vec![]).await;
    assert_eq!(first.until("playing").await["moves"], json!([]));
    first
        .core
        .call("playOnline", vec![json!(GAME), json!("e2e4"), json!(0)])
        .await
        .expect_err("the reply was lost");
    assert_ne!(
        first.call("assistanceStatus", vec![]).await,
        json!("allowed")
    );
    first.leave();
    let Shared::Service(task) = setting.shared else {
        unreachable!()
    };
    tokio::time::timeout(WAIT, task).await.unwrap().unwrap();
    let mut config = Config::new(setting.profile.path().to_path_buf());
    config.test = Some(TestSwitches {
        lichess_origin: Some(fixture.base.clone()),
        ..TestSwitches::default()
    });
    let serving = start(ServeOptions { config, idle: WAIT }).await.unwrap();
    setting.shared = Shared::Service(tokio::spawn(serving.run()));
    let second = setting.window().await;
    second.call("resumeOnline", vec![]).await;
    assert_eq!(second.until("playing").await["moves"], json!(["e2e4"]));
    assert_ne!(
        second.call("assistanceStatus", vec![]).await,
        json!("allowed")
    );
    let sent = fixture.to(MOVE);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].header("Authorization"), Some("Bearer lip_alice"));
    second.leave();
    setting.end().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_windows_of_a_shared_core_share_one_seek_and_one_game() {
    let lichess = lichess().await;
    let setting = Setting::service(Some(&lichess.fixture.base), WAIT).await;
    two_windows_share_one_seek_and_one_game(setting, &lichess).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_windows_of_an_embedded_core_share_one_seek_and_one_game() {
    let lichess = lichess().await;
    let setting = Setting::embedded(Some(&lichess.fixture.base));
    two_windows_share_one_seek_and_one_game(setting, &lichess).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thousand_windows_come_and_go_and_leave_nothing_running() {
    let setting = Setting::service(None, Duration::from_secs(1)).await;
    let staying = setting.window().await;
    staying.call("loadData", vec![]).await;
    let running = || {
        tokio::runtime::Handle::current()
            .metrics()
            .num_alive_tasks()
    };
    for _ in 0..10 {
        setting.window().await.leave();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = running();
    for index in 0..1_000 {
        let visiting = setting.window().await;
        if index % 10 == 0 {
            visiting.core.focus(true);
            visiting.core.focus(false);
            visiting.core.suspend();
            visiting.core.focus(true);
            visiting.call("assistanceStatus", vec![]).await;
            staying.core.focus(true);
            staying.call("assistanceStatus", vec![]).await;
        }
        visiting.leave();
    }
    let settled = tokio::time::timeout(WAIT, async {
        while running() > before {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(settled.is_ok(), "{before} tasks became {}", running());
    staying.call("loadData", vec![]).await;
    staying.leave();
    let Shared::Service(service) = setting.shared else {
        unreachable!("this setting is a service");
    };
    tokio::time::timeout(WAIT, service)
        .await
        .expect("nothing holds the service once its windows have gone")
        .expect("the service ends cleanly");
}
