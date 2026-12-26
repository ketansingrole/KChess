pub use kchess_core_testkit::engines::*;

kchess_core_testkit::fake_engine!(env!("CARGO_BIN_EXE_kchess-engine-fake-uci"));

pub mod search {
    use futures_util::future::{BoxFuture, ready};
    use kchess_contracts::check::check;
    use kchess_contracts::error::Result;
    use kchess_contracts::types::BestMoveOptions;
    use kchess_core_engine::engine::search::Search;
    use kchess_domain::misc::constants::EngineLevel;
    use serde_json::Value;

    pub fn options(raw: Value) -> BestMoveOptions {
        check(raw).expect("best move options")
    }

    pub fn best_move(
        search: &Search,
        moves: &[&str],
        level: EngineLevel,
        engine: &str,
        raw: Value,
    ) -> BoxFuture<'static, Result<String>> {
        let moves = moves.iter().map(|mv| mv.to_string()).collect();
        let configured = ready(Ok(engine.to_string()));
        search.best_move_with_settings(moves, level, options(raw), configured)
    }
}

pub mod wire {
    kchess_core_testkit::wire_recordings!();
}

pub mod reviews {
    use kchess_core_engine::engine::review::ReviewSettings;
    pub use kchess_core_testkit::engines::reviews::*;

    pub fn settings(auto: &str, on_battery: bool) -> ReviewSettings {
        settings_for(super::fake_path(), auto, on_battery)
    }
}
