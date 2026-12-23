use std::sync::Arc;

use kchess_core_base::meter::Unmetered;
use kchess_domain::games::human_model::position;
use kchess_testkit::loopback::{Reply, serve};

use super::*;
use crate::test_host::TestHost;

const TINY: &[u8] = include_bytes!("tiny.onnx");
const TINY_SHA256: &str = "bf28292815534f8e4083af26c7c0acb9c0c9c42386691225845db0a1fb63c7d9";

fn model(directory: &Path, url: String) -> HumanModel {
    HumanModel::new(
        TestHost::quiet(),
        Arc::new(Unmetered),
        folder(directory),
        ModelFile {
            url,
            bytes: TINY.len() as u64,
            sha256: TINY_SHA256.into(),
        },
    )
}

#[tokio::test]
async fn a_downloaded_model_answers_for_the_rating_asked_and_is_gone_once_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let served = serve(|_| Reply::Bytes(200, Vec::new(), TINY.to_vec())).await;
    let model = model(dir.path(), format!("{}/maia", served.base));
    let start = || position(None, &[]).unwrap();
    assert_eq!(model.chances(start(), 1500).await, None);

    let status = model.install().await.expect("downloads");
    assert!(status.installed && !status.busy);
    let low = model.chances(start(), 1000).await.expect("answers");
    let high = model.chances(start(), 2200).await.expect("answers");
    assert_eq!((low.len(), low[0].san.as_str()), (20, "e4"));
    assert_eq!(high[0].san, "d4");
    model.install().await.expect("already here");
    assert_eq!(served.requests().len(), 1);

    let status = model.delete().await.expect("deletes");
    assert!(!status.installed);
    assert_eq!(model.chances(start(), 1500).await, None);
}

#[tokio::test]
async fn a_file_that_is_not_the_pinned_one_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut changed = TINY.to_vec();
    changed[TINY.len() / 2] ^= 1;
    let served = serve(move |_| Reply::Bytes(200, Vec::new(), changed.clone())).await;
    let model = model(dir.path(), format!("{}/maia", served.base));
    let refused = model.install().await.expect_err("another file");
    assert_eq!(refused.said, WORDS.mismatch);
    assert!(!model.status().await.installed);
}
