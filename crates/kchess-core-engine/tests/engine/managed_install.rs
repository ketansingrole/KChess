use crate::support;

use std::io::Write as _;
use std::path::Path;

use kchess_core_engine::engine::managed::{ManagedLocation, Target, install_managed_engine};
use kchess_testkit::loopback::{self, Fixture, Reply};
use serde_json::json;
use sha2::{Digest as _, Sha256};

const TARGET: Target = Target {
    platform: if cfg!(windows) { "win32" } else { "linux" },
    arch: "x64",
};

const ASSET: &str = if cfg!(windows) {
    "stockfish-windows-x86-64-universal.zip"
} else {
    "stockfish-linux-x86-64-universal.tar.gz"
};

const INSTALLED: &str = if cfg!(windows) {
    "stockfish.exe"
} else {
    "stockfish"
};

fn archive_of(engine: &[u8]) -> Vec<u8> {
    if cfg!(windows) {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file(
            "stockfish/stockfish-windows-x86-64.exe",
            zip::write::SimpleFileOptions::default(),
        )
        .expect("a file in the zip");
        zip.write_all(engine).expect("the engine in the zip");
        zip.finish().expect("the zip").into_inner()
    } else {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_size(engine.len() as u64);
        header.set_mode(0o755);
        tar.append_data(&mut header, "stockfish/stockfish-ubuntu", engine)
            .expect("the engine in the tar");
        tar.into_inner()
            .and_then(flate2::write::GzEncoder::finish)
            .expect("the tar")
    }
}

async fn serving(tag: &'static str, archive: Vec<u8>) -> Fixture {
    let digest = format!("sha256:{}", kchess_delta::hex(&Sha256::digest(&archive)));
    let size = archive.len();
    loopback::serve(move |request| {
        let base = format!(
            "http://{}",
            request.header("host").expect("a request names its host")
        );
        match request.target.as_str() {
            "/release" => Reply::Json(
                200,
                json!({
                    "tag_name": tag,
                    "assets": [{
                        "name": ASSET,
                        "browser_download_url": format!("{base}/asset"),
                        "size": size,
                        "digest": digest,
                    }],
                })
                .to_string(),
            ),
            "/asset" => Reply::Bytes(
                200,
                vec![("Content-Type", "application/octet-stream".into())],
                archive.clone(),
            ),
            _ => Reply::Text(404, "text/plain", "missing".into()),
        }
    })
    .await
}

async fn install(tag: &'static str, engine: &[u8], dir: &Path) -> bool {
    let fixture = serving(tag, archive_of(engine)).await;
    let mut location = ManagedLocation::new(dir.to_path_buf());
    location.release_url = format!("{}/release", fixture.base);
    location.target = TARGET;
    let installed = install_managed_engine(&*support::host(), &location)
        .await
        .unwrap_or_else(|error| panic!("{tag}: {} ({:?})", error.message, error.detail));
    assert_eq!(installed.version, tag);
    assert_eq!(Path::new(&installed.path), dir.join(INSTALLED));
    installed.updated
}

#[tokio::test]
async fn a_release_is_installed_on_this_platform_and_replaced_by_the_next() {
    let engine = std::fs::read(support::FAKE_UCI).expect("the fake engine");
    let folder = tempfile::tempdir().expect("a folder");
    let dir = folder.path().join("stockfish");
    for tag in ["sf_18", "sf_19"] {
        assert!(install(tag, &engine, &dir).await, "{tag} was installed");
        assert_eq!(
            std::fs::read_to_string(dir.join("VERSION")).expect("the version"),
            format!("{tag}\n")
        );
        assert_eq!(
            std::fs::read(dir.join(INSTALLED)).expect("the engine"),
            engine
        );
        let left: Vec<_> = std::fs::read_dir(&dir)
            .expect("the folder")
            .map(|entry| entry.expect("an entry").file_name())
            .filter(|name| name.to_string_lossy().ends_with(".pending"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }
    assert!(
        !install("sf_19", &engine, &dir).await,
        "the installed release is kept"
    );
}
