use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use kchess_core_base::download::LONGEST_COMPONENT_DOWNLOAD;
use kchess_core_base::test_host::TestHost;
use kchess_core_voice::voice::{Archive, Status, VoiceModel, VoiceModelCache};
use kchess_testkit::loopback::{Reply, serve, trickled};

const NAME: &str = "test-model";

fn zip_of(entries: &[(&str, &[u8])], stored: bool) -> Vec<u8> {
    use zip::write::SimpleFileOptions;
    let method = if stored {
        zip::CompressionMethod::Stored
    } else {
        zip::CompressionMethod::Deflated
    };
    let options = SimpleFileOptions::default().compression_method(method);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .add_directory(format!("{NAME}/"), options)
        .expect("directory");
    for (name, data) in entries {
        writer.start_file(*name, options).expect("start");
        writer.write_all(data).expect("write");
    }
    writer.finish().expect("finish").into_inner()
}

fn model_for(zip: &[u8]) -> VoiceModel {
    VoiceModel {
        name: NAME.into(),
        sha256: kchess_delta::digest(zip),
    }
}

fn cache_in(directory: &Path, base: &str, zip: &[u8]) -> (VoiceModelCache, Arc<TestHost>) {
    let logs = TestHost::new();
    let cache = VoiceModelCache::new(
        logs.clone(),
        Arc::new(kchess_core_store::usage::Unmetered),
        directory.to_path_buf(),
        Archive::Url(format!("{base}/model.zip")),
        model_for(zip),
    );
    (cache, logs)
}

const MODEL_FILE: &[u8] = b"test model";

fn model_zip() -> Vec<u8> {
    zip_of(
        &[
            ("test-model/am/final.mdl", MODEL_FILE),
            ("test-model/conf/model.conf", b"--sample-frequency=16000"),
        ],
        false,
    )
}

fn model_bytes() -> u64 {
    (MODEL_FILE.len() + b"--sample-frequency=16000".len()) as u64
}

fn idle(installed: bool, bytes: u64) -> Status {
    Status {
        installed,
        bytes,
        busy: false,
        progress: None,
    }
}

#[tokio::test]
async fn checks_installation_without_downloading_and_rejects_a_damaged_cache() {
    let zip = model_zip();
    let body = zip.clone();
    let server = serve(move |_| Reply::Bytes(200, Vec::new(), body.clone())).await;
    let directory = tempfile::tempdir().expect("directory");
    let (cache, _) = cache_in(directory.path(), &server.base, &zip);

    assert_eq!(cache.status().await, idle(false, 0));
    assert_eq!(server.requests().len(), 0);
    cache.ensure().await.expect("ensure");
    assert_eq!(cache.status().await, idle(true, model_bytes()));
    assert_eq!(server.requests().len(), 1);

    let file = cache.path().join("am/final.mdl");
    let mut damaged = fs::read(&file).expect("model file");
    *damaged.last_mut().expect("byte") ^= 1;
    fs::write(&file, &damaged).expect("damage");
    assert_eq!(cache.status().await, idle(false, 0));
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_slow_download_that_keeps_moving_past_five_minutes_is_not_given_up() {
    let zip = model_zip();
    let body = zip.clone();
    let server = serve(move |_| trickled(&body, 40, Duration::from_secs(10))).await;
    let directory = tempfile::tempdir().expect("directory");
    let (cache, _) = cache_in(directory.path(), &server.base, &zip);
    let started = tokio::time::Instant::now();
    cache.ensure().await.expect("ensure");
    assert!(started.elapsed() > Duration::from_secs(300));
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_download_that_only_trickles_ends_at_the_limit_and_the_next_one_works() {
    const GAP: Duration = Duration::from_secs(50);
    let zip = model_zip();
    let body = zip.clone();
    let mut downloads = 0;
    let server = serve(move |_| {
        downloads += 1;
        if downloads == 1 {
            trickled(&body, 100, GAP)
        } else {
            Reply::Bytes(200, Vec::new(), body.clone())
        }
    })
    .await;
    let directory = tempfile::tempdir().expect("directory");
    let (cache, _) = cache_in(directory.path(), &server.base, &zip);
    let started = tokio::time::Instant::now();
    let error = cache.ensure().await.expect_err("out of time");
    let took = started.elapsed();
    assert!(error.message.contains("took too long"), "{error:?}");
    assert!(took >= LONGEST_COMPONENT_DOWNLOAD, "{took:?}");
    assert!(took < LONGEST_COMPONENT_DOWNLOAD + GAP, "{took:?}");
    assert_eq!(cache.status().await, idle(false, 0));

    cache.ensure().await.expect("ensure");
    assert_eq!(cache.status().await, idle(true, model_bytes()));
    assert_eq!(server.requests().len(), 2);
}
