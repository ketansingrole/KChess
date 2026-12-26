use std::future::Future;
use std::io::{Cursor, Write};
use std::pin::Pin;
use std::sync::{Arc, Mutex, mpsc};
use std::task::Poll;

use kchess_contracts::CoreEvent;
use kchess_contracts::voice::Phase;
use kchess_core::{Config, Core, Host, Level, TestSwitches, TestVoiceModel};
use kchess_core_base::test_host::TestHost;
use serde_json::{Value, json};

const NAME: &str = "test-model";
const MODEL_FILE: &[u8] = b"test model";
const CONF: &[u8] = b"--sample-frequency=16000";

fn model_zip() -> Vec<u8> {
    let options = zip::write::SimpleFileOptions::default();
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .add_directory(format!("{NAME}/"), options)
        .expect("directory");
    for (name, data) in [
        ("test-model/am/final.mdl", MODEL_FILE),
        ("test-model/conf/model.conf", CONF),
    ] {
        writer.start_file(name, options).expect("start");
        writer.write_all(data).expect("write");
    }
    writer.finish().expect("finish").into_inner()
}

fn with_model(dir: &std::path::Path, archive: &std::path::Path, sha256: &str) -> Config {
    Config {
        test: Some(TestSwitches {
            voice_model: Some(TestVoiceModel {
                archive: archive.to_path_buf(),
                name: NAME.into(),
                sha256: sha256.into(),
            }),
            ..TestSwitches::default()
        }),
        ..Config::new(dir.to_path_buf())
    }
}

#[tokio::test]
async fn the_core_downloads_the_model_and_reports_its_progress() {
    let fixtures = tempfile::tempdir().expect("fixtures");
    let zip = model_zip();
    let archive = fixtures.path().join("model.zip");
    std::fs::write(&archive, &zip).expect("archive");
    let digest = kchess_delta::digest(&zip);
    let profile = tempfile::tempdir().expect("profile");
    let events = TestHost::new();
    let core = Core::open(
        with_model(profile.path(), &archive, &digest),
        events.clone(),
    )
    .expect("core");

    let before = core.call("voiceModelStatus", vec![]).await.expect("status");
    assert_eq!(
        before,
        json!({ "installed": false, "bytes": 0, "busy": false })
    );

    let installed = core
        .call("voiceModelInstall", vec![])
        .await
        .expect("install");
    assert_eq!(installed, Value::Null);
    let phases: Vec<Value> = events
        .named("voicemodel:progress")
        .iter()
        .map(|progress| progress["phase"].clone())
        .collect();
    assert!(phases.contains(&json!("downloading")), "{phases:?}");
    assert_eq!(phases.last(), Some(&json!("preparing")), "{phases:?}");
    let changes = events.named("profile:changed");
    assert!(
        changes
            .iter()
            .any(|change| change["areas"] == json!(["voiceModel"])),
        "{changes:?}"
    );

    let after = core.call("voiceModelStatus", vec![]).await.expect("status");
    let bytes = (MODEL_FILE.len() + CONF.len()) as u64;
    assert_eq!(
        after,
        json!({ "installed": true, "bytes": bytes, "busy": false })
    );
    assert!(
        kchess_core_voice::voice::model_dir(profile.path())
            .join("am/final.mdl")
            .is_file()
    );

    core.call("voiceModelDelete", vec![]).await.expect("delete");
    assert_eq!(
        core.call("voiceModelStatus", vec![]).await.expect("status"),
        json!({ "installed": false, "bytes": 0, "busy": false })
    );
    assert!(!kchess_core_voice::voice::model_dir(profile.path()).exists());
    core.call("voiceModelInstall", vec![]).await.expect("again");
    assert_eq!(
        core.call("voiceModelStatus", vec![]).await.expect("status")["installed"],
        json!(true)
    );
    let other_profile = tempfile::tempdir().expect("profile");
    let empty = Core::open(
        with_model(other_profile.path(), &archive, &digest),
        TestHost::new(),
    )
    .expect("core");
    empty
        .call("voiceModelDelete", vec![])
        .await
        .expect("nothing to delete");
    empty.close().await;

    let other = tempfile::tempdir().expect("profile");
    let missing = fixtures.path().join("missing.zip");
    let core_elsewhere =
        Core::open(with_model(other.path(), &missing, &digest), TestHost::new()).expect("core");
    let failed = core_elsewhere
        .call("voiceModelInstall", vec![])
        .await
        .expect_err("no archive");
    assert!(
        failed.message.contains("Voice model is unavailable"),
        "{}",
        failed.message
    );
    assert_eq!(
        core_elsewhere
            .call("voiceModelStatus", vec![])
            .await
            .expect("status")["installed"],
        json!(false)
    );
    core.close().await;
    core_elsewhere.close().await;
}

struct HeldAtCheck {
    events: Arc<TestHost>,
    release: Mutex<Option<mpsc::Receiver<()>>>,
}

impl HeldAtCheck {
    fn new(events: Arc<TestHost>) -> (Arc<HeldAtCheck>, mpsc::Sender<()>) {
        let (release, held) = mpsc::channel();
        let host = Arc::new(HeldAtCheck {
            events,
            release: Mutex::new(Some(held)),
        });
        (host, release)
    }
}

impl Host for HeldAtCheck {
    fn log(&self, level: Level, scope: &str, message: &str) {
        self.events.log(level, scope, message);
    }

    fn emit(&self, event: CoreEvent) {
        let checking = matches!(
            &event,
            CoreEvent::VoiceModelProgress(progress) if progress.phase == Phase::Checking
        );
        self.events.emit(event);
        if checking {
            let held = self.release.lock().expect("release").take();
            if let Some(held) = held {
                let _ = held.recv();
            }
        }
    }
}

fn poll_once<F: Future>(call: &mut Pin<&mut F>) -> impl Future<Output = Poll<F::Output>> {
    std::future::poll_fn(move |cx| Poll::Ready(call.as_mut().poll(cx)))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_client_hears_each_report_of_one_preparation_once() {
    let fixtures = tempfile::tempdir().expect("fixtures");
    let zip = model_zip();
    let archive = fixtures.path().join("model.zip");
    std::fs::write(&archive, &zip).expect("archive");
    let digest = kchess_delta::digest(&zip);
    let profile = tempfile::tempdir().expect("profile");
    let events = TestHost::new();
    let (host, release) = HeldAtCheck::new(events.clone());
    let core = Core::open(with_model(profile.path(), &archive, &digest), host).expect("core");

    let first = core.call("voiceModelInstall", vec![]);
    let second = core.call("voiceModelInstall", vec![]);
    tokio::pin!(first, second);
    assert!(poll_once(&mut first).await.is_pending());
    assert!(poll_once(&mut second).await.is_pending());
    let after_both_turns = async {
        let status = core.call("voiceModelStatus", vec![]).await.expect("status");
        assert_eq!(status["busy"], json!(true), "{status}");
        release.send(()).expect("release");
    };
    let (first, second, ()) = tokio::join!(first, second, after_both_turns);
    first.expect("install");
    second.expect("install");

    let checks = events
        .named("voicemodel:progress")
        .iter()
        .filter(|progress| progress["phase"] == json!("checking"))
        .count();
    let preparations = events
        .named("profile:changed")
        .iter()
        .filter(|change| change["areas"] == json!(["voiceModel"]))
        .count();
    assert_eq!(preparations, 1);
    assert_eq!(checks, 1);
    core.close().await;
}
