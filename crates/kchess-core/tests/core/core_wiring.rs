use crate::support;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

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

const WAIT: Duration = Duration::from_secs(20);

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

async fn with_engine(core: &Core, script: &str) {
    support::save_engine_path(core, script);
    core.call("resumeOnline", vec![])
        .await
        .expect("no game to resume");
}

#[tokio::test]
async fn automatic_reviews_wait_for_the_online_check() {
    let dir = profile();
    let host = TestHost::new();
    let core = core(&host, dir.path());
    core.call("loadData", vec![]).await.expect("loadData");
    core.call("addAccount", vec![json!("Alice")])
        .await
        .expect("an account whose games may be reviewed");
    let status = support::wait_until(WAIT, "a paused status", || {
        host.named("review:status")
            .into_iter()
            .find(|status| status["paused"] == json!("online"))
    })
    .await;
    assert_eq!(status["paused"], json!("online"));
    core.close().await;
}

#[tokio::test]
async fn managed_replacement_stops_running_engines_before_it_publishes() {
    let dir = profile();
    let host = TestHost::new();
    let engine_dir = dir.path().join("managed");
    let config = Config {
        managed_engine_dir: Some(engine_dir.clone()),
        ..Config::new(dir.path().to_path_buf())
    };
    let core = Core::open(config, host.clone()).expect("the profile opens");
    let script = support::engine_copy(dir.path(), "search");
    with_engine(&core, &script).await;
    let id = core
        .call(
            "startAnalysis",
            vec![json!({ "fen": START, "lines": 1, "infinite": true })],
        )
        .await
        .expect("analysis started");
    support::wait_until(WAIT, "the analysis to run", || {
        core.analysis_running_for_tests().then_some(())
    })
    .await;

    std::fs::create_dir_all(&engine_dir).expect("engine dir");
    std::fs::write(engine_dir.join("stockfish"), b"binary").expect("engine file");
    core.call("deleteEngine", vec![]).await.expect("delete");
    assert!(!engine_dir.exists(), "the executable was replaced");
    assert!(!core.analysis_running_for_tests());
    let finals: Vec<Value> = host
        .named("engine:analysis")
        .into_iter()
        .filter(|update| update["done"] == json!(true))
        .collect();
    assert_eq!(finals.len(), 1, "the analysis ended once");
    assert_eq!(finals[0]["id"], id, "the ended analysis is the one started");
    assert_eq!(finals[0]["reason"], json!("interrupted"));
    core.close().await;
}
