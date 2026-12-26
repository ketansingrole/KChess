use crate::support;

use std::sync::Arc;

use kchess_core_engine::engine::EngineContext;
use kchess_core_engine::engine::managed::Target;
use kchess_core_engine::engine::search::Search;
use kchess_core_engine::engine::status::EngineLocations;
use kchess_domain::misc::constants::EngineLevel;
use serde_json::json;
use support::search::best_move;

#[tokio::test]
#[cfg_attr(
    not(kchess_stockfish),
    ignore = "needs a native Stockfish: set KCHESS_ENGINE_PATH"
)]
async fn bundled_stockfish_answers_a_move_for_the_position() {
    let engine = support::engine("KCHESS_ENGINE_PATH");

    let host = support::host();
    let locations = EngineLocations {
        managed_dir: std::env::temp_dir().join("kchess-no-managed-engine"),
        target: Target::current(),
        bundled: engine,
        variant: std::path::PathBuf::new(),
    };
    let ctx = EngineContext::new(
        host.clone(),
        Arc::new(support::hub(&host)),
        support::scheduler(2, false),
        locations,
    );
    let search = Search::new(ctx);
    let mv = best_move(
        &search,
        &["e2e4"],
        EngineLevel::Max,
        "",
        json!({ "movetime": 200 }),
    )
    .await
    .expect("Stockfish answers");
    assert!(mv.len() == 4 || mv.len() == 5, "a UCI move, got {mv:?}");
    assert!(mv.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    assert_ne!(mv, "e2e4");
    assert!(search.computer_playing(60_000));
    search.stop_engine(true);
}
