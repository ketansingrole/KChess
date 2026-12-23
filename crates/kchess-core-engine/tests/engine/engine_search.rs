use crate::support;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use kchess_core_engine::engine::search::{SUPERSEDED, Search};
use kchess_domain::misc::constants::EngineLevel;
use serde_json::json;
use support::{context, fake_path, host, log_path, received, scheduler, wait_until};

fn search_with(mode: &str, battery: bool, log: &Path) -> (Search, Arc<support::Recording>) {
    let host = host();
    let ctx = context(&host, scheduler(4, battery), mode, log);
    (Search::new(ctx), host)
}

#[tokio::test]
async fn best_move_sends_the_level_options_and_the_position() {
    let log = log_path("best-move");
    let (search, _) = search_with("search", false, &log);
    for level in [EngineLevel::Casual, EngineLevel::Max] {
        let mv = search
            .best_move(
                json!(["e2e4"]),
                level,
                &fake_path(),
                json!({ "movetime": 100 }),
            )
            .await
            .expect("a move");
        assert_eq!(mv, "e2e4", "{level:?}");
    }
    let lines = received(&log);
    assert!(
        lines
            .iter()
            .any(|line| line == "position startpos moves e2e4")
    );
    assert!(lines.iter().any(|line| line == "go movetime 100"));
    assert!(
        lines
            .iter()
            .any(|line| line == "setoption name Threads value 4")
    );
    assert!(
        lines
            .iter()
            .any(|line| line == "setoption name Hash value 64")
    );
    assert!(
        lines
            .iter()
            .any(|line| line == "setoption name UCI_Chess960 value false")
    );
    assert!(
        lines
            .iter()
            .any(|line| line == "setoption name UCI_LimitStrength value true")
    );
    assert!(
        lines
            .iter()
            .any(|line| line == "setoption name UCI_Elo value 1350")
    );
    assert!(
        lines
            .iter()
            .any(|line| line == "setoption name Skill Level value 20")
    );
}

#[tokio::test]
async fn invalid_moves_are_refused_before_any_engine_starts() {
    let log = log_path("invalid");
    let (search, _) = search_with("search", false, &log);
    let error = search
        .best_move(json!(["e2e5"]), EngineLevel::Max, &fake_path(), json!({}))
        .await
        .expect_err("an illegal move");
    assert_eq!(error.message, "Invalid computer position or move history.");
    assert!(received(&log).is_empty(), "no engine was started");
}

#[tokio::test]
async fn trusted_engine_paths_are_forgotten_on_reset() {
    let log = log_path("trust");
    let (search, _) = search_with("search", false, &log);
    let path = Path::new("/opt/engines/stockfish");
    assert!(!search.is_trusted_engine_path(path));
    search.trust_engine_path(path);
    assert!(search.is_trusted_engine_path(path));
    search.reset_engine();
    assert!(!search.is_trusted_engine_path(path));
}

#[tokio::test]
async fn a_new_search_supersedes_the_running_one_and_stops_its_engine() {
    let log = log_path("superseded");
    let (search, _) = search_with("search", false, &log);
    let first = tokio::spawn(search.best_move(
        json!(["e2e4"]),
        EngineLevel::Max,
        &fake_path(),
        json!({ "movetime": 5000 }),
    ));
    wait_until(
        Duration::from_secs(10),
        "the first search to reach the engine",
        || {
            received(&log)
                .iter()
                .any(|line| line == "go movetime 5000")
                .then_some(())
        },
    )
    .await;
    let second = search
        .best_move(
            json!(["e2e4"]),
            EngineLevel::Max,
            &fake_path(),
            json!({ "movetime": 50 }),
        )
        .await
        .expect("the newer search completes");
    assert_eq!(second, "e2e4");
    let superseded = first
        .await
        .expect("the task finishes")
        .expect_err("superseded");
    assert_eq!(superseded.said, SUPERSEDED);
    assert!(superseded.aborted, "a superseded search is a cancellation");
    assert!(
        received(&log).iter().any(|line| line == "stop"),
        "the engine was told to stop the superseded search"
    );
}

#[tokio::test]
async fn windows_play_their_own_computer_games_side_by_side() {
    let log = log_path("windows");
    let (search, _) = search_with("search", false, &log);

    let in_window = |connection: u64, movetime: u64| {
        let search = search.clone();
        let mut asked = Box::pin(kchess_core_base::connection::scope(
            connection,
            async move {
                search
                    .best_move(
                        json!(["e2e4"]),
                        EngineLevel::Max,
                        &fake_path(),
                        json!({ "movetime": movetime }),
                    )
                    .await
            },
        ));
        let mut first_poll = std::task::Context::from_waker(futures_util::task::noop_waker_ref());
        assert!(
            asked.as_mut().poll(&mut first_poll).is_pending(),
            "the search is asked for"
        );
        tokio::spawn(asked)
    };
    let first = in_window(2, 400);
    wait_until(
        Duration::from_secs(10),
        "the first window's search to reach the engine",
        || {
            received(&log)
                .iter()
                .any(|line| line == "go movetime 400")
                .then_some(())
        },
    )
    .await;
    let second = in_window(3, 50);

    search.stop_connection(3);
    assert_eq!(
        first
            .await
            .expect("joined")
            .expect("the first window's move"),
        "e2e4"
    );
    let stopped = second.await.expect("joined").expect_err("stopped");
    assert_eq!(stopped.said, SUPERSEDED);
    assert!(stopped.aborted);
    assert_eq!(
        in_window(3, 50)
            .await
            .expect("joined")
            .expect("the second window's next move"),
        "e2e4"
    );
}

#[tokio::test]
async fn castling_reaches_the_engine_in_the_notation_of_its_mode() {
    let line = json!([
        "e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6", "e1h1", "f8c5"
    ]);
    let log = log_path("castling-standard");
    let (search, _) = search_with("search", false, &log);
    search
        .best_move(
            line.clone(),
            EngineLevel::Max,
            &fake_path(),
            json!({ "movetime": 100 }),
        )
        .await
        .expect("a move");
    assert!(
        received(&log)
            .iter()
            .any(|line| line == "position startpos moves e2e4 e7e5 g1f3 b8c6 f1c4 g8f6 e1g1 f8c5")
    );
    let log = log_path("castling-chess960");
    let (search, _) = search_with("search", false, &log);
    let mut typed = line;
    typed[6] = json!("e1g1");
    search
        .best_move(
            typed,
            EngineLevel::Max,
            &fake_path(),
            json!({ "movetime": 100, "chess960": true }),
        )
        .await
        .expect("a move");
    assert!(
        received(&log)
            .iter()
            .any(|line| line == "position startpos moves e2e4 e7e5 g1f3 b8c6 f1c4 g8f6 e1h1 f8c5")
    );
}

const HUMAN_MODEL: &[u8] = include_bytes!("../../src/human_model/tiny.onnx");

#[tokio::test]
async fn a_player_of_a_rating_is_played_by_the_model_once_it_is_installed() {
    use kchess_core_base::meter::Unmetered;
    use kchess_core_engine::human_model::{HumanModel, ModelFile};
    use kchess_testkit::loopback::{Reply, serve};
    use sha2::{Digest as _, Sha256};

    let log = log_path("human-model");
    let (search, host) = search_with("search", false, &log);
    let served = serve(|_| Reply::Bytes(200, Vec::new(), HUMAN_MODEL.to_vec())).await;
    let folder = tempfile::tempdir().unwrap();
    let model = HumanModel::new(
        host,
        Arc::new(Unmetered),
        folder.path().to_path_buf(),
        ModelFile {
            url: format!("{}/maia", served.base),
            bytes: HUMAN_MODEL.len() as u64,
            sha256: Sha256::digest(HUMAN_MODEL)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        },
    );
    search.use_human_model(model.clone());
    let play = |options| search.human_move(json!([]), 1000, &fake_path(), options);
    let searched = || {
        received(&log)
            .iter()
            .filter(|line| line.starts_with("go "))
            .count()
    };
    play(json!({ "movetime": 50 })).await.expect("the engine");
    assert_eq!(searched(), 1, "no model yet");
    model.install().await.expect("installs");
    play(json!({ "movetime": 50 })).await.expect("the model");
    assert_eq!(searched(), 1, "the engine was not asked");
    play(json!({ "movetime": 50, "chess960": true }))
        .await
        .expect("the engine");
    assert_eq!(searched(), 2, "the model knows standard chess only");
}
