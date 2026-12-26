use crate::test_host::TestHost;
#[cfg(unix)]
use crate::test_host::UsageLog;
#[cfg(unix)]
use std::collections::HashMap;
use std::future::Future;
use std::io::{Cursor, Write};
#[cfg(unix)]
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
#[cfg(unix)]
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(unix)]
use kchess_delta::hex;
#[cfg(unix)]
use kchess_testkit::loopback::{self, Fixture, Reply};
#[cfg(unix)]
use serde_json::{Value, json};
#[cfg(unix)]
use sha2::{Digest, Sha256};

use super::*;

#[cfg(unix)]
const EXE: &str = "stockfish";
#[cfg(unix)]
const LINUX_ASSET: &str = "stockfish-linux-x86-64-universal.tar.gz";

#[cfg(unix)]
struct Route(&'static str, u16, Vec<u8>);

#[cfg(unix)]
type Routes = HashMap<String, (u16, Vec<u8>)>;

#[cfg(unix)]
async fn serve(build: impl FnOnce(&str) -> Vec<Route>) -> Fixture {
    let routes: Arc<OnceLock<Routes>> = Arc::new(OnceLock::new());
    let answering = Arc::clone(&routes);
    let fixture = loopback::serve(move |request| {
        let (status, body) = answering
            .get()
            .and_then(|routes| routes.get(&request.target))
            .cloned()
            .unwrap_or((404, b"missing".to_vec()));
        Reply::Bytes(
            status,
            vec![("Content-Type", "application/octet-stream".into())],
            body,
        )
    })
    .await;
    let built = build(&fixture.base)
        .into_iter()
        .map(|Route(path, status, body)| (path.to_string(), (status, body)))
        .collect();
    assert!(routes.set(built).is_ok());
    fixture
}

#[cfg(unix)]
fn targets_with_tokens(fixture: &Fixture) -> Vec<String> {
    fixture
        .requests()
        .iter()
        .map(|request| match request.header("authorization") {
            Some(value) => format!("{} ({value})", request.target),
            None => request.target.clone(),
        })
        .collect()
}

#[cfg(unix)]
fn release(tag: &str, assets: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({ "tag_name": tag, "assets": assets })).unwrap()
}

#[cfg(unix)]
fn asset(name: &str, url: &str, size: usize, digest: Option<String>) -> Value {
    json!({ "name": name, "browser_download_url": url, "size": size, "digest": digest })
}

#[cfg(unix)]
fn sha256(bytes: &[u8]) -> String {
    format!("sha256:{}", hex(&Sha256::digest(bytes)))
}

#[cfg(unix)]
const FAKE_ENGINE: &str = "#!/bin/sh\nwhile read line; do\n  if [ \"$line\" = uci ]; then echo id name Fake; echo uciok; fi\n  if [ \"$line\" = isready ]; then echo readyok; fi\ndone\n";

#[cfg(unix)]
enum Member<'a> {
    File(&'a str, &'a [u8]),
    Dir(&'a str),
}

#[cfg(unix)]
fn set_name_bypassing_path_checks(header: &mut tar::Header, name: &str) {
    let bytes = name.as_bytes();
    header.as_old_mut().name[..bytes.len()].copy_from_slice(bytes);
}

#[cfg(unix)]
fn tar_gz(members: &[Member]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for member in members {
        let mut header = tar::Header::new_old();
        match member {
            Member::File(name, data) => {
                header.set_entry_type(tar::EntryType::Regular);
                header.set_size(data.len() as u64);
                header.set_mode(0o755);
                set_name_bypassing_path_checks(&mut header, name);
                header.set_cksum();
                builder.append(&header, *data).unwrap();
            }
            Member::Dir(name) => {
                header.set_entry_type(tar::EntryType::Directory);
                header.set_size(0);
                header.set_mode(0o755);
                set_name_bypassing_path_checks(&mut header, name);
                header.set_cksum();
                builder.append(&header, std::io::empty()).unwrap();
            }
        }
    }
    let tar_bytes = builder.into_inner().unwrap();
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&tar_bytes).unwrap();
    encoder.finish().unwrap()
}

fn zip_bytes(files: &[(&str, &[u8])], symlink: Option<(&str, &str)>) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, data) in files {
        writer.start_file(*name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    if let Some((name, target)) = symlink {
        writer.add_symlink(name, target, options).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

#[cfg(unix)]
fn location(dir: &Path, base: &str) -> ManagedLocation {
    let mut location = ManagedLocation::new(dir.to_path_buf());
    location.release_url = format!("{base}/release");
    location.target = Target {
        platform: "linux",
        arch: "x64",
    };
    location
}

struct Resume(Arc<AtomicUsize>);

impl Drop for Resume {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

struct TestHandoff {
    suspended: Arc<AtomicUsize>,
    resumed: Arc<AtomicUsize>,
}

impl TestHandoff {
    fn new() -> Arc<TestHandoff> {
        Arc::new(TestHandoff {
            suspended: Arc::new(AtomicUsize::new(0)),
            resumed: Arc::new(AtomicUsize::new(0)),
        })
    }
}

impl EngineHandoff for TestHandoff {
    fn suspend(&self) -> Pin<Box<dyn Future<Output = Result<EngineGuard>> + Send + '_>> {
        Box::pin(async move {
            self.suspended.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Resume(Arc::clone(&self.resumed))) as EngineGuard)
        })
    }
}

#[tokio::test]
async fn deletes_only_its_own_directory_under_engine_maintenance() {
    let host = TestHost::default();
    let dir = tempfile::tempdir().unwrap();
    let engine = dir.path().join("current");
    std::fs::create_dir_all(&engine).unwrap();
    std::fs::write(engine.join(executable_name()), "binary").unwrap();
    let handoff = TestHandoff::new();
    let mut location = ManagedLocation::new(engine.clone());
    location.handoff = Some(handoff.clone());
    delete_managed_engine(&host, &location).await.unwrap();
    assert_eq!(handoff.suspended.load(Ordering::SeqCst), 1);
    assert_eq!(handoff.resumed.load(Ordering::SeqCst), 1);
    assert!(!engine.exists());
}

#[tokio::test]
async fn a_folder_shared_by_two_cores_suspends_the_engines_of_both() {
    let host = TestHost::default();
    let dir = tempfile::tempdir().unwrap();
    let engine = dir.path().join("shared");
    let ours = TestHandoff::new();
    let theirs = TestHandoff::new();
    let elsewhere = TestHandoff::new();
    let theirs_owner: Arc<dyn EngineHandoff> = theirs.clone();
    let elsewhere_owner: Arc<dyn EngineHandoff> = elsewhere.clone();
    let ours_owner: Arc<dyn EngineHandoff> = ours.clone();
    let _ours_use = FolderUse::new(&engine, &ours_owner);
    let theirs_use = FolderUse::new(&engine, &theirs_owner);
    let _elsewhere_use = FolderUse::new(&dir.path().join("other"), &elsewhere_owner);

    std::fs::create_dir_all(&engine).unwrap();
    std::fs::write(engine.join(executable_name()), "binary").unwrap();
    let mut location = ManagedLocation::new(engine.clone());
    location.handoff = Some(ours.clone());
    delete_managed_engine(&host, &location).await.unwrap();
    assert_eq!(
        ours.suspended.load(Ordering::SeqCst),
        1,
        "once, though listed twice"
    );
    assert_eq!(theirs.suspended.load(Ordering::SeqCst), 1);
    assert_eq!(theirs.resumed.load(Ordering::SeqCst), 1);
    assert_eq!(elsewhere.suspended.load(Ordering::SeqCst), 0);

    drop(theirs_use);
    std::fs::create_dir_all(&engine).unwrap();
    delete_managed_engine(&host, &location).await.unwrap();
    assert_eq!(
        theirs.suspended.load(Ordering::SeqCst),
        1,
        "a core that closed is not asked"
    );
    assert_eq!(ours.suspended.load(Ordering::SeqCst), 2);
}

#[cfg(unix)]
async fn serving_a_release_of(engine: &str) -> (Fixture, usize) {
    let archive = tar_gz(&[
        Member::Dir("stockfish/"),
        Member::File("stockfish/README.md", b"docs"),
        Member::File("stockfish/stockfish-ubuntu", engine.as_bytes()),
    ]);
    let digest = sha256(&archive);
    let size = archive.len();
    let fixture = serve(|base| {
        vec![
            Route(
                "/release",
                200,
                release(
                    "sf_18",
                    vec![asset(
                        LINUX_ASSET,
                        &format!("{base}/asset"),
                        size,
                        Some(digest),
                    )],
                ),
            ),
            Route("/asset", 200, archive),
        ]
    })
    .await;
    (fixture, size)
}

#[cfg(unix)]
#[tokio::test]
async fn the_probe_has_exited_before_the_executable_it_ran_from_is_published() {
    let lingering = FAKE_ENGINE.replacen(
        "#!/bin/sh\n",
        "#!/bin/sh\ntrap '' TERM\necho $$ > \"$0.pid\"\n",
        1,
    );
    let (fixture, _) = serving_a_release_of(&lingering).await;
    let dir = tempfile::tempdir().unwrap();
    let engine = dir.path().join("current");
    install_managed_engine(&TestHost::default(), &location(&engine, &fixture.base))
        .await
        .unwrap();
    let probe: i32 = std::fs::read_to_string(engine.join(format!("{EXE}.pending.pid")))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let probe = rustix::process::Pid::from_raw(probe).unwrap();
    assert_eq!(
        rustix::process::test_kill_process(probe),
        Err(rustix::io::Errno::SRCH),
        "the probe still runs from the published executable"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn installs_the_verified_release_and_records_its_version() {
    let (fixture, size) = serving_a_release_of(FAKE_ENGINE).await;
    let host = TestHost::default();
    let dir = tempfile::tempdir().unwrap();
    let engine = dir.path().join("current");
    let meter = Arc::new(UsageLog::default());
    let mut at = location(&engine, &fixture.base);
    at.meter = meter.clone();
    let result = install_managed_engine(&host, &at).await.unwrap();
    assert_eq!(result.version, "sf_18");
    assert!(result.updated);
    assert_eq!(
        std::fs::read_to_string(engine.join(VERSION_FILE)).unwrap(),
        "sf_18\n"
    );
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &std::fs::metadata(engine.join(EXE)).unwrap().permissions(),
    );
    assert_eq!(mode & 0o777, 0o755);
    assert!(!engine.join(format!("{EXE}.pending")).exists());
    assert_eq!(targets_with_tokens(&fixture), ["/release", "/asset"]);
    let usage = meter.counted();
    assert_eq!(usage.len(), 2);
    assert!(usage.iter().all(|u| u["requests"] == 1));
    assert!(usage[0]["bytes"].as_u64().unwrap() > 0);
    assert_eq!(usage[1]["bytes"], size as u64);
}

#[test]
fn zip_archives_extract_named_files_and_directories() {
    let root = tempfile::tempdir().unwrap();
    let archive = root.path().join("engine.zip");
    std::fs::write(
        &archive,
        zip_bytes(&[("stockfish/bin/stockfish.exe", b"engine")], None),
    )
    .unwrap();
    let out = root.path().join("out");
    extract(ArchiveKind::Zip, &archive, &out, None).unwrap();
    assert_eq!(
        std::fs::read(out.join("stockfish/bin/stockfish.exe")).unwrap(),
        b"engine"
    );
}

#[test]
fn zip_archives_refuse_traversal_absolute_paths_and_links() {
    let root = tempfile::tempdir().unwrap();
    let archive = root.path().join("a.zip");
    let cases: [(Vec<u8>, &str); 3] = [
        (
            zip_bytes(&[("../escape", b"x")], None),
            "Stockfish archive has an unsafe path.",
        ),
        (
            zip_bytes(&[("/abs/escape", b"x")], None),
            "Stockfish archive has an unsafe path.",
        ),
        (
            zip_bytes(&[], Some(("stockfish", "/bin/sh"))),
            "Stockfish archive contains a link.",
        ),
    ];
    for (index, (bytes, expected)) in cases.iter().enumerate() {
        std::fs::write(&archive, bytes).unwrap();
        let out = root.path().join(format!("out{index}"));
        let error = extract(ArchiveKind::Zip, &archive, &out, None).unwrap_err();
        assert_eq!(error.message, *expected);
    }
    assert!(!root.path().join("escape").exists());
}

#[test]
fn expected_digest_requires_a_sha256_hex_digest() {
    let hex64 = "ab".repeat(32);
    assert_eq!(
        expected_digest(Some(&format!("sha256:{}", hex64.to_uppercase()))),
        Some(hex64)
    );
    assert_eq!(expected_digest(Some("md5:abc")), None);
    assert_eq!(expected_digest(Some("sha256:short")), None);
    assert_eq!(expected_digest(None), None);
}

#[test]
fn an_official_release_downloads_from_the_official_repository_only() {
    let asset = "stockfish-linux-x86-64-universal.tar.gz";
    let official = format!("{DOWNLOAD_BASE}sf_19/{asset}");
    for release in [RELEASE_URL.to_string(), tag_url("sf_19")] {
        assert!(download_allowed(&release, "sf_19", asset, &official));
        for elsewhere in [
            format!("https://evil.example/{asset}"),
            format!("{DOWNLOAD_BASE}sf_18/{asset}"),
            format!(
                "http://github.com/official-stockfish/Stockfish/releases/download/sf_19/{asset}"
            ),
        ] {
            assert!(
                !download_allowed(&release, "sf_19", asset, &elsewhere),
                "{elsewhere}"
            );
        }
    }
    assert!(download_allowed(
        "http://127.0.0.1:9/release",
        "sf_19",
        asset,
        "http://127.0.0.1:9/a"
    ));
}

#[cfg(unix)]
#[tokio::test]
async fn rejects_a_download_that_fails_its_digest_and_keeps_the_old_engine() {
    let archive = tar_gz(&[Member::File("stockfish", FAKE_ENGINE.as_bytes())]);
    let size = archive.len();
    let fixture = serve(|base| {
        vec![
            Route(
                "/release",
                200,
                release(
                    "sf_17",
                    vec![asset(
                        LINUX_ASSET,
                        &format!("{base}/asset"),
                        size,
                        Some(format!("sha256:{}", "0".repeat(64))),
                    )],
                ),
            ),
            Route("/asset", 200, archive),
        ]
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let engine = dir.path().join("current");
    std::fs::create_dir_all(&engine).unwrap();
    std::fs::write(engine.join(EXE), "old engine").unwrap();
    std::fs::write(engine.join(VERSION_FILE), "sf_16\n").unwrap();

    let error = install_managed_engine(&TestHost::default(), &location(&engine, &fixture.base))
        .await
        .unwrap_err();

    assert_eq!(
        error.message,
        "Stockfish download failed its SHA-256 check."
    );
    assert_eq!(targets_with_tokens(&fixture), ["/release", "/asset"]);
    let kept = |name: &str| std::fs::read_to_string(engine.join(name)).unwrap();
    assert_eq!(kept(EXE), "old engine");
    assert_eq!(kept(VERSION_FILE), "sf_16\n");
    assert!(!engine.join(format!("{EXE}.pending")).exists());
    assert!(!engine.join(format!("{VERSION_FILE}.pending")).exists());
}

#[tokio::test(start_paused = true)]
async fn a_slow_download_that_keeps_moving_past_five_minutes_is_not_given_up() {
    let whole = vec![7_u8; 4_000];
    let body = whole.clone();
    let fixture = kchess_testkit::loopback::serve(move |_| {
        kchess_testkit::loopback::trickled(&body, 40, Duration::from_secs(10))
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("archive");
    let client = download::client(&TestHost::default(), Some(download::SILENCE)).unwrap();
    let started = tokio::time::Instant::now();
    let saved = download_archive(
        &Unmetered,
        &client,
        &fixture.base,
        &archive,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(saved.bytes, whole.len() as u64);
    assert!(started.elapsed() > Duration::from_secs(300));
}

#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn an_install_whose_download_only_trickles_ends_at_the_limit_and_the_next_one_works() {
    const GAP: Duration = Duration::from_secs(50);
    let archive = tar_gz(&[Member::File("stockfish", FAKE_ENGINE.as_bytes())]);
    let body = archive.clone();
    let mut downloads = 0;
    let fixture = kchess_testkit::loopback::serve(move |request| {
        if request.path() == "/release" {
            let base = format!("http://{}", request.header("host").unwrap());
            let digest = Some(sha256(&body));
            let asset = asset(LINUX_ASSET, &format!("{base}/asset"), body.len(), digest);
            return Reply::Bytes(200, Vec::new(), release("sf_17", vec![asset]));
        }
        downloads += 1;
        if downloads == 1 {
            kchess_testkit::loopback::trickled(&body, 100, GAP)
        } else {
            Reply::Bytes(200, Vec::new(), body.clone())
        }
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let engine = dir.path().join("current");
    let location = location(&engine, &fixture.base);
    let started = tokio::time::Instant::now();
    let error = install_managed_engine(&TestHost::default(), &location)
        .await
        .unwrap_err();
    let took = started.elapsed();
    assert_eq!(
        error.kind,
        Some(kchess_contracts::error::ErrorKind::TimedOut),
        "{error:?}"
    );
    assert!(took >= download::LONGEST_COMPONENT_DOWNLOAD, "{took:?}");
    assert!(
        took < download::LONGEST_COMPONENT_DOWNLOAD + GAP,
        "{took:?}"
    );
    assert!(!engine.exists());

    tokio::time::resume();
    let installed = install_managed_engine(&TestHost::default(), &location)
        .await
        .unwrap();
    assert_eq!(installed.version, "sf_17");
    assert!(Path::new(&installed.path).is_file());
}
