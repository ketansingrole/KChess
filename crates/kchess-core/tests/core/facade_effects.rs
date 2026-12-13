use std::sync::Arc;

use kchess_core::{Config, Core, TestSwitches};
use kchess_core_base::test_host::TestHost;
use serde_json::json;

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn open(dir: &tempfile::TempDir, origin: &str) -> Arc<Core> {
    let config = Config {
        test: Some(TestSwitches {
            lichess_origin: Some(origin.to_string()),
            ..TestSwitches::default()
        }),
        ..Config::new(dir.path().to_path_buf())
    };
    Arc::new(Core::open(config, TestHost::new()).expect("the profile opens"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cleared_runs_and_a_removed_game_are_gone() {
    let dir = tempfile::tempdir().unwrap();
    let core = open(&dir, "http://127.0.0.1:9");
    let run = json!({ "kind": "storm", "variant": "3min", "score": 12, "detail": {} });
    core.call("saveRun", vec![run]).await.unwrap();
    let total =
        || async { core.call("runSummary", vec![json!("storm")]).await.unwrap()["total"].clone() };
    assert_eq!(total().await, json!(1));
    core.call("clearRuns", vec![json!("storm")]).await.unwrap();
    assert_eq!(total().await, json!(0));

    let game = json!({
        "id": "Played01", "source": "board", "startedAt": 1, "updatedAt": 2, "white": "A",
        "black": "B", "result": "*", "reason": "-", "timeControl": "-",
        "finished": false, "setup": { "variant": "standard", "fen": START },
        "moves": ["e2e4"],
    });
    core.call("saveArchivedGame", vec![game]).await.unwrap();
    let games = || async {
        core.call("library", vec![]).await.unwrap()["games"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(games().await, 1);
    core.call("removeArchivedGame", vec![json!("Played01")])
        .await
        .unwrap();
    assert_eq!(games().await, 0);
    core.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_finished_game_saved_again_after_a_lost_answer_is_kept_once() {
    let dir = tempfile::tempdir().unwrap();
    let core = open(&dir, "http://127.0.0.1:9");
    let game = json!({
        "id": "Played02", "source": "board", "startedAt": 1, "updatedAt": 2, "white": "A",
        "black": "B", "result": "1-0", "reason": "mate", "timeControl": "-",
        "finished": true, "setup": { "variant": "standard", "fen": START },
        "moves": ["f2f3", "e7e5", "g2g4", "d8h4"],
    });
    core.call("saveArchivedGame", vec![game.clone()])
        .await
        .unwrap();
    core.call("saveArchivedGame", vec![game]).await.unwrap();
    let library = core.call("library", vec![]).await.unwrap();
    let kept: Vec<_> = library["games"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|kept| kept["id"] == "Played02")
        .collect();
    assert_eq!(kept.len(), 1);
    core.close().await;
}
