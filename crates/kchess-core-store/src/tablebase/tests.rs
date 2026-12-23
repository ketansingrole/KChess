use std::path::Path;
use std::sync::Arc;

use super::*;
use crate::test_host::TestHost;
use crate::usage::Unmetered;

fn fixture_files() -> Vec<TableFile> {
    parse_files(FILES)
        .unwrap()
        .into_iter()
        .filter(|file| file.name.starts_with("KQvK.") || file.name.starts_with("KRvK."))
        .collect()
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tablebase/fixtures")
}

fn installed(files: Vec<TableFile>) -> (tempfile::TempDir, Tablebases) {
    let dir = tempfile::tempdir().unwrap();
    for file in fixture_files() {
        std::fs::copy(fixtures().join(&file.name), dir.path().join(&file.name)).unwrap();
    }
    let tables = Tablebases::new(
        TestHost::quiet(),
        Arc::new(Unmetered),
        dir.path().to_path_buf(),
        "http://127.0.0.1:9".into(),
        files,
    );
    (dir, tables)
}

async fn looked_up(tables: &Tablebases, fen: &str) -> Option<SavedLookup> {
    tables.lookup(fen, 7).await.map(|found| found.saved)
}

#[test]
fn a_list_line_that_could_name_another_folder_is_refused() {
    let hash = "a".repeat(64);
    for line in [
        format!("../KQvK.rtbw 10 {hash}"),
        format!("KQvK.exe 10 {hash}"),
        format!("KQvK.rtbw ten {hash}"),
        "KQvK.rtbw 10 abc".to_string(),
        format!("KQvK.rtbw 10 {hash} more"),
    ] {
        assert!(parse_files(&line).is_err(), "{line}");
    }
    assert_eq!(
        parse_files(&format!("KQvK.rtbw 10 {hash}\n\n"))
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn a_won_position_lists_the_mate_first_from_the_loser_s_side() {
    let (_dir, tables) = installed(fixture_files());
    let found = looked_up(&tables, "7k/8/6K1/8/8/8/8/1Q6 w - - 0 1")
        .await
        .expect("covered");
    assert_eq!(found.kind, PositionLookupKind::Tablebase);
    assert_eq!(found.fetched_at, 7);
    assert_eq!(found.category, Some(TablebaseCategory::Win));
    assert!(matches!(found.dtz, Some(Some(dtz)) if dtz > 0));
    let best = &found.moves[0];
    assert_eq!((best.san.as_str(), best.uci.as_str()), ("Qb8#", "b1b8"));
    assert_eq!(best.category, Some(TablebaseCategory::Loss));
    assert_eq!(best.dtz, Some(Some(0)));
    let legal = "7k/8/6K1/8/8/8/8/1Q6 w - - 0 1"
        .parse::<Fen>()
        .unwrap()
        .into_position::<Chess>(CastlingMode::Standard)
        .unwrap()
        .legal_moves()
        .len();
    assert_eq!(found.moves.len(), legal);
    let ranks: Vec<u8> = found
        .moves
        .iter()
        .map(|entry| match entry.category {
            Some(TablebaseCategory::Loss) => 0,
            Some(TablebaseCategory::Draw) => 3,
            _ => 6,
        })
        .collect();
    assert!(ranks.is_sorted(), "{ranks:?}");

    let lost = looked_up(&tables, "7k/8/8/8/8/8/1Q6/K7 b - - 0 1")
        .await
        .expect("covered");
    assert_eq!(lost.category, Some(TablebaseCategory::Loss));
    assert!(
        lost.moves
            .iter()
            .all(|entry| entry.category == Some(TablebaseCategory::Win))
    );
}

#[tokio::test]
async fn taking_the_rook_saves_the_draw() {
    let (_dir, tables) = installed(fixture_files());
    let found = looked_up(&tables, "8/8/8/8/8/5k2/6R1/4K3 b - - 0 1")
        .await
        .expect("covered");
    assert_eq!(found.category, Some(TablebaseCategory::Draw));
    assert_eq!(found.moves[0].san, "Kxg2");
    assert_eq!(found.moves[0].category, Some(TablebaseCategory::Draw));
    assert!(
        found.moves[1..]
            .iter()
            .all(|entry| entry.category == Some(TablebaseCategory::Win))
    );
}

#[tokio::test]
async fn a_position_the_tables_on_disk_do_not_cover_is_left_to_lichess() {
    let (_dir, tables) = installed(fixture_files());
    for fen in [
        "8/8/8/8/8/8/4P3/4K2k w - - 0 1",
        "7k/8/8/8/8/8/PPPP4/K7 w - - 0 1",
        "4k3/8/8/8/8/8/8/R3K3 w Q - 0 1",
        "not a fen",
    ] {
        assert!(looked_up(&tables, fen).await.is_none(), "{fen}");
    }
    let (empty, nothing) = (tempfile::tempdir().unwrap(), Vec::new());
    let none = Tablebases::new(
        TestHost::quiet(),
        Arc::new(Unmetered),
        empty.path().join("missing"),
        String::new(),
        nothing,
    );
    assert!(
        looked_up(&none, "7k/8/8/8/8/8/1Q6/K7 b - - 0 1")
            .await
            .is_none()
    );
}

fn served(dir: &tempfile::TempDir, base: String) -> Tablebases {
    Tablebases::new(
        TestHost::quiet(),
        Arc::new(Unmetered),
        dir.path().to_path_buf(),
        base,
        fixture_files(),
    )
}

#[tokio::test]
async fn a_download_whose_source_changed_is_refused_and_keeps_what_was_there() {
    let (dir, _) = installed(fixture_files());
    let missing = "KQvK.rtbw";
    std::fs::remove_file(dir.path().join(missing)).unwrap();
    let kept: Vec<(String, Vec<u8>)> = fixture_files()
        .into_iter()
        .filter(|file| file.name != missing)
        .map(|file| {
            let bytes = std::fs::read(dir.path().join(&file.name)).unwrap();
            (file.name, bytes)
        })
        .collect();
    let mut altered = std::fs::read(fixtures().join(missing)).unwrap();
    let middle = altered.len() / 2;
    altered[middle] ^= 0xff;
    let fixture = kchess_testkit::loopback::serve(move |_| {
        kchess_testkit::loopback::Reply::Bytes(200, Vec::new(), altered.clone())
    })
    .await;

    let refused = served(&dir, fixture.base.clone())
        .install(|_| {})
        .await
        .expect_err("a changed file is refused");
    assert_eq!(refused.said, WORDS.mismatch);
    assert!(!dir.path().join(missing).exists());
    for (name, bytes) in kept {
        assert_eq!(
            std::fs::read(dir.path().join(&name)).unwrap(),
            bytes,
            "{name}"
        );
    }
    let parts = std::fs::read_dir(dir.path())
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".part")
        })
        .count();
    assert_eq!(parts, 0);

    let original = std::fs::read(fixtures().join(missing)).unwrap();
    let good = kchess_testkit::loopback::serve(move |_| {
        kchess_testkit::loopback::Reply::Bytes(200, Vec::new(), original.clone())
    })
    .await;
    served(&dir, good.base.clone())
        .install(|_| {})
        .await
        .expect("the unchanged file installs");
    assert!(dir.path().join(missing).exists());
}

#[tokio::test]
async fn a_changed_validator_mid_install_preserves_the_other_tables_and_allows_a_clean_restart() {
    use kchess_testkit::loopback::{self, Reply, Step};

    let (dir, _) = installed(fixture_files());
    let name = "KQvK.rtbw";
    let path = dir.path().join(name);
    let original = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let bytes = original.clone();
    let half = bytes.len() / 2;
    let mut attempt = 0;
    let fixture = loopback::serve(move |_| {
        attempt += 1;
        let range = format!("bytes {half}-{}/{}", bytes.len() - 1, bytes.len());
        let headers = [("Accept-Ranges", "bytes"), ("ETag", "\"v1\"")];
        let mut answer = match attempt {
            1 => kchess_testkit::sized_head(200, &headers, bytes.len()),
            2 => kchess_testkit::sized_head(
                206,
                &[("Content-Range", &range), ("ETag", "\"v2\"")],
                bytes.len() - half,
            ),
            _ => return Reply::Bytes(200, Vec::new(), bytes.clone()),
        }
        .into_bytes();
        answer.extend_from_slice(if attempt == 1 {
            &bytes[..half]
        } else {
            &bytes[half..]
        });
        Reply::Script(vec![Step::Send(answer), Step::Close])
    })
    .await;
    served(&dir, fixture.base.clone())
        .install(|_| {})
        .await
        .unwrap_err();
    let requests = fixture.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[1].header("range"),
        Some(format!("bytes={half}-").as_str())
    );
    assert_eq!(requests[1].header("if-range"), Some("\"v1\""));
    assert!(!path.exists());
    assert!(!dir.path().join(format!("{name}.part")).exists());
    for file in fixture_files().into_iter().filter(|file| file.name != name) {
        assert_eq!(
            std::fs::read(dir.path().join(&file.name)).unwrap(),
            std::fs::read(fixtures().join(file.name)).unwrap()
        );
    }
    served(&dir, fixture.base.clone())
        .install(|_| {})
        .await
        .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), original);
    assert_eq!(fixture.requests()[2].header("range"), None);
}

#[tokio::test]
async fn the_status_counts_the_tables_on_disk_and_delete_removes_them() {
    let mut files = fixture_files();
    files.push(TableFile {
        name: "KPvK.rtbw".into(),
        bytes: 7824,
        sha256: "0".repeat(64),
    });
    let (dir, tables) = installed(files);
    let status = tables.status().await;
    assert!(!status.installed);
    assert_eq!((status.files, status.total_files), (4, 5));
    assert_eq!(status.bytes, 272 + 5392 + 208 + 7632);
    assert_eq!(status.total_bytes, status.bytes + 7824);
    assert_eq!(status.pieces, 5);
    assert!(!status.busy);

    std::fs::write(dir.path().join("KQvK.rtbw"), b"short").unwrap();
    assert_eq!(tables.status().await.files, 3);

    let deleted = tables.delete().await.unwrap();
    assert_eq!((deleted.files, deleted.bytes), (0, 0));
    assert!(!dir.path().exists());
    assert!(
        looked_up(&tables, "7k/8/8/8/8/8/1Q6/K7 b - - 0 1")
            .await
            .is_none()
    );

    tables.delete().await.unwrap();
}
