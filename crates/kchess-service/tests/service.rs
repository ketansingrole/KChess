#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]
#![allow(
    clippy::disallowed_methods,
    reason = "a test waits for the programs it runs, on its own thread (allowed: some platforms run none)"
)]

#[path = "service/admission.rs"]
mod admission;

use std::path::Path;
use std::time::Duration;

use kchess_client::Events;
use kchess_core::Config;
use kchess_service::server::{ServeOptions, start};
use kchess_service::{Capability, Client, ClientEvent, Hello};
use serde_json::Value;

const WAIT: Duration = Duration::from_secs(10);

fn window(kind: &str) -> Hello {
    Hello {
        kind: kind.into(),
        capabilities: vec![Capability::Browser, Capability::Focus],
    }
}

async fn serving(config: Config, idle: Duration) -> tokio::task::JoinHandle<()> {
    let serving = start(ServeOptions { config, idle })
        .await
        .expect("the service starts");
    tokio::spawn(serving.run())
}

async fn spawn_service(profile: &Path, idle: Duration) -> tokio::task::JoinHandle<()> {
    serving(Config::new(profile.to_path_buf()), idle).await
}

async fn connect(profile: &Path, kind: &str) -> (Client, Events) {
    Client::connect(profile, &window(kind))
        .await
        .unwrap_or_else(|error| panic!("could not connect: {error}"))
}

async fn event(events: &mut Events, name: &str) -> Value {
    tokio::time::timeout(WAIT, async {
        loop {
            match events.recv().await {
                Some(ClientEvent::Event(got)) if got.name() == name => {
                    return got.into_payload().unwrap();
                }
                Some(_) => {}
                None => panic!("the events ended before {name}"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no {name} event"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_call_stops_its_work_in_the_core() {
    let profile = tempfile::tempdir().expect("profile");
    let service = spawn_service(profile.path(), Duration::from_secs(30)).await;
    let (gpui, mut events) = connect(profile.path(), "gpui").await;
    let signing_in = tokio::spawn(gpui.call("connectLichess", vec![]));
    let request = loop {
        let request = event(&mut events, "host:request").await;
        if request["kind"] == "openExternal" {
            break request;
        }
    };
    let page = request["payload"].as_str().expect("the sign-in page");
    let port: u16 = page
        .split("redirect_uri=http%3A%2F%2F127.0.0.1%3A")
        .nth(1)
        .and_then(|rest| rest.split('%').next())
        .and_then(|port| port.parse().ok())
        .unwrap_or_else(|| panic!("a loopback redirect in {page}"));
    assert!(
        tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_ok(),
        "the sign-in listens for the browser"
    );
    signing_in.abort();
    let stopped = tokio::time::timeout(WAIT, async {
        while tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_ok()
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(
        stopped.is_ok(),
        "the sign-in still listens after its call was dropped"
    );
    gpui.call("library", vec![])
        .await
        .expect("the client is still connected");
    service.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_client_is_refused_without_disturbing_the_window_attached() {
    use kchess_service::protocol::{Frame, read_frame, write_frame};
    use kchess_service::{discovery, transport};
    let profile = tempfile::tempdir().expect("profile");
    let service = spawn_service(profile.path(), Duration::from_secs(30)).await;
    let (gpui, _events) = connect(profile.path(), "gpui").await;
    gpui.call("loadData", vec![])
        .await
        .expect("the attached window works");

    let canonical = discovery::canonical(profile.path()).expect("canonical");
    let info = discovery::read_info(&canonical).expect("the core is listed");
    let token = discovery::read_token(&canonical).expect("its token");
    let stream = transport::connect(Path::new(&info.socket))
        .await
        .expect("a socket");
    let (mut reader, mut writer) = tokio::io::split(stream);
    write_frame(
        &mut writer,
        &Frame::Hello {
            token,
            kind: "cli".into(),
            release: "2020.1.1".into(),
            protocol: "an-older-protocol".into(),
            capabilities: Vec::new(),
        },
    )
    .await
    .expect("the hello is sent");
    let answer = tokio::time::timeout(WAIT, read_frame(&mut reader))
        .await
        .expect("an answer")
        .expect("read")
        .expect("a frame");
    let Frame::Refuse {
        reason,
        sole,
        clients,
        ..
    } = answer
    else {
        panic!("the older client was let in");
    };
    assert_eq!(reason, kchess_service::protocol::RefuseReason::Version);
    assert!(!sole, "the service is not left to the older client");
    assert_eq!(clients.len(), 1);
    assert_eq!(clients[0].kind, "gpui");

    tokio::time::sleep(Duration::from_millis(200)).await;
    gpui.call("loadData", vec![])
        .await
        .expect("the attached window still works");
    assert!(!service.is_finished(), "the service kept running");
    service.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stalled_window_can_still_call_and_resync_after_the_last_update() {
    stalled_window(Duration::ZERO).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "one continuous minute of real socket traffic for release qualification"]
async fn a_stalled_window_for_one_minute() {
    stalled_window(Duration::from_secs(60)).await;
}

async fn stalled_window(duration: Duration) {
    let profile = tempfile::tempdir().unwrap();
    let service = spawn_service(profile.path(), WAIT).await;
    let (stalled, mut backlog) = connect(profile.path(), "gpui").await;
    let (healthy, mut live) = connect(profile.path(), "gpui").await;
    let mut owner = event(&mut live, "alerts:owner").await["connection"]
        .as_u64()
        .unwrap();
    let started = std::time::Instant::now();
    let mut sent = 0usize;
    let mut longest = Duration::ZERO;
    while sent <= kchess_client::QUEUED_EVENTS || started.elapsed() < duration {
        let next = if owner == healthy.connection() {
            &stalled
        } else {
            &healthy
        };
        next.focus(true);
        owner = event(&mut live, "alerts:owner").await["connection"]
            .as_u64()
            .unwrap();
        assert_eq!(owner, next.connection());
        sent += 1;
        assert!(backlog.len() <= kchess_client::QUEUED_EVENTS + 1);
        if sent.is_multiple_of(128) {
            let at = std::time::Instant::now();
            tokio::time::timeout(WAIT, healthy.call("assistanceStatus", Vec::new()))
                .await
                .unwrap()
                .unwrap();
            longest = longest.max(at.elapsed());
        }
    }
    for client in [&stalled, &healthy] {
        tokio::time::timeout(WAIT, client.call("assistanceStatus", Vec::new()))
            .await
            .unwrap()
            .unwrap();
    }
    println!(
        "{sent} updates in {:?}, {} calls, slowest {longest:?}, {} queued",
        started.elapsed(),
        sent / 128,
        backlog.len()
    );
    assert_eq!(backlog.len(), kchess_client::QUEUED_EVENTS + 1);
    let mut bytes = 0;
    for _ in 0..kchess_client::QUEUED_EVENTS {
        let (event, charge) = backlog.0.try_recv().unwrap().into_parts();
        assert!(matches!(event, ClientEvent::Event(_)));
        assert!(charge > 0);
        bytes += charge;
    }
    println!("{bytes} bytes charged to the full event backlog");
    assert_eq!(backlog.try_recv().unwrap(), ClientEvent::Reconnected);
    assert!(backlog.is_empty());
    service.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_window_gone_to_the_background_keeps_the_service_and_its_alerts() {
    let profile = tempfile::tempdir().expect("profile");
    let idle = Duration::from_millis(300);
    let service = spawn_service(profile.path(), idle).await;
    let (gpui, mut events) = connect(profile.path(), "gpui").await;
    let me = gpui.connection();
    gpui.focus(true);
    assert_eq!(event(&mut events, "alerts:owner").await["connection"], me);

    gpui.focus(false);
    gpui.suspend();
    tokio::time::sleep(idle * 3).await;
    assert!(
        !service.is_finished(),
        "a window in the background keeps the service"
    );
    let cli_hello = Hello {
        kind: "cli".into(),
        capabilities: vec![Capability::Browser],
    };
    let (cli, _cli_events) = Client::connect(profile.path(), &cli_hello)
        .await
        .expect("the CLI connects");
    cli.call("library", vec![])
        .await
        .expect("another client calls");
    drop(cli);
    gpui.call("library", vec![])
        .await
        .expect("the window in the background still calls");
    let moved = tokio::time::timeout(
        Duration::from_millis(500),
        event(&mut events, "alerts:owner"),
    )
    .await;
    assert!(
        moved.is_err(),
        "alerts stay with the window in the background: {moved:?}"
    );

    gpui.focus(true);
    assert_eq!(gpui.connection(), me);
    drop(gpui);
    drop(events);
    tokio::time::timeout(WAIT, service)
        .await
        .expect("the service stops once its last window has gone")
        .expect("the service ends cleanly");
}
