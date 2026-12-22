use crate::support;
use futures_util::poll;
use kchess_contracts::core_api::CoreApi;
use kchess_contracts::types::Assistance;
use kchess_core::{Config, Core};
use kchess_core_engine::engine::search;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn the_engine_refuses_until_the_check_for_a_game_answers() {
    use kchess_contracts::check::Moves;
    use kchess_contracts::core_api::EngineApi;
    use kchess_contracts::types::EngineLevel;
    let dir = tempfile::tempdir().unwrap();
    let host = support::host();
    let core = Core::open(Config::new(dir.path().to_path_buf()), host.clone()).unwrap();
    core.call("loadData", vec![]).await.unwrap();
    assert_eq!(core.assistance(), Assistance::Unverified);
    let refused = EngineApi::best_move(&core, Moves::default(), EngineLevel::Club, None)
        .await
        .unwrap_err();
    assert_eq!(
        refused.message,
        "Engine assistance is unavailable until your Lichess game status is verified."
    );
    core.close().await;
}

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

async fn prepared(dir: &Path, host: &Arc<support::Recording>) -> Core {
    let core = Core::open(Config::new(dir.to_path_buf()), host.clone()).unwrap();
    core.call("loadData", vec![]).await.unwrap();
    core.call("resumeOnline", vec![]).await.unwrap();
    assert_eq!(core.assistance(), Assistance::Allowed);
    let engine = support::engine_copy(dir, "search");
    support::save_engine_path(&core, &engine);
    core
}

async fn scored(host: &support::Recording) -> Value {
    support::wait_until(Duration::from_secs(5), "a scored update", || {
        host.named("engine:analysis").into_iter().find(|value| {
            value["done"] == json!(false)
                && value["lines"]
                    .as_array()
                    .is_some_and(|lines| !lines.is_empty())
        })
    })
    .await
}

#[tokio::test]
async fn recovery_cancels_analysis_waiting_for_settings() {
    let dir = tempfile::tempdir().unwrap();
    let host = support::host();
    let core = prepared(dir.path(), &host).await;
    let storage = core.database_for_tests().hold_execution().await.unwrap();
    let start = core.call(
        "startAnalysis",
        vec![json!({"fen": START, "lines": 1, "infinite": true})],
    );
    tokio::pin!(start);
    assert!(poll!(&mut start).is_pending(), "start is awaiting settings");
    let recovery = core.call("resumeOnline", vec![]);
    tokio::pin!(recovery);
    assert!(
        poll!(&mut recovery).is_pending(),
        "recovery has reported checking and is awaiting accounts"
    );
    assert_eq!(core.assistance(), Assistance::Unverified);
    drop(storage);
    assert!(start.await.unwrap_err().aborted);
    assert!(host.named("engine:analysis").is_empty());
    assert_eq!(core.assistance(), Assistance::Unverified);
    recovery.await.unwrap();
    core.close().await;
}

#[tokio::test]
async fn stopping_cancels_analysis_waiting_for_settings() {
    let dir = tempfile::tempdir().unwrap();
    let host = support::host();
    let core = prepared(dir.path(), &host).await;

    let storage = core.database_for_tests().hold_execution().await.unwrap();
    let start = core.call(
        "startAnalysis",
        vec![json!({"fen": START, "lines": 1, "infinite": true})],
    );
    tokio::pin!(start);
    assert!(poll!(&mut start).is_pending(), "start is awaiting settings");
    core.call("stopAnalysis", vec![json!(true)]).await.unwrap();
    drop(storage);
    assert!(start.await.unwrap_err().aborted);
    assert!(!core.analysis_running_for_tests());
    assert!(host.named("engine:analysis").is_empty());

    let id = core
        .call(
            "startAnalysis",
            vec![json!({"fen": START, "lines": 1, "infinite": true})],
        )
        .await
        .unwrap();
    assert_eq!(scored(&host).await["id"], id);
    core.close().await;
}

#[tokio::test]
async fn stopping_cancels_computer_search_waiting_for_settings() {
    let dir = tempfile::tempdir().unwrap();
    let host = support::host();
    let core = prepared(dir.path(), &host).await;
    let storage = core.database_for_tests().hold_execution().await.unwrap();
    let search = core.call(
        "bestMove",
        vec![json!([]), json!("max"), json!({"movetime": 50})],
    );
    tokio::pin!(search);
    assert!(
        poll!(&mut search).is_pending(),
        "search is awaiting settings"
    );
    core.call("stopEngine", vec![]).await.unwrap();
    drop(storage);
    assert_eq!(search.await.unwrap_err().said, search::SUPERSEDED);
    core.close().await;
}
