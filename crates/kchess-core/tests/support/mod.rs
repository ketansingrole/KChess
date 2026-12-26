#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;

use kchess_core::{Config, Core, TestSwitches};
use serde_json::{Value, json};

pub use kchess_core_testkit::engines::*;
#[allow(
    unused_imports,
    reason = "each test binary that includes this module uses part of it"
)]
pub use kchess_core_testkit::store;

kchess_core_testkit::fake_engine!(env!("CARGO_BIN_EXE_kchess-fake-uci"));

pub mod wire {
    kchess_core_testkit::wire_recordings!();
}

pub fn save_engine_path(core: &Core, path: &str) {
    use kchess_core_store::store::games;
    let database = core.database_for_tests();
    let mut settings = database
        .read(|c| games::get_settings(c.db))
        .expect("settings")
        .into_inner();
    settings.core.engine_path = path.to_string();
    let settings = kchess_contracts::types::Settings::new(settings).expect("checked settings");
    database
        .write(|c| games::save_settings(c.db, &settings))
        .expect("save settings");
}

pub fn open_against(profile: &Path, base: &str) -> (Arc<Core>, Arc<Recording>) {
    let host = host();
    let config = Config {
        test: Some(TestSwitches {
            lichess_origin: Some(base.to_string()),
            ..TestSwitches::default()
        }),
        ..Config::new(profile.to_path_buf())
    };
    (
        Arc::new(Core::open(config, host.clone()).expect("opens")),
        host,
    )
}

pub async fn check_no_game_is_live(core: &Core) {
    core.call("resumeOnline", vec![])
        .await
        .expect("no game is live");
}

pub async fn import(core: &Core, files: &Path, name: &str, pgn: &str) -> String {
    let path = files.join(format!("{name}.pgn"));
    std::fs::write(&path, pgn).expect("writes");
    let imported = core
        .call(
            "gameDbImport",
            vec![json!(path.to_string_lossy()), Value::Null, json!(name)],
        )
        .await
        .expect("imports");
    imported["database"]["id"].as_str().expect("an id").into()
}

pub fn leftovers(profile: &Path) -> Vec<String> {
    std::fs::read_dir(profile.join("databases"))
        .map(|entries| {
            entries
                .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
                .filter(|name| {
                    !name.ends_with(".kdb") && !name.ends_with("-wal") && !name.ends_with("-shm")
                })
                .collect()
        })
        .unwrap_or_default()
}
