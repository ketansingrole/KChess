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
    core.close().await;
    drop(core);
    let core = open(&dir, "http://127.0.0.1:9");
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
    let game = json!({
        "id": "Played02", "source": "board", "startedAt": 1, "updatedAt": 2, "white": "A",
        "black": "B", "result": "1-0", "reason": "mate", "timeControl": "-",
        "finished": true, "setup": { "variant": "standard", "fen": START },
        "moves": ["f2f3", "e7e5", "g2g4", "d8h4"],
    });
    if let Some(stage) = kchess_host::env::var("KCHESS_TEST_ARCHIVE_EXIT") {
        let path = std::env::current_dir().unwrap().join("profile");
        std::fs::create_dir(&path).unwrap();
        let core = Core::open(Config::new(path), TestHost::new()).unwrap();
        if stage == "before" {
            core.database_for_tests()
                .write::<()>(|c| {
                    let transaction = c.db.unchecked_transaction().unwrap();
                    kchess_core_store::store::library::write_game(
                        &transaction,
                        &serde_json::from_value(game.clone()).unwrap(),
                    )?;
                    std::process::exit(71)
                })
                .unwrap();
        }
        core.call("saveArchivedGame", vec![game.clone()])
            .await
            .unwrap();
        std::process::exit(72)
    }
    for (stage, code, count) in [("before", 71, 0), ("after", 72, 1)] {
        let dir = tempfile::tempdir().unwrap();
        let status = tokio::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "facade_effects::a_finished_game_saved_again_after_a_lost_answer_is_kept_once",
            ])
            .current_dir(dir.path())
            .env("KCHESS_TEST_ARCHIVE_EXIT", stage)
            .status()
            .await
            .unwrap();
        assert_eq!(status.code(), Some(code));
        let core = Core::open(Config::new(dir.path().join("profile")), TestHost::new()).unwrap();
        let initial = core.call("library", vec![]).await.unwrap();
        assert_eq!(initial["games"].as_array().unwrap().len(), count);
        core.call("saveArchivedGame", vec![game.clone()])
            .await
            .unwrap();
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
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_retried_after_reopening_the_profile_keeps_one_score() {
    let dir = tempfile::tempdir().unwrap();
    let run = json!({"kind":"storm","variant":"3min","score":12,"detail":{},"key":"attempt-1"});
    let first = open(&dir, "http://127.0.0.1:9");
    let saved = first.call("saveRun", vec![run.clone()]).await.unwrap();
    first.close().await;
    drop(first);
    let second = open(&dir, "http://127.0.0.1:9");
    assert_eq!(second.call("saveRun", vec![run]).await.unwrap(), saved);
    let summary = second
        .call("runSummary", vec![json!("storm")])
        .await
        .unwrap();
    assert_eq!(summary["total"], 1);
    assert_eq!(summary["best"]["3min"]["score"], 12);
    second.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_puzzle_set_outlives_the_database_and_reads_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let rows: Vec<_> = (0..12)
        .map(|index| kchess_core::puzzles::queries::DbPuzzle {
            id: format!("set{index:02}"),
            fen: START.into(),
            moves: "e2e4 e7e5 g1f3".into(),
            rating: 1500.,
            plays: Some(10.),
            themes: "fork".into(),
            openings: String::new(),
            game_id: String::new(),
        })
        .collect();
    kchess_core::puzzles::write_database(dir.path(), &rows).unwrap();
    let first = open(&dir, "http://127.0.0.1:9");
    let query = json!({ "theme": "fork", "count": 10 });
    let made = first
        .call("puzzleSetMake", vec![json!("set-1"), query.clone()])
        .await
        .unwrap();
    assert_eq!(made["puzzles"], 10);
    let puzzles = first
        .call("puzzleSetPuzzles", vec![json!("set-1")])
        .await
        .unwrap();
    let answer = json!({ "set": "set-1", "round": 1, "place": 0, "solved": true, "ms": 900 });
    for _ in 0..2 {
        let set = first
            .call("puzzleSetAnswer", vec![answer.clone()])
            .await
            .unwrap();
        assert_eq!(set["rounds"][0]["answered"], 1, "sent again, counted once");
    }
    first.call("puzzleDbDelete", vec![]).await.unwrap();
    assert!(
        first
            .call("puzzleSetMake", vec![json!("set-2"), query])
            .await
            .is_err()
    );
    first.close().await;
    drop(first);
    let second = open(&dir, "http://127.0.0.1:9");
    let sets = second.call("puzzleSets", vec![]).await.unwrap();
    assert_eq!(sets.as_array().map(Vec::len), Some(1));
    assert_eq!(sets[0]["rounds"][0]["ms"], 900);
    let kept = second
        .call("puzzleSetPuzzles", vec![json!("set-1")])
        .await
        .unwrap();
    assert_eq!(kept, puzzles);
    second.close().await;
}

fn files(dir: &std::path::Path) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
    let mut found = std::collections::BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.insert(path.clone(), std::fs::read(&path).unwrap());
        }
    }
    found
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_profile_from_a_newer_release_is_refused_and_left_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let core = open(&dir, "http://127.0.0.1:9");
    core.call("library", vec![])
        .await
        .expect("the profile is made");
    core.close().await;
    drop(core);
    {
        let db = rusqlite::Connection::open(dir.path().join("kchess.db")).unwrap();
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        db.execute_batch(&format!(
            "PRAGMA user_version = {}; PRAGMA wal_checkpoint(TRUNCATE);",
            version + 1
        ))
        .unwrap();
    }
    let before = files(dir.path());

    let config = Config {
        test: Some(TestSwitches {
            lichess_origin: Some("http://127.0.0.1:9".to_string()),
            ..TestSwitches::default()
        }),
        ..Config::new(dir.path().to_path_buf())
    };
    let core = Arc::new(Core::open(config, TestHost::new()).expect("the core starts"));
    let newer = "This profile was used by a newer KChess. Update KChess to open it.";
    let read = core.call("library", vec![]).await.expect_err("a read");
    assert_eq!(read.message, newer);
    let game = json!({
        "id": "Played03", "source": "board", "startedAt": 1, "updatedAt": 2, "white": "A",
        "black": "B", "result": "*", "reason": "-", "timeControl": "-",
        "finished": false, "setup": { "variant": "standard", "fen": START }, "moves": [],
    });
    let write = core
        .call("saveArchivedGame", vec![game])
        .await
        .expect_err("a write");
    assert_eq!(write.message, newer);
    core.close().await;
    assert_eq!(
        files(dir.path()),
        before,
        "the newer profile was written to"
    );
}
