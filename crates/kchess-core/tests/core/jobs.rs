use std::sync::Arc;
use std::time::Duration;

use kchess_core::{Config, Core};
use serde_json::{Value, json};

use crate::fixtures::{self, Reply};
use crate::support::{self, open_against, until};

async fn job(core: &Core, kind: &str) -> Option<Value> {
    let jobs = core
        .call("watchJobs", vec![])
        .await
        .expect("lists the jobs");
    jobs["value"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|job| job["kind"] == kind)
        .cloned()
}

#[tokio::test]
async fn a_puzzle_download_is_a_job_that_stops_when_cancelled_by_its_id() {
    let profile = tempfile::tempdir().unwrap();
    let lichess = fixtures::serve(|_| Reply::Hang).await;
    let (core, _) = open_against(profile.path(), &lichess.base);
    let installing = {
        let core = Arc::clone(&core);
        tokio::spawn(async move { core.call("puzzleDbInstall", vec![]).await })
    };
    until("the download to start", || !lichess.requests().is_empty()).await;
    let running = job(&core, "puzzleDbDownload").await.expect("listed");
    assert_eq!(running["phase"]["state"], "running");
    assert_eq!(running["cancellable"], json!(true));
    assert_eq!(
        core.call("cancelJob", vec![running["id"].clone()])
            .await
            .expect("cancels"),
        json!(true)
    );
    tokio::time::timeout(Duration::from_secs(10), installing)
        .await
        .expect("the download stops")
        .expect("joins")
        .expect("a cancelled download answers its status");
    let ended = job(&core, "puzzleDbDownload").await.expect("listed");
    assert_eq!(ended["phase"]["state"], "cancelled");
    core.close().await;
}

#[tokio::test]
async fn an_account_sync_is_listed_as_a_job_that_cannot_be_cancelled() {
    let profile = tempfile::tempdir().unwrap();
    let core =
        Core::open(Config::new(profile.path().to_path_buf()), support::host()).expect("opens");
    core.call("syncGames", vec![])
        .await
        .expect("nothing to sync");
    let synced = job(&core, "accountSync").await.expect("listed");
    assert_eq!(synced["phase"]["state"], "finished");
    assert_eq!(synced["cancellable"], json!(false));
    assert_eq!(
        core.call("cancelJob", vec![synced["id"].clone()])
            .await
            .expect("answers"),
        json!(false)
    );
    core.close().await;
}
