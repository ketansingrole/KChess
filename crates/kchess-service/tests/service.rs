#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]
#![allow(
    clippy::disallowed_methods,
    reason = "a test waits for the programs it runs, on its own thread (allowed: some platforms run none)"
)]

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

async fn spawn_service(profile: &Path, idle: Duration) -> tokio::task::JoinHandle<()> {
    let options = ServeOptions {
        config: Config::new(profile.to_path_buf()),
        idle,
    };
    let serving = start(options).await.expect("the service starts");
    tokio::spawn(serving.run())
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
