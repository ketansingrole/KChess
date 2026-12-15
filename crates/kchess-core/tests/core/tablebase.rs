use std::path::{Path, PathBuf};
use std::sync::Arc;

use kchess_core::{Config, Core, TestSwitches};
use kchess_core_store::tablebase::{FILES, TableFile, parse_files};
use serde_json::json;

use crate::fixtures::{self, Reply};
use crate::support;

const KQVK_WIN: &str = "7k/8/6K1/8/8/8/8/1Q6 w - - 0 1";

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../kchess-core-store/src/tablebase/fixtures")
}

fn fixture_tables() -> Vec<TableFile> {
    parse_files(FILES)
        .unwrap()
        .into_iter()
        .filter(|file| file.name.starts_with("KQvK.") || file.name.starts_with("KRvK."))
        .collect()
}

#[tokio::test]
async fn the_core_answers_a_covered_tablebase_lookup_from_the_tables_on_disk() {
    let profile = tempfile::tempdir().unwrap();
    install_samples(profile.path());
    let lichess = fixtures::serve(|_| Reply::Text(404, "text/plain", String::new())).await;
    let host = support::host();
    let config = Config {
        test: Some(TestSwitches {
            lichess_origin: Some(lichess.base.clone()),
            ..TestSwitches::default()
        }),
        ..Config::new(profile.path().to_path_buf())
    };
    let core = Arc::new(Core::open(config, host.clone()).expect("opens"));

    let status = core.call("tablebaseStatus", vec![]).await.expect("status");
    assert_eq!(status["files"], 4);
    assert_eq!(status["totalFiles"], 290);
    assert_eq!(status["installed"], false);
    assert_eq!(status["pieces"], 5);

    core.call("resumeOnline", vec![])
        .await
        .expect("no game is live");
    let found = core
        .call("positionLookup", vec![json!("tablebase"), json!(KQVK_WIN)])
        .await
        .expect("looks up");
    assert_eq!(found["category"], "win");
    assert_eq!(found["moves"][0]["category"], "loss");
    assert!(
        lichess.requests().is_empty(),
        "asked Lichess: {:?}",
        lichess.requests()
    );
    core.call(
        "positionLookup",
        vec![
            json!("tablebase"),
            json!(KQVK_WIN),
            json!({ "variant": "antichess" }),
        ],
    )
    .await
    .expect_err("this Lichess has no tablebase");
    let asked_of_lichess: Vec<String> = lichess
        .requests()
        .iter()
        .map(|request| request.path().to_string())
        .collect();
    assert_eq!(asked_of_lichess, ["/tablebase/antichess"]);

    let deleted = core.call("tablebaseDelete", vec![]).await.expect("deletes");
    assert_eq!(deleted["files"], 0);
    assert!(!profile.path().join("tablebases").exists());
    core.call("tablebaseCancel", vec![])
        .await
        .expect("nothing to cancel");
    core.close().await;
}

#[tokio::test]
async fn your_endgames_list_the_wins_your_moves_gave_away() {
    let profile = tempfile::tempdir().unwrap();
    let host = support::host();
    let core = Core::open(Config::new(profile.path().to_path_buf()), host).expect("opens");
    core.call("gameDbStatus", vec![]).await.expect("status");
    let games = [
        (
            "white-slip",
            "8/8/8/8/8/8/1k6/R3K3 w - - 0 1",
            ["a1a2", "b2a2"].as_slice(),
            1,
        ),
        (
            "white-safe",
            "8/8/8/8/8/8/1k6/R3K3 w - - 0 1",
            ["a1a8"].as_slice(),
            2,
        ),
        (
            "black-slip",
            "8/8/8/8/8/8/1K6/r3k3 b - - 0 1",
            ["a1a2", "b2a2"].as_slice(),
            3,
        ),
    ];
    for (id, fen, moves, day) in games {
        let (white, black) = if fen.contains(" w ") {
            ("You", "Stockfish")
        } else {
            ("Stockfish", "You")
        };
        let started = 1_761_091_200_000_i64 + day * 86_400_000;
        core.call(
            "saveArchivedGame",
            vec![json!({
                "id": id, "source": "computer", "startedAt": started, "updatedAt": started,
                "white": white, "black": black, "result": "1/2-1/2", "reason": "insufficient",
                "timeControl": "-", "finished": true,
                "setup": { "variant": "standard", "fen": fen }, "moves": moves,
            })],
        )
        .await
        .expect("saves the game");
    }
    core.own_games_settled_for_tests().await;
    core.call("resumeOnline", vec![])
        .await
        .expect("no game is live");

    let none = core
        .call("gameDbYourEndgames", vec![])
        .await
        .expect("answers");
    assert_eq!(none, json!({ "tables": false, "games": 0, "endgames": [] }));

    install_samples(profile.path());
    let found = core
        .call("gameDbYourEndgames", vec![])
        .await
        .expect("answers");
    assert_eq!(
        (&found["tables"], &found["games"]),
        (&json!(true), &json!(3))
    );
    let read: Vec<(String, String, String, String, String, String)> = found["endgames"]
        .as_array()
        .expect("endgames")
        .iter()
        .map(|endgame| {
            let text = |key: &str| endgame[key].as_str().expect(key).to_string();
            (
                text("side"),
                text("goal"),
                text("san"),
                text("became"),
                text("material"),
                text("opponent"),
            )
        })
        .collect();
    let row = |side: &str, san: &str| {
        (
            side.to_string(),
            "win".to_string(),
            san.to_string(),
            "draw".to_string(),
            "KR vs K".to_string(),
            "Stockfish".to_string(),
        )
    };
    assert_eq!(read, [row("black", "Ra2+"), row("white", "Ra2+")]);
    assert_eq!(
        found["endgames"][1]["fen"],
        "8/8/8/8/8/8/1k6/R3K3 w - - 0 1"
    );
    assert_eq!(found["endgames"][1]["number"], 1);
    core.close().await;
}

async fn job_phase(core: &Core) -> Option<String> {
    let jobs = core
        .call("watchJobs", vec![])
        .await
        .expect("lists the jobs");
    jobs["value"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|job| job["kind"] == "tablebaseDownload")
        .map(|job| job["phase"]["state"].as_str().expect("a state").to_string())
}

#[tokio::test]
async fn a_tablebase_download_is_a_job_that_can_be_cancelled_by_its_id() {
    let profile = tempfile::tempdir().unwrap();
    install_samples(profile.path());
    let lichess = fixtures::serve(|_| Reply::Hang).await;
    let host = support::host();
    let config = Config {
        test: Some(TestSwitches {
            lichess_origin: Some(lichess.base.clone()),
            ..TestSwitches::default()
        }),
        ..Config::new(profile.path().to_path_buf())
    };
    let core = Arc::new(Core::open(config, host.clone()).expect("opens"));
    assert_eq!(job_phase(&core).await, None);

    let installing = {
        let core = Arc::clone(&core);
        tokio::spawn(async move { core.call("tablebaseInstall", vec![]).await })
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while lichess.requests().is_empty() {
            tokio::task::yield_now().await;
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the download starts");
    assert_eq!(job_phase(&core).await.as_deref(), Some("running"));

    let jobs = core
        .call("watchJobs", vec![])
        .await
        .expect("lists the jobs");
    let id = jobs["value"][0]["id"].clone();
    assert_eq!(
        core.call("cancelJob", vec![id.clone()])
            .await
            .expect("cancels"),
        json!(true)
    );
    tokio::time::timeout(std::time::Duration::from_secs(10), installing)
        .await
        .expect("the download stops")
        .expect("joins")
        .expect("a cancelled download answers its status");
    assert_eq!(job_phase(&core).await.as_deref(), Some("cancelled"));
    assert_eq!(
        core.call("cancelJob", vec![id]).await.expect("answers"),
        json!(false)
    );

    let phases: Vec<String> = host
        .named("jobs:revised")
        .iter()
        .filter_map(|revised| {
            revised["value"][0]["phase"]["state"]
                .as_str()
                .map(String::from)
        })
        .collect();
    assert_eq!(phases.first().map(String::as_str), Some("queued"));
    assert_eq!(phases.last().map(String::as_str), Some("cancelled"));
    assert!(phases.iter().any(|phase| phase == "cancelling"));
    core.close().await;
    for file in fixture_tables() {
        assert_eq!(
            std::fs::read(profile.path().join("tablebases").join(&file.name)).unwrap(),
            std::fs::read(fixtures_dir().join(&file.name)).unwrap(),
            "{}",
            file.name
        );
    }
}

fn install_samples(profile: &Path) {
    let folder = profile.join("tablebases");
    std::fs::create_dir_all(&folder).unwrap();
    for file in fixture_tables() {
        std::fs::copy(fixtures_dir().join(&file.name), folder.join(&file.name)).unwrap();
    }
}
