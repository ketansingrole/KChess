use std::path::Path;
use std::sync::Arc;

use kchess_core::{Config, Core};
use kchess_core_base::test_host::TestHost;
use serde_json::json;

fn open(dir: &Path, host: &Arc<TestHost>) -> Arc<Core> {
    Arc::new(Core::open(Config::new(dir.to_path_buf()), host.clone()).expect("the profile opens"))
}

fn left_in(dir: &Path) -> Vec<String> {
    let mut left: Vec<String> = std::fs::read_dir(dir)
        .expect("the profile")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    left
}

#[tokio::test]
async fn deleting_all_data_erases_the_profile_before_the_core_closes() {
    let dir = tempfile::tempdir().expect("profile");
    let host = TestHost::new();
    let core = open(dir.path(), &host);
    core.call("addAccount", vec![json!("Alice")])
        .await
        .expect("an account");
    std::fs::create_dir_all(dir.path().join("logs")).expect("logs");
    std::fs::write(dir.path().join("logs/app.log"), "a line").expect("a log");
    core.call("deleteAllData", Vec::new())
        .await
        .expect("deleted");
    assert_eq!(
        left_in(dir.path()),
        ["delete-all-data", "profile.lock"],
        "erased before KChess quits, the mark kept for the close to finish"
    );
    std::fs::write(dir.path().join("written-while-quitting"), "late").expect("a late file");
    core.close().await;
    assert_eq!(left_in(dir.path()), ["profile.lock"]);

    let core = open(dir.path(), &host);
    let data = core.call("loadData", Vec::new()).await.expect("the data");
    assert_eq!(data["accounts"], json!([]));
    core.close().await;
}

#[tokio::test]
async fn a_profile_nobody_asked_to_delete_keeps_its_data() {
    let dir = tempfile::tempdir().expect("profile");
    let host = TestHost::new();
    let core = open(dir.path(), &host);
    core.call("addAccount", vec![json!("Alice")])
        .await
        .expect("an account");
    core.close().await;
    let core = open(dir.path(), &host);
    let data = core.call("loadData", Vec::new()).await.expect("the data");
    assert_eq!(data["accounts"][0]["username"], json!("Alice"));
    core.close().await;
}

#[tokio::test]
async fn deleting_all_data_removes_the_earlier_database_it_would_import_again() {
    let earlier = tempfile::tempdir().expect("the earlier home");
    let legacy = earlier.path().join("kchess.db");
    rusqlite::Connection::open(&legacy)
        .and_then(|connection| {
            connection.execute_batch(
                "CREATE TABLE lichess_accounts (username TEXT, auth_kind TEXT, last_synced_at INTEGER);
                 INSERT INTO lichess_accounts VALUES ('Carol', 'oauth', 5);",
            )
        })
        .expect("the earlier database");
    let dir = tempfile::tempdir().expect("profile");
    let config = Config {
        legacy_database_path: Some(legacy.clone()),
        ..Config::new(dir.path().to_path_buf())
    };
    let host = TestHost::new();
    let opened = |config: &Config| {
        Arc::new(Core::open(config.clone(), host.clone()).expect("the profile opens"))
    };
    let core = opened(&config);
    let data = core.call("loadData", Vec::new()).await.expect("the data");
    assert_eq!(data["accounts"][0]["username"], json!("Carol"));
    core.call("deleteAllData", Vec::new())
        .await
        .expect("deleted");
    assert!(
        !legacy.exists(),
        "the earlier database is deleted with the rest"
    );
    core.close().await;

    let core = opened(&config);
    let data = core.call("loadData", Vec::new()).await.expect("the data");
    assert_eq!(
        data["accounts"],
        json!([]),
        "nothing comes back on the next start"
    );
    core.close().await;
}
