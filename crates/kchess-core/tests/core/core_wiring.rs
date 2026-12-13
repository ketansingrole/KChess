use crate::support;

use std::path::Path;
use std::sync::Arc;

use kchess_core::{Config, Core};
use kchess_core_base::test_host::TestHost;
use serde_json::{Value, json};

fn profile() -> tempfile::TempDir {
    tempfile::tempdir().expect("temporary profile")
}

fn core(host: &Arc<TestHost>, dir: &Path) -> Core {
    Core::open(Config::new(dir.to_path_buf()), host.clone()).expect("the profile opens")
}
#[test]
fn typed_events_cross_as_recorded() {
    use kchess_contracts::CoreEvent;
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/wire");
    let lichess = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kchess-core-lichess/tests/wire");
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kchess-core-engine/tests/wire");
    for (name, folder, recording) in [
        ("engine:analysis", &engine, "engine-analysis.completed"),
        ("review:update", &engine, "review-update.complete"),
        ("review:status", &core, "review-status.failed"),
        ("challenges:update", &lichess, "challenges.listed"),
        ("settings:saved", &core, "settings"),
        ("settings:saved", &core, "saveSettings"),
    ] {
        let path = folder.join(format!("{recording}.json"));
        let recorded = std::fs::read_to_string(&path).expect("the recording");
        let payload: Value = serde_json::from_str(&recorded).expect("JSON");
        let event = CoreEvent::from_wire(name, payload).expect("the event's shape");
        support::wire::assert_recorded(&path, recording, &event.into_payload().unwrap());
    }
}

#[tokio::test]
async fn account_calls_use_the_username_as_validated() {
    let dir = profile();
    let host = TestHost::new();
    let core = core(&host, dir.path());
    core.call("addAccount", vec![json!("Alice")])
        .await
        .expect("added");
    let data = core
        .call("removeAccount", vec![json!(" Alice ")])
        .await
        .expect("removed");
    assert_eq!(data["accounts"], json!([]));
    core.close().await;
}
#[tokio::test]
async fn the_embedding_frontend_and_each_window_move_the_alert_owner() {
    use kchess_core::connection::{APP, Capability, ClientInfo};
    let host = TestHost::new();
    let dir = profile();
    let core = core(&host, dir.path());
    let client = |kind: &str, capabilities: Vec<Capability>| ClientInfo {
        kind: kind.into(),
        release: String::new(),
        capabilities,
    };
    core.embedded_by(client("cli", vec![]));
    assert_eq!(core.connections().info(APP).expect("the app").kind, "cli");
    let window = core.connect(client("gpui", vec![Capability::Focus]));
    core.focus(window, true);
    core.disconnect(window);
    assert_eq!(
        host.named("alerts:owner"),
        vec![
            json!({ "connection": null }),
            json!({ "connection": window }),
            json!({ "connection": null }),
        ]
    );
    core.close().await;
}

#[tokio::test]
async fn moving_focus_between_two_windows_moves_the_alert_owner_once() {
    use kchess_core::connection::{Capability, ClientInfo};
    let window = || ClientInfo {
        kind: "gpui".into(),
        release: String::new(),
        capabilities: vec![Capability::Focus],
    };
    for blur_first in [true, false] {
        let host = TestHost::new();
        let dir = profile();
        let core = core(&host, dir.path());
        core.serve_connections();
        let first = core.connect(window());
        let second = core.connect(window());
        core.focus(first, true);
        let before = host.named("alerts:owner").len();
        if blur_first {
            core.focus(first, false);
            core.focus(second, true);
        } else {
            core.focus(second, true);
            core.focus(first, false);
        }
        assert_eq!(
            host.named("alerts:owner")[before..],
            [json!({ "connection": second })],
            "blur first: {blur_first}"
        );
        core.close().await;
    }
}
