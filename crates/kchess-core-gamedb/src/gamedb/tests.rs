use super::*;
use crate::test_host::TestHost;
use kchess_contracts::types::{
    GameDbImported, GameDbPage, GameDbQueryFields, GameDbResult, GameDbSide, GameDbSort,
    GameDbStructure, LichessGame, LookupOptionsFields, PositionLookupKind, SavedLookup, Speed,
};
use kchess_domain::pgn::{make_pgn, parse_pgn};
use kchess_domain::rules;
use kchess_testkit::random;
use shakmaty::variant::Variant;
use shakmaty::{Color, Position as _};
use std::collections::HashSet;
use std::sync::atomic::AtomicU64;

mod own_follows;

pub(super) fn service(profile: &Path) -> (GameDbService, Arc<TestHost>) {
    let host = TestHost::new();
    let config = Config::new(profile.to_path_buf());
    (GameDbService::new(&config, host.clone()), host)
}

pub(super) const GAMES: &str = r#"[Event "Tata Steel"]
[Site "Wijk aan Zee"]
[Date "2024.01.20"]
[White "Carlsen, Magnus"]
[Black "Gukesh D"]
[Result "1-0"]
[WhiteElo "2830"]
[BlackElo "2725"]
[ECO "C65"]

1. e4 e5 2. Nf3 Nc6 3. Bb5 Nf6 4. O-O 1-0

[Event "Tata Steel"]
[Date "2024.01.21"]
[White "Gukesh D"]
[Black "Carlsen, Magnus"]
[Result "1/2-1/2"]
[WhiteElo "2725"]
[BlackElo "2830"]

1. Nf3 Nc6 2. e4 e5 3. d4 {an annotated game} exd4 1/2-1/2

[Event "Club"]
[Date "1999.??.??"]
[White "Smith"]
[Black "Jones"]
[Result "0-1"]

1. d4 d5 2. c4 0-1

[Variant "Atomic"]
[White "A"]
[Black "B"]

1. e4 *

[White "Bad"]
[Black "Moves"]

1. e4 e5 2. Ke3 *
"#;

pub(super) fn source(dir: &Path, name: &str, text: &[u8]) -> String {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

pub(super) fn query(database: &str) -> GameDbQueryFields {
    GameDbQueryFields {
        database: database.to_string(),
        offset: 0,
        limit: 50,
        ..GameDbQueryFields::default()
    }
}

pub(super) async fn imported(games: &GameDbService, path: String) -> GameDbImported {
    games
        .import(
            path,
            PgnPacking::Plain,
            None,
            None,
            DatabaseSource::Imported,
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn an_import_keeps_the_usable_games_and_lists_the_database() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, host) = service(profile.path());
    let result = imported(
        &games,
        source(files.path(), "Tata 2024.pgn", GAMES.as_bytes()),
    )
    .await;
    assert_eq!((result.added, result.skipped), (3, 2));
    assert_eq!(result.database.name, "Tata 2024");
    assert_eq!(result.database.games, 3);
    let status = games.status().await.unwrap();
    assert_eq!(status.databases, vec![result.database.clone()]);
    assert!(!status.busy);
    let phases: Vec<String> = host
        .named("gamedb:progress")
        .iter()
        .map(|p| p["phase"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(phases.first().map(String::as_str), Some("reading"));
    assert_eq!(phases.last().map(String::as_str), Some("done"));
    assert!(phases.contains(&"indexing".to_string()));
    let left_beside_the_database: Vec<String> = std::fs::read_dir(profile.path().join("databases"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| {
            !name.ends_with(".kdb") && !name.ends_with("-wal") && !name.ends_with("-shm")
        })
        .collect();
    assert!(
        left_beside_the_database.is_empty(),
        "{left_beside_the_database:?}"
    );
}

#[tokio::test]
async fn searches_filter_by_player_side_event_year_rating_result_and_eco() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, _) = service(profile.path());
    let id = imported(&games, source(files.path(), "g.pgn", GAMES.as_bytes()))
        .await
        .database
        .id;
    let names = |page: GameDbPage| -> Vec<(String, String)> {
        page.games.into_iter().map(|g| (g.white, g.black)).collect()
    };
    let carlsen = || GameDbQueryFields {
        player: Some("magnus C".to_string()),
        ..query(&id)
    };
    assert_eq!(games.games(carlsen()).await.unwrap().total, 2);
    let white = GameDbQueryFields {
        side: Some(GameDbSide::White),
        ..carlsen()
    };
    assert_eq!(
        names(games.games(white).await.unwrap()),
        [("Carlsen, Magnus".to_string(), "Gukesh D".to_string())]
    );
    let against = GameDbQueryFields {
        opponent: Some("gukesh".to_string()),
        side: Some(GameDbSide::Black),
        ..carlsen()
    };
    assert_eq!(games.games(against).await.unwrap().total, 1);
    let cases = [
        (
            GameDbQueryFields {
                event: Some("tata".into()),
                ..query(&id)
            },
            2,
        ),
        (
            GameDbQueryFields {
                year_to: Some(2000),
                ..query(&id)
            },
            1,
        ),
        (
            GameDbQueryFields {
                year_from: Some(2024),
                year_to: Some(2024),
                ..query(&id)
            },
            2,
        ),
        (
            GameDbQueryFields {
                min_elo: Some(2800),
                ..query(&id)
            },
            0,
        ),
        (
            GameDbQueryFields {
                min_elo: Some(2700),
                ..query(&id)
            },
            2,
        ),
        (
            GameDbQueryFields {
                result: Some(GameDbResult::Black),
                ..query(&id)
            },
            1,
        ),
        (
            GameDbQueryFields {
                eco: Some("C6".into()),
                ..query(&id)
            },
            1,
        ),
        (
            GameDbQueryFields {
                player: Some("nobody".into()),
                ..query(&id)
            },
            0,
        ),
        (
            GameDbQueryFields {
                player: Some("%".into()),
                ..query(&id)
            },
            0,
        ),
    ];
    for (query, total) in cases {
        assert_eq!(
            games.games(query.clone()).await.unwrap().total,
            total,
            "{query:?}"
        );
    }
    let newest = games.games(query(&id)).await.unwrap();
    assert_eq!(newest.games[0].date.as_deref(), Some("2024.01.21"));
    let oldest = GameDbQueryFields {
        sort: Some(GameDbSort::Oldest),
        limit: 1,
        offset: 1,
        ..query(&id)
    };
    let page = games.games(oldest).await.unwrap();
    assert_eq!((page.total, page.games.len(), page.offset), (3, 1, 1));
    assert_eq!(page.games[0].date.as_deref(), Some("2024.01.20"));
}

#[tokio::test]
async fn a_games_pgn_is_its_own_text_or_written_again() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, _) = service(profile.path());
    let id = imported(&games, source(files.path(), "g.pgn", GAMES.as_bytes()))
        .await
        .database
        .id;
    let listed = games.games(query(&id)).await.unwrap().games;
    let originals = parse_pgn(GAMES);
    for row in listed {
        let pgn = games.game(&id, row.id).await.unwrap();
        let game = parse_pgn(&pgn).remove(0);
        let original = originals
            .iter()
            .find(|o| o.header("Date") == game.header("Date"))
            .unwrap();
        assert_eq!(pgn, make_pgn(original));
    }
    assert!(games.game(&id, 999).await.is_err());
    assert!(games.game("missing", 1).await.is_err());
}

#[tokio::test]
async fn a_broadcast_game_reads_back_exactly() {
    let text = "[Event \" Open 2026 \"]\n[Site \"https://example.org/open/r1/g1\"]\n\
        [Date \"2026.10.01\"]\n[Round \"1.4\"]\n[White \" Wang, Justin \"]\n[Black \"Lee, Ann\"]\n\
        [Result \"0-1\"]\n[WhiteElo \"2103\"]\n[WhiteTitle \"CM\"]\n[BlackElo \"1996\"]\n\
        [GameURL \"https://example.org/open/r1/g1\"]\n\n\
        1. e4 { [%eval 0.18] [%clk 1:30:58] } 1... c5 { [%eval 0.32] [%clk 1:30:35] } \
        2. Qh5?? { [%eval -1.5] } { Blunder. } { [%clk 1:29:00] } 2... Nf6 0-1\n";
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, _) = service(profile.path());
    let id = imported(&games, source(files.path(), "b.pgn", text.as_bytes()))
        .await
        .database
        .id;
    let row = games.games(query(&id)).await.unwrap().games.remove(0);
    let pgn = games.game(&id, row.id).await.unwrap();
    assert_eq!(pgn, make_pgn(&parse_pgn(text).remove(0)));
}

#[tokio::test]
async fn the_tree_counts_each_position_however_it_was_reached() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, _) = service(profile.path());
    let id = imported(&games, source(files.path(), "g.pgn", GAMES.as_bytes()))
        .await
        .database
        .id;
    let mut pos = rules::default_position(Variant::Chess);
    let start = games.tree(&id, gamedb::position_key(&pos)).await.unwrap();
    let total: u64 = start.iter().map(|m| m.stats.games()).sum();
    assert_eq!(total, 3);
    for san in ["e4", "e5", "Nf3", "Nc6"] {
        let m = rules::parse_san(&pos, san).unwrap();
        pos.play_unchecked(m);
    }
    let met = games.tree(&id, gamedb::position_key(&pos)).await.unwrap();
    let mut sans: Vec<(String, u64)> = met
        .iter()
        .map(|m| {
            let mv = gamedb::unpack_move(&pos, m.mv).unwrap();
            (rules::san_and_play(&mut pos.clone(), mv), m.stats.games())
        })
        .collect();
    sans.sort();
    assert_eq!(sans, [("Bb5".to_string(), 1), ("d4".to_string(), 1)]);
    let bb5 = met.iter().find(|m| m.stats.white == 1).unwrap();
    assert_eq!(bb5.stats.best_elo, (2830 + 2725) / 2);
}

fn bzipped(text: &[u8]) -> Vec<u8> {
    use std::io::Write as _;
    let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
    encoder.write_all(text).unwrap();
    encoder.finish().unwrap()
}

#[tokio::test]
async fn a_bzip2_file_imports_every_stream_and_a_damaged_one_imports_nothing() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, host) = service(profile.path());
    let cut = GAMES.find("[Event \"Club\"]").unwrap() - 40;
    let mut two_streams = bzipped(&GAMES.as_bytes()[..cut]);
    two_streams.extend(bzipped(&GAMES.as_bytes()[cut..]));
    let path = source(
        files.path(),
        "ficsgamesdb_2024_standard2000_nomovetimes_7.pgn.bz2",
        &two_streams,
    );
    let result = games
        .import(
            path,
            PgnPacking::Bzip2,
            None,
            None,
            DatabaseSource::Imported,
        )
        .await
        .unwrap();
    assert_eq!((result.added, result.skipped), (3, 2));
    assert_eq!(
        result.database.name,
        "ficsgamesdb_2024_standard2000_nomovetimes_7"
    );
    let mut damaged = bzipped(GAMES.as_bytes());
    let middle = damaged.len() / 2;
    damaged[middle] ^= 0xff;
    let path = source(files.path(), "bad.pgn.bz2", &damaged);
    let error = games
        .import(
            path,
            PgnPacking::Bzip2,
            None,
            None,
            DatabaseSource::Imported,
        )
        .await
        .unwrap_err();
    assert!(
        error.message.contains("not a readable .pgn.bz2"),
        "{}",
        error.message
    );
    let path = source(files.path(), "plain.pgn.bz2", GAMES.as_bytes());
    let error = games
        .import(
            path,
            PgnPacking::Bzip2,
            None,
            None,
            DatabaseSource::Imported,
        )
        .await
        .unwrap_err();
    assert!(
        error.message.contains("not a readable .pgn.bz2"),
        "{}",
        error.message
    );
    assert_eq!(games.status().await.unwrap().databases.len(), 1);
    let failed = host.named("gamedb:progress");
    assert_eq!(failed.last().unwrap()["phase"], "failed");
}

#[tokio::test]
async fn a_zstd_file_imports_as_its_text_and_a_damaged_one_imports_nothing() {
    use ruzstd::encoding::{CompressionLevel, compress_to_vec};
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, host) = service(profile.path());
    let packed = compress_to_vec(GAMES.as_bytes(), CompressionLevel::Fastest);
    let path = source(files.path(), "g.pgn.zst", &packed);
    let result = games
        .import(path, PgnPacking::Zstd, None, None, DatabaseSource::Imported)
        .await
        .unwrap();
    assert_eq!(result.added, 3);
    let mut damaged = packed.clone();
    let middle = damaged.len() / 2;
    damaged[middle] ^= 0xff;
    damaged.truncate(damaged.len() - 3);
    let path = source(files.path(), "bad.pgn.zst", &damaged);
    let error = games
        .import(path, PgnPacking::Zstd, None, None, DatabaseSource::Imported)
        .await
        .unwrap_err();
    assert!(
        error.message.contains("not a readable"),
        "{}",
        error.message
    );
    assert_eq!(games.status().await.unwrap().databases.len(), 1);
    let failed = host.named("gamedb:progress");
    assert_eq!(failed.last().unwrap()["phase"], "failed");
}

fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write as _;
    use zip::write::SimpleFileOptions;
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in entries {
        if name.ends_with('/') {
            writer.add_directory(*name, options).unwrap();
        } else {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
    }
    writer.finish().unwrap().into_inner()
}

const ZIP_LOCAL_HEADER_FLAGS_AT: usize = 6;
const ZIP_CENTRAL_HEADER_FLAGS_AT: usize = 8;
const ZIP_ENCRYPTED_FLAG: u8 = 1;

fn marked_encrypted(mut zip: Vec<u8>) -> Vec<u8> {
    let headers: Vec<(usize, usize)> = zip
        .windows(4)
        .enumerate()
        .filter_map(|(at, window)| match window {
            b"PK\x03\x04" => Some((at, ZIP_LOCAL_HEADER_FLAGS_AT)),
            b"PK\x01\x02" => Some((at, ZIP_CENTRAL_HEADER_FLAGS_AT)),
            _ => None,
        })
        .collect();
    for (at, flags) in headers {
        zip[at + flags] |= ZIP_ENCRYPTED_FLAG;
    }
    zip
}

#[tokio::test]
async fn a_zip_imports_every_pgn_file_it_holds_and_nothing_else() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, host) = service(profile.path());
    let unterminated = "[White \"First\"]\n[Black \"File\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0";
    let packed = zip_of(&[
        ("twic1620/", b""),
        ("twic1620/twic1620.pgn", unterminated.as_bytes()),
        (
            "twic1620/notes.txt",
            b"[White \"Not\"]\n[Black \"Games\"]\n\n1. e4 *\n",
        ),
        (
            "__MACOSX/twic1620/._twic1620.pgn",
            b"\0\x05\x16\x07 attributes",
        ),
        ("twic1620/More.PGN", GAMES.as_bytes()),
    ]);
    let path = source(files.path(), "TWIC 1620.zip", &packed);
    let result = games
        .import(path, PgnPacking::Zip, None, None, DatabaseSource::Imported)
        .await
        .unwrap();
    assert_eq!((result.added, result.skipped), (4, 2));
    assert_eq!(result.database.name, "TWIC 1620");
    let listed = games.games(query(&result.database.id)).await.unwrap();
    let mut players: Vec<String> = listed.games.iter().map(|g| g.white.clone()).collect();
    players.sort();
    assert!(players.contains(&"First".to_string()), "{players:?}");
    assert!(!players.contains(&"Not".to_string()), "{players:?}");
    let progress = host.named("gamedb:progress");
    let done = progress.last().unwrap();
    assert_eq!(done["phase"], "done");
    assert_eq!(done["totalBytes"], packed.len() as u64);
}

#[tokio::test]
async fn a_zip_with_no_pgn_or_a_damaged_or_locked_one_imports_nothing() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, _) = service(profile.path());
    let refused = |name: &str, bytes: &[u8]| {
        let path = source(files.path(), name, bytes);
        let games = &games;
        async move {
            games
                .import(path, PgnPacking::Zip, None, None, DatabaseSource::Imported)
                .await
                .unwrap_err()
                .message
        }
    };
    let scid = zip_of(&[("caissabase.si4", b"SCID"), ("readme.txt", b"hi")]);
    assert_eq!(
        refused("caissabase.zip", &scid).await,
        "That .zip holds no .pgn file."
    );
    let whole = zip_of(&[("games.pgn", GAMES.repeat(40).as_bytes())]);
    let cut = &whole[..whole.len() / 2];
    assert!(
        refused("cut.zip", cut)
            .await
            .starts_with("That .zip could not be read"),
        "a zip cut short"
    );
    let mut damaged = whole.clone();
    let middle = damaged.len() / 3;
    damaged[middle] ^= 0xff;
    assert!(
        refused("damaged.zip", &damaged)
            .await
            .starts_with("That .zip could not be read"),
        "a damaged zip"
    );
    let locked = marked_encrypted(zip_of(&[("games.pgn", GAMES.as_bytes())]));
    assert_eq!(
        refused("locked.zip", &locked).await,
        "That .zip is password-protected."
    );
    let status = games.status().await.unwrap();
    assert!(status.databases.is_empty(), "{:?}", status.databases);
    let leftovers: Vec<_> = std::fs::read_dir(profile.path().join("databases"))
        .map(|dir| {
            dir.filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name())
                .collect()
        })
        .unwrap_or_default();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

const SEVEN_ZIP_SIGNATURE_HEADER_LEN: usize = 32;

fn seven_zip(name: &str) -> &'static [u8] {
    match name {
        "mixed-lzma2" => include_bytes!("fixtures/mixed-lzma2.7z"),
        "mixed-solid-ppmd" => include_bytes!("fixtures/mixed-solid-ppmd.7z"),
        "no-pgn" => include_bytes!("fixtures/no-pgn.7z"),
        "many" => include_bytes!("fixtures/many.7z"),
        "locked" => include_bytes!("fixtures/locked.7z"),
        "locked-names" => include_bytes!("fixtures/locked-names.7z"),
        _ => panic!("no fixture {name}"),
    }
}

#[tokio::test]
async fn a_7z_imports_every_pgn_file_it_holds_solid_or_not() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, host) = service(profile.path());
    let packed = seven_zip("mixed-lzma2");
    let path = source(files.path(), "CCRL-4040.[5].pgn.7z", packed);
    let result = games
        .import(
            path,
            PgnPacking::SevenZip,
            None,
            None,
            DatabaseSource::Imported,
        )
        .await
        .unwrap();
    assert_eq!((result.added, result.skipped), (4, 2));
    assert_eq!(result.database.name, "CCRL-4040.[5]");
    let listed = games.games(query(&result.database.id)).await.unwrap();
    let players: Vec<String> = listed.games.iter().map(|g| g.white.clone()).collect();
    assert!(players.contains(&"First".to_string()), "{players:?}");
    assert!(!players.contains(&"Not".to_string()), "{players:?}");
    let done = host.named("gamedb:progress");
    let done = done.last().unwrap();
    assert_eq!(done["phase"], "done");
    assert_eq!(done["totalBytes"], packed.len() as u64);
    let path = source(
        files.path(),
        "Lumbra OTB Elite.7z",
        seven_zip("mixed-solid-ppmd"),
    );
    let result = games
        .import(
            path,
            PgnPacking::SevenZip,
            None,
            None,
            DatabaseSource::Imported,
        )
        .await
        .unwrap();
    assert_eq!((result.added, result.skipped), (4, 2));
    assert_eq!(result.database.name, "Lumbra OTB Elite");
}

#[tokio::test]
async fn a_7z_with_no_pgn_or_a_damaged_or_locked_one_imports_nothing() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, _) = service(profile.path());
    let refused = |name: &str, bytes: &[u8]| {
        let path = source(files.path(), name, bytes);
        let games = &games;
        async move {
            games
                .import(
                    path,
                    PgnPacking::SevenZip,
                    None,
                    None,
                    DatabaseSource::Imported,
                )
                .await
                .unwrap_err()
                .message
        }
    };
    assert_eq!(
        refused("lumbra si5.7z", seven_zip("no-pgn")).await,
        "That .7z holds no .pgn file."
    );
    let whole = seven_zip("many");
    let message = refused("cut.7z", &whole[..whole.len() / 2]).await;
    assert!(
        message.starts_with("That .7z could not be read"),
        "{message}"
    );
    let mut damaged = whole.to_vec();
    damaged[SEVEN_ZIP_SIGNATURE_HEADER_LEN + 8] ^= 0xff;
    let message = refused("damaged.7z", &damaged).await;
    assert!(
        message.starts_with("That .7z could not be read"),
        "{message}"
    );
    for locked in ["locked", "locked-names"] {
        assert_eq!(
            refused(&format!("{locked}.7z"), seven_zip(locked)).await,
            "That .7z is password-protected.",
            "{locked}"
        );
    }
    let status = games.status().await.unwrap();
    assert!(status.databases.is_empty(), "{:?}", status.databases);
    let leftovers: Vec<_> = std::fs::read_dir(profile.path().join("databases"))
        .map(|dir| {
            dir.filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name())
                .collect()
        })
        .unwrap_or_default();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[tokio::test]
async fn adding_to_a_database_sums_its_tree_and_a_failed_addition_leaves_it_as_it_was() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, _) = service(profile.path());
    let id = imported(&games, source(files.path(), "g.pgn", GAMES.as_bytes()))
        .await
        .database
        .id;
    let start = gamedb::position_key(&rules::default_position(Variant::Chess));
    let more = "[White \"New\"]\n[Black \"Game\"]\n[Result \"1-0\"]\n\n1. e4 c5 1-0\n";
    let added = games
        .import(
            source(files.path(), "more.pgn", more.as_bytes()),
            PgnPacking::Plain,
            Some(id.clone()),
            None,
            DatabaseSource::Imported,
        )
        .await
        .unwrap();
    assert_eq!((added.added, added.database.games), (1, 4));
    let e4 = |moves: Vec<tree::TreeMove>| {
        moves
            .into_iter()
            .find(|m| m.stats.games() >= 2)
            .map(|m| m.stats)
            .unwrap()
    };
    let before = e4(games.tree(&id, start).await.unwrap());
    assert_eq!((before.white, before.games()), (2, 2));
    let broken = [more.as_bytes(), b"\n\n"].concat();
    let mut packed = ruzstd::encoding::compress_to_vec(
        &broken.repeat(50)[..],
        ruzstd::encoding::CompressionLevel::Fastest,
    );
    packed.truncate(packed.len() - 4);
    let failed = games
        .import(
            source(files.path(), "broken.pgn.zst", &packed),
            PgnPacking::Zstd,
            Some(id.clone()),
            None,
            DatabaseSource::Imported,
        )
        .await;
    assert!(failed.is_err());
    let status = games.status().await.unwrap();
    assert_eq!(status.databases[0].games, 4);
    assert_eq!(games.games(query(&id)).await.unwrap().total, 4);
    assert_eq!(e4(games.tree(&id, start).await.unwrap()), before);
}

#[tokio::test]
async fn one_import_runs_at_a_time_and_files_of_the_profile_are_refused() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, _) = service(profile.path());
    let inside = source(profile.path(), "inside.pgn", GAMES.as_bytes());
    let error = games
        .import(
            inside,
            PgnPacking::Plain,
            None,
            None,
            DatabaseSource::Imported,
        )
        .await
        .unwrap_err();
    assert!(error.message.contains("outside"), "{}", error.message);
    let path = source(files.path(), "a.pgn", GAMES.as_bytes());
    let missing = games
        .import(
            path,
            PgnPacking::Plain,
            Some("nope".into()),
            None,
            DatabaseSource::Imported,
        )
        .await
        .unwrap_err();
    assert!(missing.message.contains("not on this computer"));
}

#[tokio::test]
async fn a_database_is_renamed_and_deleted() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, _) = service(profile.path());
    let id = imported(&games, source(files.path(), "g.pgn", GAMES.as_bytes()))
        .await
        .database
        .id;
    let _read_so_its_file_is_open = games.games(query(&id)).await.unwrap();
    let renamed = games.rename(&id, "Tata Steel 2024".into()).await.unwrap();
    assert_eq!(renamed.databases[0].name, "Tata Steel 2024");
    let deleted = games.delete(&id).await.unwrap();
    assert!(deleted.databases.is_empty());
    assert!(games.games(query(&id)).await.is_err());
    assert_eq!(
        std::fs::read_dir(profile.path().join("databases"))
            .unwrap()
            .count(),
        0
    );
}

pub(super) fn random_line(rng: &mut random::Rng, plies: usize, choices: usize) -> String {
    let mut pos = rules::default_position(Variant::Chess);
    let mut sans = Vec::new();
    for _ in 0..rng.below(plies) {
        let mut legal = pos.legal_moves();
        legal.truncate(choices);
        let Some(m) = rng.pick(&legal).copied() else {
            break;
        };
        sans.push(rules::san_and_play(&mut pos, m));
    }
    kchess_domain::pgn::pgn_from_san(&sans)
        .trim_end()
        .to_string()
}

#[test]
fn the_tree_matches_a_replay_of_random_games() {
    random::check(5, |rng| {
        let profile = tempfile::tempdir().unwrap();
        let mut pgn = String::new();
        let mut expected: HashMap<(u64, u16), u64> = HashMap::new();
        for game in 0..60 {
            let mut pos = rules::default_position(Variant::Chess);
            let mut sans = Vec::new();
            for ply in 0..rng.below(50) {
                let legal = pos.legal_moves();
                let Some(m) = rng.pick(&legal).copied() else {
                    break;
                };
                if ply < schema::INDEX_DEPTH as usize {
                    *expected
                        .entry((gamedb::position_key(&pos), gamedb::pack_move(&m)))
                        .or_default() += 1;
                }
                sans.push(rules::san_and_play(&mut pos, m));
            }
            pgn.push_str(&format!(
                "[White \"P{game}\"]\n[Black \"Q\"]\n[Result \"1/2-1/2\"]\n\n{} 1/2-1/2\n\n",
                kchess_domain::pgn::pgn_from_san(&sans).trim_end()
            ));
        }
        pgn.push_str("[White \"Live\"]\n[Black \"Game\"]\n[Result \"*\"]\n\n1. e4 e5 2. Nf3 *\n\n");
        let id = write_database(profile.path(), "R", &pgn).unwrap();
        let db =
            schema::open_read(&profile.path().join("databases").join(format!("{id}.kdb"))).unwrap();
        let keys: HashSet<u64> = expected.keys().map(|(key, _)| *key).collect();
        let rows: HashMap<(u64, u16), u64> = keys
            .into_iter()
            .flat_map(|key| {
                let moves = tree::moves(&db, key).unwrap();
                moves
                    .into_iter()
                    .map(move |m| ((key, m.mv), u64::from(m.stats.draws)))
            })
            .collect();
        assert_eq!(rows, expected);
    });
}

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn in_database(id: &str) -> LookupOptionsFields {
    LookupOptionsFields {
        database: Some(id.to_string()),
        ..LookupOptionsFields::default()
    }
}

fn counted(lookup: &SavedLookup) -> Vec<String> {
    let mut moves: Vec<String> = lookup
        .moves
        .iter()
        .map(|m| {
            format!(
                "{} {}/{}/{}",
                m.san,
                m.white.unwrap(),
                m.draws.unwrap(),
                m.black.unwrap()
            )
        })
        .collect();
    moves.sort();
    moves
}

#[tokio::test]
async fn a_lookup_lists_the_moves_and_best_rated_games_of_a_position() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, _) = service(profile.path());
    let id = imported(&games, source(files.path(), "g.pgn", GAMES.as_bytes()))
        .await
        .database
        .id;
    let found = games.lookup(START.into(), in_database(&id)).await.unwrap();
    assert!(!found.cached && !found.stale);
    let found = found.saved;
    assert_eq!(found.kind, PositionLookupKind::Database);
    assert_eq!(found.total, Some(3));
    assert_eq!(counted(&found), ["Nf3 0/1/0", "d4 0/0/1", "e4 1/0/0"]);
    assert_eq!(
        found.moves.iter().find(|m| m.san == "e4").unwrap().uci,
        "e2e4"
    );
    let listed = found.games.unwrap();
    let rows: Vec<(&str, Option<&str>, Option<i64>)> = listed
        .iter()
        .map(|game| (game.white.as_str(), game.san.as_deref(), game.year))
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2], ("Smith", Some("d4"), Some(1999)));
    assert_eq!(listed[2].winner, Some(Color::Black));
    assert!(listed[0].white_rating.is_some() && listed[1].black_rating.is_some());
    let pgn = games
        .game(&id, listed[0].id.parse().unwrap())
        .await
        .unwrap();
    assert!(pgn.contains("[Event \"Tata Steel\"]"));

    let refused = games
        .lookup(START.into(), LookupOptionsFields::default())
        .await;
    assert_eq!(refused.unwrap_err().message, "Choose a game database.");
    let missing = games.lookup(START.into(), in_database("nope")).await;
    assert_eq!(
        missing.unwrap_err().message,
        "That database is not on this computer."
    );
}

#[tokio::test]
async fn filtered_lookups_count_only_the_games_that_match() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, _) = service(profile.path());
    let id = imported(&games, source(files.path(), "g.pgn", GAMES.as_bytes()))
        .await
        .database
        .id;
    let look = async |fen: &str, options: LookupOptionsFields| {
        counted(&games.lookup(fen.into(), options).await.unwrap().saved)
    };
    let carlsen = LookupOptionsFields {
        player: Some("carlsen".into()),
        ..in_database(&id)
    };
    assert_eq!(
        look(START, carlsen.clone()).await,
        ["Nf3 0/1/0", "e4 1/0/0"]
    );
    let as_black = LookupOptionsFields {
        color: Some(Color::Black),
        ..carlsen.clone()
    };
    assert_eq!(look(START, as_black).await, ["Nf3 0/1/0"]);
    let rated = LookupOptionsFields {
        min_elo: Some(2700),
        ..in_database(&id)
    };
    assert_eq!(look(START, rated).await, ["Nf3 0/1/0", "e4 1/0/0"]);
    let old = LookupOptionsFields {
        until: Some("2000".into()),
        ..in_database(&id)
    };
    assert_eq!(look(START, old).await, ["d4 0/0/1"]);
    let nobody = LookupOptionsFields {
        player: Some("nobody".into()),
        ..in_database(&id)
    };
    assert!(look(START, nobody).await.is_empty());

    let mut pos = rules::default_position(Variant::Chess);
    for san in ["e4", "e5", "Nf3", "Nc6"] {
        let m = rules::parse_san(&pos, san).unwrap();
        pos.play_unchecked(m);
    }
    let met = rules::make_fen(&pos);
    assert_eq!(look(&met, carlsen).await, ["Bb5 1/0/0", "d4 0/1/0"]);
}

struct Own {
    profile: tempfile::TempDir,
    database: Arc<Database>,
    games: Arc<GameDbService>,
    host: Arc<TestHost>,
}

impl Own {
    async fn new(profile: tempfile::TempDir) -> Own {
        let host = TestHost::new();
        let config = Config::new(profile.path().to_path_buf());
        let database = Arc::new(Database::new(config.clone(), host.clone()));
        database
            .write_async(|ctx| crate::store::games::add_account(ctx.db, "Alice", true))
            .await
            .unwrap();
        Own {
            games: Arc::new(GameDbService::new(&config, host.clone())),
            profile,
            database,
            host,
        }
    }

    fn half_written(&self) -> Vec<String> {
        std::fs::read_dir(&self.games.inner.dir)
            .map(|entries| {
                entries
                    .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                    .filter(|name| {
                        name.ends_with(".partial")
                            || name.starts_with(".tree-")
                            || name.starts_with(".deep-")
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn keep(&self, quiet: Duration) {
        self.games.keep_own_after(Arc::clone(&self.database), quiet);
    }

    async fn reopened(self) -> Own {
        self.games.close().await;
        self.database.close_async().await;
        Own::new(self.profile).await
    }

    async fn sync(&self, games: Vec<LichessGame>) {
        self.database
            .write_async(move |ctx| {
                crate::store::games::save_games_page(ctx.host, ctx.db, "Alice", &games, &[])
            })
            .await
            .unwrap();
    }

    async fn play(&self, id: &str, finished: bool) {
        let result = if finished { "0-1" } else { "*" };
        self.play_line(id, &["f2f3", "e7e5", "g2g4", "d8h4"], result)
            .await;
    }

    async fn play_line(&self, id: &str, moves: &[&str], result: &str) {
        let finished = result != "*";
        let game = kchess_domain::library::decode_archived_game(&serde_json::json!({
            "id": id, "source": "computer", "startedAt": 1_761_091_200_000.0_f64,
            "updatedAt": 1_761_091_260_000.0_f64, "white": "Stockfish", "black": "You",
            "result": result, "reason": "checkmate",
            "timeControl": "-", "finished": finished,
            "setup": { "variant": "standard", "fen": START },
            "moves": moves,
        }))
        .unwrap();
        self.database
            .write_async(move |ctx| crate::store::library::write_game(ctx.db, &game))
            .await
            .unwrap();
    }

    async fn own(&self) -> Option<DatabaseInfo> {
        let status = self.games.status().await.unwrap();
        status
            .databases
            .into_iter()
            .find(|database| database.id == own::OWN_ID)
    }
}

const NEVER_QUIET: Duration = Duration::from_secs(3_600);

fn synced(id: &str, sans: &[&str], with_pgn: bool) -> LichessGame {
    let numbered: Vec<String> = sans
        .chunks(2)
        .enumerate()
        .map(|(n, pair)| format!("{}. {}", n + 1, pair.join(" ")))
        .collect();
    let pgn = format!(
        "[Event \"Rated blitz game\"]\n[Site \"https://lichess.org/{id}\"]\n\
         [Date \"2026.10.01\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\
         [WhiteElo \"1900\"]\n[BlackElo \"1850\"]\n\n{} 1-0\n",
        numbered.join(" ")
    );
    serde_json::from_value(serde_json::json!({
        "account": "Alice", "id": id, "createdAt": 1_759_276_800_000_i64,
        "lastMoveAt": 1_759_277_000_000_i64, "rated": true, "speed": "blitz", "perf": "blitz",
        "status": "resign", "winner": "white", "color": "white", "opponent": "Bob",
        "opponentRating": 1850, "playerRating": 1900, "ratingDiff": 6,
        "moves": sans.join(" "),
        "pgn": if with_pgn { serde_json::Value::String(pgn) } else { serde_json::Value::Null },
    }))
    .unwrap()
}

#[tokio::test]
async fn a_position_search_follows_your_games_written_afresh() {
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    own.keep(NEVER_QUIET);
    let at_start = || GameDbQueryFields {
        position: Some(START.to_string()),
        ..query(own::OWN_ID)
    };
    own.sync(vec![synced("g1", &["e4", "e5"], true)]).await;
    own.games.settle_own().await;
    assert_eq!(own.games.games(at_start()).await.unwrap().total, 1);
    own.database
        .write_async(|ctx| crate::store::games::clear_account_data(ctx.db, "Alice"))
        .await
        .unwrap();
    own.games.settle_own().await;
    assert!(own.own().await.is_none());
    own.sync(vec![
        synced("g2", &["d4", "d5"], true),
        synced("g3", &["c4", "e5"], true),
    ])
    .await;
    assert_eq!(own.games.settle_own().await.rebuilds, 3);
    assert_eq!(own.games.games(at_start()).await.unwrap().total, 2);
    own.games.close().await;
}

#[tokio::test]
async fn a_burst_of_writes_is_one_rebuild_and_a_start_catches_up() {
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    own.keep(NEVER_QUIET);
    own.sync(vec![synced("g1", &["e4", "e5"], true)]).await;
    own.sync(vec![synced("g2", &["d4", "d5"], true)]).await;
    own.play("won", true).await;
    own.sync(vec![synced("g3", &["c4", "e5"], true)]).await;
    assert_eq!(*own.games.own_report().borrow(), own::Report::default());
    assert!(own.own().await.is_none());
    let report = own.games.settle_own().await;
    assert_eq!((report.passes, report.rebuilds), (1, 1));
    assert_eq!(own.own().await.unwrap().games, 4);
    own.sync(vec![synced("g3", &["c4", "e5"], true)]).await;
    let report = own.games.settle_own().await;
    assert_eq!((report.passes, report.rebuilds), (2, 1));

    let own = own.reopened().await;
    own.keep(NEVER_QUIET);
    let report = own.games.settle_own().await;
    assert_eq!((report.passes, report.rebuilds), (1, 0));
    let own = own.reopened().await;
    own.sync(vec![synced("g4", &["Nf3", "d5"], true)]).await;
    own.keep(NEVER_QUIET);
    assert_eq!(own.games.settle_own().await.rebuilds, 1);
    assert_eq!(own.own().await.unwrap().games, 5);
    let own = own.reopened().await;
    import::remove_files(&own.games.inner.file(own::OWN_ID));
    own.keep(NEVER_QUIET);
    assert_eq!(own.games.settle_own().await.rebuilds, 1);
    assert_eq!(own.own().await.unwrap().games, 5);
    own.games.close().await;
}

#[test]
fn a_position_past_the_tree_is_found_in_every_game_that_reached_it() {
    random::check(3, |rng| {
        let profile = tempfile::tempdir().unwrap();
        let depth = schema::INDEX_DEPTH as usize;
        let mut bases: Vec<Vec<shakmaty::Move>> = Vec::new();
        while bases.len() < 3 {
            let mut pos = rules::default_position(Variant::Chess);
            let mut line = Vec::new();
            for _ in 0..depth + 40 {
                let legal = pos.legal_moves();
                let Some(m) = rng.pick(&legal).copied() else {
                    break;
                };
                pos.play_unchecked(m);
                line.push(m);
            }
            if line.len() > depth + 10 {
                bases.push(line);
            }
        }
        let knights_out_and_back = ["Nf3", "Nf6", "Ng1", "Ng8"];
        let mut pgn = String::new();
        let mut games: Vec<(Vec<shakmaty::Move>, &str)> = Vec::new();
        for game in 0..300 {
            let mut pos = rules::default_position(Variant::Chess);
            let mut moves = Vec::new();
            for _ in 0..rng.below(4) {
                for san in knights_out_and_back {
                    let m = rules::parse_san(&pos, san).unwrap();
                    pos.play_unchecked(m);
                    moves.push(m);
                }
            }
            let base = &bases[rng.below(bases.len())];
            for &m in &base[..10 + rng.below(base.len() - 10)] {
                pos.play_unchecked(m);
                moves.push(m);
            }
            for _ in 0..rng.below(20) {
                let legal = pos.legal_moves();
                let Some(m) = rng.pick(&legal).copied() else {
                    break;
                };
                pos.play_unchecked(m);
                moves.push(m);
            }
            let result = ["1-0", "0-1", "1/2-1/2"][rng.below(3)];
            let mut replay = rules::default_position(Variant::Chess);
            let text: Vec<String> = moves
                .iter()
                .enumerate()
                .map(|(ply, m)| {
                    let san = rules::san_and_play(&mut replay, *m);
                    match ply % 2 {
                        0 => format!("{}. {san}", ply / 2 + 1),
                        _ => san,
                    }
                })
                .collect();
            let elo = 2000 + rng.below(800);
            pgn.push_str(&format!(
                "[White \"P{game}\"]\n[Black \"Q\"]\n[Result \"{result}\"]\n\
                 [WhiteElo \"{elo}\"]\n[BlackElo \"{elo}\"]\n\n{} {result}\n\n",
                text.join(" ")
            ));
            games.push((moves, result));
        }
        let mut every: HashMap<(u64, String), [i64; 3]> = HashMap::new();
        let mut reached: HashMap<u64, std::collections::BTreeSet<String>> = HashMap::new();
        for (game, (moves, result)) in games.iter().enumerate() {
            let mut pos = rules::default_position(Variant::Chess);
            for m in moves {
                reached
                    .entry(gamedb::position_key(&pos))
                    .or_default()
                    .insert(format!("P{game}"));
                let counts = every
                    .entry((gamedb::position_key(&pos), rules::make_uci(m)))
                    .or_default();
                counts[match *result {
                    "1-0" => 0,
                    "1/2-1/2" => 1,
                    _ => 2,
                }] += 1;
                pos.play_unchecked(*m);
            }
        }
        let id = write_database(profile.path(), "Deep", &pgn).unwrap();
        let path = profile.path().join("databases").join(format!("{id}.kdb"));
        let everyone = LookupOptionsFields {
            player: Some("Q".into()),
            ..in_database(&id)
        };
        let rated = LookupOptionsFields {
            min_elo: Some(1),
            ..in_database(&id)
        };
        let go = AtomicBool::new(false);
        let mut fens = Vec::new();
        for _ in 0..25 {
            let base = &bases[rng.below(bases.len())];
            let mut pos = rules::default_position(Variant::Chess);
            for &m in &base[..rng.below(base.len())] {
                pos.play_unchecked(m);
            }
            fens.push((rules::make_fen(&pos), gamedb::position_key(&pos)));
        }
        let answers = || {
            let db = schema::open_read(&path).unwrap();
            fens.iter()
                .map(|(fen, key)| {
                    let all = explore::lookup(&db, &id, fen, &in_database(&id), 0, &go).unwrap();
                    let mut expected: Vec<(String, i64, i64, i64)> = every
                        .iter()
                        .filter(|((at, _), _)| at == key)
                        .map(|((_, uci), c)| (uci.clone(), c[0], c[1], c[2]))
                        .collect();
                    expected.sort();
                    let mut got: Vec<(String, i64, i64, i64)> = all
                        .moves
                        .iter()
                        .map(|m| {
                            (
                                m.uci.clone(),
                                m.white.unwrap_or(0),
                                m.draws.unwrap_or(0),
                                m.black.unwrap_or(0),
                            )
                        })
                        .collect();
                    got.sort();
                    assert_eq!(got, expected, "{fen}");
                    for filter in [&everyone, &rated] {
                        let filtered = explore::lookup(&db, &id, fen, filter, 0, &go).unwrap();
                        assert_eq!(filtered.moves, all.moves, "{fen}");
                        assert_eq!(filtered.total, all.total, "{fen}");
                        assert_eq!(filtered.games, all.games, "{fen}");
                    }
                    let expected = reached.get(key).cloned().unwrap_or_default();
                    let wins: std::collections::BTreeSet<String> = expected
                        .iter()
                        .filter(|white| {
                            let game: usize = white[1..].parse().unwrap();
                            games[game].1 == "1-0"
                        })
                        .cloned()
                        .collect();
                    let listed = explore::Listed::default();
                    for (filter, wanted) in [
                        (GameDbQueryFields::default(), &expected),
                        (
                            GameDbQueryFields {
                                opponent: Some("q".into()),
                                min_elo: Some(1),
                                ..GameDbQueryFields::default()
                            },
                            &expected,
                        ),
                        (
                            GameDbQueryFields {
                                result: Some(GameDbResult::White),
                                ..GameDbQueryFields::default()
                            },
                            &wins,
                        ),
                    ] {
                        for sort in [
                            GameDbSort::Newest,
                            GameDbSort::Oldest,
                            GameDbSort::Rating,
                            GameDbSort::Interest,
                        ] {
                            let mut pages = Vec::new();
                            loop {
                                let page = explore::games_at(
                                    &db,
                                    &GameDbQueryFields {
                                        database: id.clone(),
                                        position: Some(fen.clone()),
                                        sort: Some(sort),
                                        offset: pages.len() as u32,
                                        limit: 7,
                                        ..filter.clone()
                                    },
                                    &listed,
                                    &go,
                                )
                                .unwrap();
                                assert_eq!(page.total as usize, wanted.len(), "{fen}");
                                if page.games.is_empty() {
                                    break;
                                }
                                pages.extend(page.games);
                            }
                            let names: std::collections::BTreeSet<String> =
                                pages.iter().map(|row| row.white.clone()).collect();
                            assert_eq!(names.len(), pages.len(), "each game once: {fen}");
                            assert_eq!(&names, wanted, "{fen}");
                            let ids: Vec<u64> = pages.iter().map(|row| row.id).collect();
                            let unpositioned: Vec<u64> = search::games(
                                &db,
                                &GameDbQueryFields {
                                    database: id.clone(),
                                    sort: Some(sort),
                                    limit: u32::MAX,
                                    ..filter.clone()
                                },
                            )
                            .unwrap()
                            .games
                            .iter()
                            .map(|row| row.id)
                            .filter(|game| ids.contains(game))
                            .collect();
                            assert_eq!(ids, unpositioned, "as a search without a position: {fen}");
                            let mut by_id = ids.clone();
                            by_id.sort_unstable();
                            match sort {
                                GameDbSort::Oldest => assert_eq!(ids, by_id),
                                GameDbSort::Newest => {
                                    by_id.reverse();
                                    assert_eq!(ids, by_id);
                                }
                                GameDbSort::Rating => assert!(
                                    pages
                                        .windows(2)
                                        .all(|pair| pair[0].white_elo >= pair[1].white_elo),
                                    "best rated first: {fen}"
                                ),
                                GameDbSort::Interest => {
                                    let scores: Vec<i64> =
                                        ids.iter().map(|id| interest_of(&db, *id)).collect();
                                    assert!(scores.is_sorted_by(|a, b| a >= b), "{scores:?}");
                                }
                            }
                        }
                    }
                    all
                })
                .collect::<Vec<_>>()
        };
        let indexed = answers();
        assert!(
            indexed.iter().any(|found| !found.moves.is_empty()),
            "some position was found"
        );
        let buckets = || -> Vec<(i64, Vec<u8>)> {
            let db = schema::open_read(&path).unwrap();
            let mut select = db
                .prepare("SELECT bucket, entries FROM deep ORDER BY bucket")
                .unwrap();
            select
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
                .map(|row| row.unwrap())
                .collect()
        };
        let scores = || -> Vec<(i64, i64)> {
            let db = schema::open_read(&path).unwrap();
            let mut select = db
                .prepare("SELECT game, score FROM interest ORDER BY game")
                .unwrap();
            select
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
                .map(|row| row.unwrap())
                .collect()
        };
        let scored = scores();
        assert!(!scored.is_empty());
        let imported = buckets();
        assert!(!imported.is_empty());
        {
            let db = rusqlite::Connection::open(&path).unwrap();
            db.execute_batch("DELETE FROM deep; UPDATE meta SET deep_built = 0;")
                .unwrap();
        }
        assert_eq!(answers(), indexed, "replaying every game answers alike");
        {
            let db = rusqlite::Connection::open(&path).unwrap();
            db.execute_batch("DELETE FROM interest; UPDATE meta SET interest_built = 0;")
                .unwrap();
        }
        schema::upgrade(&path, || false).unwrap();
        assert_eq!(buckets(), imported, "built as the import built it");
        assert_eq!(scores(), scored, "scored as the import scored them");
        assert_eq!(answers(), indexed);
    });
}

#[test]
fn a_stopped_lookup_ends_as_cancelled() {
    let profile = tempfile::tempdir().unwrap();
    let id = write_database(profile.path(), "S", GAMES).unwrap();
    let db =
        schema::open_read(&profile.path().join("databases").join(format!("{id}.kdb"))).unwrap();
    let carlsen = LookupOptionsFields {
        player: Some("carlsen".into()),
        ..in_database(&id)
    };
    let stopped = AtomicBool::new(true);
    let error = explore::lookup(&db, &id, START, &carlsen, 0, &stopped).unwrap_err();
    assert!(error.aborted, "{error:?}");
    let go = AtomicBool::new(false);
    assert!(explore::lookup(&db, &id, START, &carlsen, 0, &go).is_ok());
}

#[tokio::test]
async fn an_older_file_answers_alike_and_gains_the_replay_and_word_indexes() {
    let profile = tempfile::tempdir().unwrap();
    let id = write_database(profile.path(), "Old", GAMES).unwrap();
    let path = profile.path().join("databases").join(format!("{id}.kdb"));
    let filters = [
        LookupOptionsFields {
            player: Some("carlsen".into()),
            ..in_database(&id)
        },
        LookupOptionsFields {
            min_elo: Some(1),
            ..in_database(&id)
        },
        LookupOptionsFields {
            since: Some("1900".into()),
            ..in_database(&id)
        },
    ];
    let go = AtomicBool::new(false);
    let searches = ["carlsen", "magnus c", "gukesh", "zz"].map(|player| GameDbQueryFields {
        database: id.clone(),
        player: Some(player.into()),
        limit: 50,
        ..GameDbQueryFields::default()
    });
    let answers = || {
        let db = schema::open_read(&path).unwrap();
        let looked: Vec<_> = filters
            .iter()
            .map(|options| {
                let found = explore::lookup(&db, &id, START, options, 0, &go).unwrap();
                (found.moves, found.games)
            })
            .collect();
        let searched: Vec<_> = searches
            .iter()
            .map(|query| search::games(&db, query).unwrap().games)
            .collect();
        (looked, searched)
    };
    let words = |db: &rusqlite::Connection| -> Vec<(String, i64)> {
        let mut rows = Vec::new();
        for table in ["player_words", "event_words"] {
            let mut select = db
                .prepare(&format!("SELECT word, id FROM {table} ORDER BY word, id"))
                .unwrap();
            let found = select
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap();
            rows.extend(found.map(|row| row.unwrap()));
        }
        rows
    };
    let indexed = answers();
    assert!(indexed.0.iter().all(|(moves, _)| !moves.is_empty()));
    assert!(indexed.1[..3].iter().all(|rows| !rows.is_empty()));
    assert!(indexed.1[3].is_empty());
    let imported = words(&schema::open_read(&path).unwrap());
    assert!(
        imported.contains(&("magnus".to_string(), 1)),
        "{imported:?}"
    );
    let replay_index = |db: &rusqlite::Connection| -> bool {
        db.query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'games_replay')",
            [],
            |row| row.get(0),
        )
        .unwrap()
    };
    {
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "DROP INDEX games_replay; DROP TABLE player_words; DROP TABLE event_words;
             PRAGMA user_version = 1;",
        )
        .unwrap();
    }
    assert_eq!(answers(), indexed);

    let (games, _) = service(profile.path());
    games
        .lookup(START.into(), filters[0].clone())
        .await
        .unwrap();
    games.inner.upgrades.finished(&id).await;
    let db = schema::open_read(&path).unwrap();
    assert!(replay_index(&db));
    assert_eq!(words(&db), imported);
    drop(db);
    assert_eq!(answers(), indexed);
    games.close().await;
}

#[test]
fn a_rating_most_games_have_is_counted_from_the_replay_index_alone() {
    let pgn: String = (0..100)
        .map(|n| {
            let result = ["1-0", "0-1", "1/2-1/2"][n % 3];
            let elo = match n {
                0..3 => 2700,
                3..10 => 1900,
                _ => 2300,
            };
            let unrated = n % 11 == 10;
            let elos = if unrated {
                String::new()
            } else {
                format!("[WhiteElo \"{elo}\"]\n[BlackElo \"{elo}\"]\n")
            };
            format!(
                "[Event \"Open\"]\n[White \"Kamsky, G\"]\n[Black \"Short, N\"]\n[Round \"{n}\"]\n\
                 [Date \"{}.01.01\"]\n[Result \"{result}\"]\n[ECO \"C20\"]\n{elos}\n\
                 1. e4 e5 {result}\n\n",
                2020 + n % 4,
            )
        })
        .collect();
    let profile = tempfile::tempdir().unwrap();
    let id = write_database(profile.path(), "Rated", &pgn).unwrap();
    let path = profile.path().join("databases").join(format!("{id}.kdb"));
    let rated = |elo| GameDbQueryFields {
        min_elo: Some(elo),
        ..GameDbQueryFields::default()
    };
    let covered = |elo| {
        [
            rated(elo),
            GameDbQueryFields {
                year_from: Some(2021),
                year_to: Some(2022),
                ..rated(elo)
            },
            GameDbQueryFields {
                result: Some(GameDbResult::Draw),
                ..rated(elo)
            },
        ]
    };
    let uncovered = [
        GameDbQueryFields::default(),
        GameDbQueryFields {
            player: Some("kamsky".into()),
            ..rated(2000)
        },
        GameDbQueryFields {
            opponent: Some("short".into()),
            ..rated(2000)
        },
        GameDbQueryFields {
            event: Some("open".into()),
            ..rated(2000)
        },
        GameDbQueryFields {
            eco: Some("C2".into()),
            ..rated(2000)
        },
        GameDbQueryFields {
            min_moves: Some(1),
            ..rated(2000)
        },
        GameDbQueryFields {
            max_moves: Some(1),
            ..rated(2000)
        },
    ];
    let count = |db: &rusqlite::Connection, query: &GameDbQueryFields, from_replay_index: bool| {
        let (clauses, args) = search::filters(query, 1, true);
        let sql = search::count_sql(db, query, &clauses).unwrap();
        let plan: Vec<String> = db
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap()
            .query_map(rusqlite::params_from_iter(&args), |row| row.get(3))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let named = sql.contains("INDEXED BY games_replay");
        assert_eq!(named, from_replay_index, "{query:?}");
        if from_replay_index {
            assert_eq!(plan, ["SCAN g USING COVERING INDEX games_replay"]);
        }
        let matching = search::ids(db, query).unwrap().len() as u64;
        assert!(matching > 0, "{query:?}");
        assert_eq!(search::games(db, query).unwrap().total, matching);
    };
    let counts = |indexed: bool| {
        let db = schema::open_read(&path).unwrap();
        for query in covered(2000).iter().chain(&covered(2300)) {
            count(&db, query, indexed);
        }
        for query in covered(2700).iter().chain(&uncovered) {
            count(&db, query, false);
        }
    };
    counts(true);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("DROP INDEX games_replay;")
        .unwrap();
    counts(false);
}

pub(super) fn every_kind_of_search() -> Vec<GameDbQueryFields> {
    let all = GameDbQueryFields {
        limit: 200,
        ..GameDbQueryFields::default()
    };
    let player = |side| GameDbQueryFields {
        player: Some("kam".into()),
        side: Some(side),
        ..all.clone()
    };
    let either = player(GameDbSide::Either);
    vec![
        player(GameDbSide::White),
        player(GameDbSide::Black),
        either.clone(),
        GameDbQueryFields {
            opponent: Some("short".into()),
            ..all.clone()
        },
        GameDbQueryFields {
            event: Some("open".into()),
            ..all.clone()
        },
        GameDbQueryFields {
            eco: Some("C2".into()),
            ..all.clone()
        },
        GameDbQueryFields {
            min_elo: Some(2300),
            ..all.clone()
        },
        GameDbQueryFields {
            min_elo: Some(2700),
            ..all.clone()
        },
        GameDbQueryFields {
            player: Some("!".into()),
            ..all.clone()
        },
        all.clone(),
        GameDbQueryFields {
            result: Some(GameDbResult::Draw),
            ..all.clone()
        },
        GameDbQueryFields {
            year_from: Some(2021),
            year_to: Some(2022),
            ..all.clone()
        },
        GameDbQueryFields {
            min_moves: Some(1),
            max_moves: Some(9),
            ..all
        },
        GameDbQueryFields {
            opponent: Some("short".into()),
            ..either.clone()
        },
        GameDbQueryFields {
            result: Some(GameDbResult::White),
            ..either.clone()
        },
        GameDbQueryFields {
            year_from: Some(2022),
            ..either
        },
    ]
}

const FOUND_BY_ONE_INDEX: usize = 9;

pub(super) fn write_games_of_every_kind(profile: &Path) -> std::path::PathBuf {
    let pgn: String = (0..60)
        .map(|n| {
            let (white, black) = [("Kamsky, G", "Short, N"), ("Short, N", "Kamsky, G")][n % 2];
            let elo = if n < 3 { 2750 } else { 2350 };
            let result = ["1-0", "0-1", "1/2-1/2"][n % 3];
            format!(
                "[Event \"Open\"]\n[White \"{white}\"]\n[Black \"{black}\"]\n[Round \"{n}\"]\n\
                 [Date \"{}.01.01\"]\n[Result \"{result}\"]\n[ECO \"C20\"]\n\
                 [WhiteElo \"{elo}\"]\n[BlackElo \"{elo}\"]\n\n1. e4 e5 {result}\n\n",
                2020 + n % 4,
            )
        })
        .collect();
    let id = write_database(profile, "Kinds", &pgn).unwrap();
    profile.join("databases").join(format!("{id}.kdb"))
}

fn begin_an_import(db: &rusqlite::Connection) {
    db.execute("INSERT INTO imports (id, started_at) VALUES (2, 1)", [])
        .unwrap();
}

fn import_again(db: &rusqlite::Connection, games: std::ops::RangeInclusive<i64>) {
    let columns = "white, black, event, date, date_key, year, rating, low_elo, result, eco,
                   plies, moves";
    db.execute(
        &format!(
            "INSERT INTO games (import_id, {columns})
             SELECT 2, {columns} FROM games WHERE id BETWEEN ?1 AND ?2"
        ),
        [games.start(), games.end()],
    )
    .unwrap();
    db.execute_batch(
        "INSERT OR IGNORE INTO interest (game, score) SELECT id, 5 FROM games WHERE import_id = 2",
    )
    .unwrap();
}

#[test]
fn an_unfinished_import_shows_in_no_search_until_it_finishes() {
    let profile = tempfile::tempdir().unwrap();
    let path = write_games_of_every_kind(profile.path());
    let db = schema::open_read(&path).unwrap();
    let write = rusqlite::Connection::open(&path).unwrap();
    let sorts = [
        GameDbSort::Newest,
        GameDbSort::Oldest,
        GameDbSort::Rating,
        GameDbSort::Interest,
    ];
    let found = || -> Vec<Vec<u64>> {
        every_kind_of_search()
            .iter()
            .map(|query| {
                let exported: Vec<u64> = search::ids(&db, query)
                    .unwrap()
                    .into_iter()
                    .map(|id| id as u64)
                    .collect();
                for sort in sorts {
                    let query = GameDbQueryFields {
                        sort: Some(sort),
                        ..query.clone()
                    };
                    let page = search::games(&db, &query).unwrap();
                    let mut listed: Vec<u64> = page.games.iter().map(|game| game.id).collect();
                    listed.sort_unstable();
                    assert_eq!(listed, exported, "{query:?}");
                    assert_eq!(page.total, exported.len() as u64, "{query:?}");
                }
                exported
            })
            .collect()
    };
    let before = found();
    begin_an_import(&write);
    assert_eq!(found(), before);
    import_again(&write, 1..=60);
    assert_eq!(found(), before);
    write
        .execute("UPDATE imports SET finished_at = 2 WHERE id = 2", [])
        .unwrap();
    for (after, before) in found().iter().zip(&before) {
        assert_eq!(after.len(), 2 * before.len());
    }
}

#[test]
fn an_import_that_begins_during_a_search_does_not_show_in_it() {
    let profile = tempfile::tempdir().unwrap();
    let path = write_games_of_every_kind(profile.path());
    let undo = rusqlite::Connection::open(&path).unwrap();
    undo.execute_batch("PRAGMA synchronous = OFF").unwrap();
    for query in &every_kind_of_search()[..FOUND_BY_ONE_INDEX] {
        let mut db = schema::open_read(&path).unwrap();
        let expected = search::ids(&db, query).unwrap();
        let mut begun = 0;
        for begins_at in 0..40 {
            let write = rusqlite::Connection::open(&path).unwrap();
            write.execute_batch("PRAGMA synchronous = OFF").unwrap();
            let mut looks = 0;
            db.progress_handler(
                20,
                Some(move || {
                    if looks == begins_at {
                        begin_an_import(&write);
                        import_again(&write, 1..=60);
                    }
                    looks += 1;
                    false
                }),
            )
            .unwrap();
            let page = search::games(&db, query).unwrap();
            db.progress_handler(0, None::<fn() -> bool>).unwrap();
            let mut listed: Vec<i64> = page.games.iter().map(|game| game.id as i64).collect();
            listed.sort_unstable();
            assert_eq!(listed, expected, "{begins_at}: {query:?}");
            assert_eq!(
                page.total as usize,
                expected.len(),
                "{begins_at}: {query:?}"
            );
            begun += undo
                .execute("DELETE FROM imports WHERE id = 2", [])
                .unwrap();
            undo.execute("DELETE FROM games WHERE import_id = 2", [])
                .unwrap();
        }
        assert!(begun > 0, "{query:?}");
    }
}

fn opens_games(db: &rusqlite::Connection, sql: &str, args: &[rusqlite::types::Value]) -> bool {
    let games: i64 = db
        .query_row(
            "SELECT rootpage FROM sqlite_master WHERE type = 'table' AND name = 'games'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let steps: Vec<(String, i64, i64)> = db
        .prepare(&format!("EXPLAIN {sql}"))
        .unwrap()
        .query_map(rusqlite::params_from_iter(args), |row| {
            Ok((row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let cursors: Vec<i64> = steps
        .iter()
        .filter(|(step, _, root)| step == "OpenRead" && *root == games)
        .map(|(_, cursor, _)| *cursor)
        .collect();
    steps
        .iter()
        .any(|(step, cursor, _)| step == "Column" && cursors.contains(cursor))
}

#[test]
fn a_search_by_one_name_opening_or_rating_is_counted_without_opening_its_games() {
    let profile = tempfile::tempdir().unwrap();
    let path = write_games_of_every_kind(profile.path());
    let write = rusqlite::Connection::open(&path).unwrap();
    write
        .execute_batch(
            "WITH RECURSIVE more(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM more WHERE n < 3000)
             INSERT INTO games (import_id, white, black, event, date_key, year, rating, low_elo,
                                result, eco, plies, moves)
             SELECT 1, 100 + n, 5000 + n, 100 + n % 20, 20200101 + n % 900, 2020, 1500,
                    1500 + n % 300, 0, 'A00', 2, zeroblob(100)
             FROM more;
             ANALYZE;",
        )
        .unwrap();
    let db = schema::open_read(&path).unwrap();
    let opened = |query: &GameDbQueryFields| {
        let (clauses, args) = search::filters(query, 1, true);
        let clauses = search::without_reading_imports(&db, query, clauses).unwrap();
        let count = search::count_sql(&db, query, &clauses).unwrap();
        let newest = format!(
            "SELECT g.id FROM games g WHERE {clauses}
             ORDER BY g.date_key DESC, g.id DESC LIMIT 20"
        );
        (
            opens_games(&db, &count, &args),
            opens_games(&db, &newest, &args),
        )
    };
    let searches = every_kind_of_search();
    let (by_one_index, others) = searches.split_at(FOUND_BY_ONE_INDEX);
    for query in by_one_index {
        let (counting, listing) = opened(query);
        assert!(!counting, "{query:?}");
        let has_dates_in_its_index = query.event.is_some()
            || matches!(query.side, Some(GameDbSide::White | GameDbSide::Black));
        assert!(!listing || !has_dates_in_its_index, "{query:?}");
    }
    for query in others {
        let (clauses, _) = search::filters(query, 1, true);
        let kept = search::without_reading_imports(&db, query, clauses.clone()).unwrap();
        assert_eq!(kept, clauses, "{query:?}");
    }
    begin_an_import(&write);
    import_again(&write, 1..=1);
    for query in by_one_index {
        let (clauses, _) = search::filters(query, 1, true);
        let kept = search::without_reading_imports(&db, query, clauses.clone()).unwrap();
        assert_eq!(kept, clauses, "{query:?}");
    }
}

fn filtered(text: &str, kept: &'static [&'static str], chunk: usize) -> String {
    use std::io::Read as _;
    let keep: import::Keep = Box::new(move |headers| {
        let headers = String::from_utf8_lossy(headers);
        kept.iter()
            .any(|white| headers.contains(&format!("[White \"{white}\"]")))
    });
    let reader = std::io::BufReader::new(std::io::Cursor::new(text.as_bytes().to_vec()));
    let mut filter = import::HeaderFilter::new(reader, keep);
    let (mut out, mut buf) = (Vec::new(), vec![0; chunk]);
    loop {
        let n = filter.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn a_header_filter_passes_on_only_the_games_it_keeps_whole() {
    let a = "[White \"A\"]\n[Black \"B\"]\n\n1. e4 { [%clk 0:03:00] } 1... e5\n2. Nf3 1-0\n\n";
    let b = "[White \"B\"]\n[Black \"A\"]\n\n1. d4 d5 0-1\n\n";
    let c = "[White \"C\"]\n[Black \"A\"]\n\n1. c4 1/2-1/2\n";
    let d = "[White \"D\"]\n[Black \"A\"]";
    let text = format!("A comment before any game.\n\n{a}{b}{c}\n{d}");
    for chunk in [1, 7, 4096] {
        assert_eq!(filtered(&text, &["A", "C"], chunk), format!("{a}{c}\n"));
        assert_eq!(filtered(&text, &["B", "D"], chunk), format!("{b}{d}"));
        assert_eq!(filtered(&text, &[], chunk), "");
    }
    let games = parse_pgn(&filtered(&text, &["A", "C"], 64));
    assert_eq!(games.len(), 2);
}

#[test]
fn a_game_with_huge_headers_is_left_out() {
    let huge = format!(
        "[White \"A\"]\n[Annotator \"{}\"]\n\n1. e4 1-0\n\n",
        "x".repeat(70 * 1024)
    );
    let small = "[White \"A\"]\n\n1. d4 0-1\n\n";
    assert_eq!(filtered(&format!("{huge}{small}"), &["A"], 4096), small);
}

const SHAPED: &str = r#"[White "Carlsbad"]
[Black "A"]
[Result "1/2-1/2"]
[TimeControl "5400+30"]

1. d4 d5 2. c4 e6 3. Nc3 Nf6 4. Bg5 Be7 5. e3 O-O 6. Nf3 Nbd7 7. cxd5 exd5 8. Bd3 c6
9. Qc2 Re8 10. O-O Nf8 1/2-1/2

[White "Isolated"]
[Black "B"]
[Result "1-0"]
[TimeControl "180+2"]

1. d4 d5 2. c4 e6 3. Nc3 c5 4. cxd5 exd5 5. Nf3 Nc6 6. g3 Nf6 7. Bg2 Be7 8. O-O O-O
9. dxc5 Bxc5 10. Na4 Be7 11. Be3 Re8 12. Rc1 Bg4 1-0

[White "Ending"]
[Black "C"]
[Result "1/2-1/2"]
[TimeControl "60"]
[SetUp "1"]
[FEN "4k3/8/3b4/8/8/8/8/R3K3 w - - 0 1"]

1. Ra8+ Ke7 2. Ra7+ Kd8 3. Ra8+ Ke7 1/2-1/2

[White "Short"]
[Black "D"]
[Result "*"]

1. e4 e5 *
"#;

#[tokio::test]
async fn a_deep_search_keeps_the_games_of_a_length_speed_material_structure_and_pieces() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, _) = service(profile.path());
    let id = imported(&games, source(files.path(), "s.pgn", SHAPED.as_bytes()))
        .await
        .database
        .id;
    let found = async |query: GameDbQueryFields| -> Vec<String> {
        let mut found: Vec<String> = games
            .games(query)
            .await
            .unwrap()
            .games
            .into_iter()
            .map(|g| g.white)
            .collect();
        found.sort();
        found
    };
    let base = || query(&id);
    let cases: [(GameDbQueryFields, &[&str]); 18] = [
        (
            GameDbQueryFields {
                player: Some("Isolated".into()),
                structure: Some(GameDbStructure::IsolatedQueenPawn),
                ..base()
            },
            &["Isolated"],
        ),
        (
            GameDbQueryFields {
                min_moves: Some(10),
                ..base()
            },
            &["Carlsbad", "Isolated"],
        ),
        (
            GameDbQueryFields {
                max_moves: Some(3),
                ..base()
            },
            &["Ending", "Short"],
        ),
        (
            GameDbQueryFields {
                speed: Some(Speed::Classical),
                ..base()
            },
            &["Carlsbad"],
        ),
        (
            GameDbQueryFields {
                speed: Some(Speed::Blitz),
                ..base()
            },
            &["Isolated"],
        ),
        (
            GameDbQueryFields {
                speed: Some(Speed::Bullet),
                ..base()
            },
            &["Ending"],
        ),
        (
            GameDbQueryFields {
                material: Some("R vs B".into()),
                ..base()
            },
            &["Ending"],
        ),
        (
            GameDbQueryFields {
                material: Some("kb-kr".into()),
                ..base()
            },
            &["Ending"],
        ),
        (
            GameDbQueryFields {
                structure: Some(GameDbStructure::Carlsbad),
                ..base()
            },
            &["Carlsbad"],
        ),
        (
            GameDbQueryFields {
                structure: Some(GameDbStructure::IsolatedQueenPawn),
                ..base()
            },
            &["Isolated"],
        ),
        (
            GameDbQueryFields {
                structure: Some(GameDbStructure::Carlsbad),
                speed: Some(Speed::Blitz),
                ..base()
            },
            &[],
        ),
        (
            GameDbQueryFields {
                structure: Some(GameDbStructure::IsolatedQueenPawn),
                position: Some(
                    "rnbqkbnr/ppp2ppp/4p3/3p4/2PP4/8/PP2PPPP/RNBQKBNR w KQkq - 0 3".into(),
                ),
                ..base()
            },
            &["Isolated"],
        ),
        (
            GameDbQueryFields {
                structure: Some(GameDbStructure::Stonewall),
                ..base()
            },
            &[],
        ),
        (
            GameDbQueryFields {
                pieces: Some("Na4".into()),
                ..base()
            },
            &["Isolated"],
        ),
        (
            GameDbQueryFields {
                pieces: Some("Bg5".into()),
                ..base()
            },
            &["Carlsbad", "Isolated"],
        ),
        (
            GameDbQueryFields {
                pieces: Some("nc3 v Nc6".into()),
                ..base()
            },
            &["Isolated"],
        ),
        (
            GameDbQueryFields {
                pieces: Some("Ra7 vs Kd8".into()),
                ..base()
            },
            &[],
        ),
        (
            GameDbQueryFields {
                pieces: Some("Bg5".into()),
                speed: Some(Speed::Classical),
                ..base()
            },
            &["Carlsbad"],
        ),
    ];
    for (query, expected) in cases {
        assert_eq!(found(query.clone()).await, expected, "{query:?}");
    }
    let page = games
        .games(GameDbQueryFields {
            speed: Some(Speed::Blitz),
            min_moves: Some(1),
            offset: 0,
            limit: 1,
            ..base()
        })
        .await
        .unwrap();
    assert_eq!((page.total, page.games.len()), (1, 1));
    let refused = games
        .games(GameDbQueryFields {
            material: Some("X vs Y".into()),
            ..base()
        })
        .await;
    assert!(refused.is_err());
    let refused = games
        .games(GameDbQueryFields {
            pieces: Some("Nz9".into()),
            ..base()
        })
        .await;
    assert!(refused.is_err());
}

#[tokio::test]
async fn a_cancelled_import_leaves_no_database() {
    let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (games, host) = service(profile.path());
    games.hold_imports();
    let path = source(files.path(), "held.pgn", GAMES.as_bytes());
    let games = Arc::new(games);
    let running = {
        let games = Arc::clone(&games);
        tokio::spawn(async move {
            games
                .import(
                    path,
                    PgnPacking::Plain,
                    None,
                    None,
                    DatabaseSource::Imported,
                )
                .await
        })
    };
    while host.named("gamedb:progress").is_empty() {
        tokio::task::yield_now().await;
    }
    games.cancel();
    assert!(running.await.unwrap().is_err());
    assert_eq!(
        host.named("gamedb:progress").last().unwrap()["phase"],
        "cancelled"
    );
    let status = games.status().await.unwrap();
    assert!(status.databases.is_empty() && !status.busy);
    let left = std::fs::read_dir(profile.path().join("databases"))
        .unwrap()
        .count();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn closing_ends_a_rebuild_and_leaves_nothing_half_written() {
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    let moves = ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6"];
    let many: Vec<LichessGame> = (0..3_000)
        .map(|n| synced(&format!("g{n}"), &moves, true))
        .collect();
    own.sync(many).await;
    own.keep(NEVER_QUIET);
    let mut report = own.games.own_report();
    let settled = {
        let games = Arc::clone(&own.games);
        tokio::spawn(async move { games.settle_own().await })
    };
    report.wait_for(|report| report.building).await.unwrap();
    tokio::time::timeout(Duration::from_secs(60), own.games.close())
        .await
        .expect("closing waits for the rebuild to end");

    settled.await.unwrap();
    assert!(!own.games.own_report().borrow().building);
    assert_eq!(own.half_written(), Vec::<String>::new());
    let own = own.reopened().await;
    own.keep(NEVER_QUIET);
    own.games.settle_own().await;
    assert_eq!(own.own().await.unwrap().games, 3_000);
    assert_eq!(own.half_written(), Vec::<String>::new());
    own.games.close().await;
}

#[tokio::test]
async fn a_rebuild_waits_for_the_import_running() {
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    own.keep(NEVER_QUIET);

    own.games.hold_imports();
    let files = tempfile::tempdir().unwrap();
    let path = source(files.path(), "held.pgn", GAMES.as_bytes());
    let importing = {
        let games = Arc::clone(&own.games);
        tokio::spawn(async move {
            games
                .import(
                    path,
                    PgnPacking::Plain,
                    None,
                    None,
                    DatabaseSource::Imported,
                )
                .await
        })
    };
    while own.host.named("gamedb:progress").is_empty() {
        tokio::task::yield_now().await;
    }
    own.sync(vec![synced("g1", &["e4", "e5"], true)]).await;
    let settled = {
        let games = Arc::clone(&own.games);
        tokio::spawn(async move { games.settle_own().await })
    };
    own.games.cancel();
    assert!(importing.await.unwrap().is_err());
    assert_eq!(settled.await.unwrap().rebuilds, 1);

    let events = own.host.events();
    let ended = events
        .iter()
        .position(|(name, body)| name == "gamedb:progress" && body["phase"] == "cancelled")
        .expect("the import ended");
    let rebuilt = events
        .iter()
        .position(|(name, body)| {
            name == "profile:changed" && body["areas"] == serde_json::json!(["gameDb"])
        })
        .expect("Your games was written");
    assert!(ended < rebuilt, "{events:?}");
    assert_eq!(own.own().await.unwrap().games, 1);
    own.games.close().await;
}

#[tokio::test]
async fn your_games_of_an_earlier_release_follow_a_change_while_their_upgrade_waits() {
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    own.sync(vec![synced("g1", &["e4", "e5"], true)]).await;
    own.keep(NEVER_QUIET);
    own.games.settle_own().await;
    let path = own.games.inner.file(own::OWN_ID);
    let mut own = own.reopened().await;
    for (changed, games) in [(false, 1), (true, 2)] {
        upgrades::tests::write_as(&path, 5);
        let turn = Arc::clone(&own.games.inner.upgrades.one_at_a_time)
            .acquire_owned()
            .await
            .unwrap();
        if changed {
            own.sync(vec![synced("g2", &["d4", "d5"], true)]).await;
        }
        own.keep(NEVER_QUIET);
        let report = own.games.settle_own().await;
        assert_eq!(
            (report.rebuilds, report.from_every_game),
            (u64::from(changed), 0)
        );
        assert_eq!(own.own().await.unwrap().games, games);
        assert_eq!(upgrades::tests::is_current(&path), changed);
        drop(turn);
        own.games.inner.upgrades.finished(own::OWN_ID).await;
        assert!(upgrades::tests::is_current(&path));
        own = own.reopened().await;
    }
    own.games.close().await;
}

#[tokio::test]
async fn no_upgrade_of_your_games_begins_while_they_are_followed_or_written_afresh() {
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    own.sync(vec![synced("g1", &["e4", "e5"], true)]).await;
    own.keep(NEVER_QUIET);
    let mut before = own.games.settle_own().await;
    let path = own.games.inner.file(own::OWN_ID);
    for (id, afresh) in [("g2", false), ("g3", true)] {
        let other = rusqlite::Connection::open(&path).unwrap();
        if afresh {
            other
                .execute_batch("UPDATE imports SET file = 'another way'")
                .unwrap();
        }
        own.sync(vec![synced(id, &["d4", "d5"], true)]).await;
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let games = Arc::clone(&own.games);
        let settled = tokio::spawn(async move { games.settle_own().await });
        let held = || own.games.inner.upgrades.held_by_a_writer(own::OWN_ID);
        while !held() {
            assert!(!settled.is_finished(), "{id}: written with no guard");
            tokio::task::yield_now().await;
        }
        for _ in 0..3 {
            assert!(own.own().await.is_some());
            assert!(held(), "{id}: a read began an upgrade under the write");
        }
        other.execute_batch("ROLLBACK").unwrap();
        let after = settled.await.unwrap();
        assert_eq!(
            (after.rebuilds, after.from_every_game),
            (
                before.rebuilds + 1,
                before.from_every_game + u64::from(afresh)
            )
        );
        assert!(!held(), "{id}: given back");
        before = after;
    }
    assert_eq!(own.own().await.unwrap().games, 3);
    own.games.close().await;
}

fn write_games_that_tie(profile: &Path) -> rusqlite::Connection {
    let openings = [
        ("1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0", "1-0"),
        ("1. d4 d5 2. c4 1/2-1/2", "1/2-1/2"),
        (
            "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6
             8. c3 O-O 9. h3 Bb7 10. d4 Re8 11. Nbd2 Bf8 0-1",
            "0-1",
        ),
        (
            "1. e4 e5 2. f4 exf4 3. Bc4 Qh4+ 4. Kf1 b5 5. Bxb5 Nf6 6. Nf3 Qh6 7. d3 Nh5
             8. Nh4 Qg5 9. Nf5 c6 10. g4 Nf6 11. Rg1 cxb5 12. h4 Qg6 13. h5 Qg5 14. Qf3 Ng8 1-0",
            "1-0",
        ),
    ];
    let pgn: String = (0..90)
        .map(|n| {
            let (moves, result) = openings[n % openings.len()];
            let rival = ["Karpov, A", "Kasparov, G", "Short, N"][n % 3];
            let (white, black) = if n % 2 == 0 {
                ("Kamsky, G", rival)
            } else {
                (rival, "Kamsky, G")
            };
            let rated = if n % 5 == 0 {
                String::new()
            } else {
                let elo = 2400 + 100 * (n % 3);
                format!("[WhiteElo \"{elo}\"]\n[BlackElo \"{elo}\"]\n")
            };
            let date = if n % 9 == 0 {
                "????.??.31".to_string()
            } else {
                let day = ["01.01", "12.31"][n % 2];
                format!("{}.{day}", 2020 + n % 4)
            };
            format!(
                "[Event \"Open {}\"]\n[Date \"{date}\"]\n[White \"{white}\"]
[Black \"{black}\"]\n[Round \"{n}\"]\n[Result \"{result}\"]\n{rated}\n{moves}\n\n",
                n % 4,
            )
        })
        .collect();
    let id = write_database(profile, "Ties", &pgn).unwrap();
    schema::open_read(&profile.join("databases").join(format!("{id}.kdb"))).unwrap()
}

#[test]
fn pages_follow_the_whole_order_across_sorts_filters_and_ties() {
    let profile = tempfile::tempdir().unwrap();
    let db = write_games_that_tie(profile.path());
    let all = GameDbQueryFields::default();
    let filters = [
        all.clone(),
        GameDbQueryFields {
            player: Some("kamsky".into()),
            ..all.clone()
        },
        GameDbQueryFields {
            player: Some("ka".into()),
            side: Some(GameDbSide::White),
            ..all.clone()
        },
        GameDbQueryFields {
            player: Some("kamsky".into()),
            opponent: Some("short".into()),
            event: Some("open 1".into()),
            ..all.clone()
        },
        GameDbQueryFields {
            year_from: Some(2022),
            min_elo: Some(2500),
            result: Some(GameDbResult::White),
            ..all.clone()
        },
        GameDbQueryFields {
            max_moves: Some(5),
            ..all.clone()
        },
        GameDbQueryFields {
            year_to: Some(2021),
            ..all.clone()
        },
        GameDbQueryFields {
            year_from: Some(2021),
            year_to: Some(2022),
            ..all.clone()
        },
        GameDbQueryFields {
            year_to: Some(2022),
            player: Some("short".into()),
            ..all.clone()
        },
        GameDbQueryFields {
            min_elo: Some(2400),
            ..all.clone()
        },
        GameDbQueryFields {
            year_to: Some(2022),
            min_elo: Some(2400),
            ..all.clone()
        },
        GameDbQueryFields {
            year_from: Some(2021),
            ..all.clone()
        },
        GameDbQueryFields {
            result: Some(GameDbResult::Draw),
            ..all.clone()
        },
        GameDbQueryFields {
            min_moves: Some(5),
            min_elo: Some(2400),
            ..all.clone()
        },
        GameDbQueryFields {
            max_moves: Some(5),
            year_to: Some(2020),
            player: Some("short".into()),
            ..all.clone()
        },
        GameDbQueryFields {
            max_moves: Some(5),
            min_elo: Some(2600),
            year_from: Some(2021),
            year_to: Some(2021),
            ..all.clone()
        },
        GameDbQueryFields {
            max_moves: Some(5),
            min_elo: Some(2600),
            event: Some("open 1".into()),
            ..all.clone()
        },
        GameDbQueryFields {
            min_elo: Some(2400),
            min_moves: Some(100),
            ..all.clone()
        },
        GameDbQueryFields {
            player: Some("nobody".into()),
            ..all
        },
    ];
    for filter in filters {
        for sort in [
            GameDbSort::Newest,
            GameDbSort::Oldest,
            GameDbSort::Rating,
            GameDbSort::Interest,
        ] {
            let column = match sort {
                GameDbSort::Newest | GameDbSort::Oldest => "date_key",
                GameDbSort::Rating => "rating",
                GameDbSort::Interest => "(SELECT score FROM interest WHERE game = games.id)",
            };
            let mut whole: Vec<(Option<i64>, i64)> = search::ids(&db, &filter)
                .unwrap()
                .into_iter()
                .map(|id| {
                    let select = format!("SELECT {column} FROM games WHERE id = ?1");
                    (db.query_row(&select, [id], |row| row.get(0)).unwrap(), id)
                })
                .collect();
            whole.sort_unstable();
            if !matches!(sort, GameDbSort::Oldest) {
                whole.reverse();
            }
            let whole: Vec<u64> = whole.into_iter().map(|(_, id)| id as u64).collect();
            for (offset, limit) in [
                (whole.len() / 2 + 1, 0),
                (whole.len() * 4 / 5, 200),
                (whole.len() + 1, 7),
                (1_000, 7),
            ] {
                let page = search::games(
                    &db,
                    &GameDbQueryFields {
                        sort: Some(sort),
                        offset: offset as u32,
                        limit,
                        ..filter.clone()
                    },
                )
                .unwrap();
                let ids: Vec<u64> = page.games.iter().map(|row| row.id).collect();
                let asked: Vec<u64> = whole
                    .iter()
                    .copied()
                    .skip(offset)
                    .take(limit as usize)
                    .collect();
                assert_eq!(ids, asked, "{sort:?} {limit} from {offset}: {filter:?}");
            }
            for limit in [1, 7, 200] {
                let mut paged = Vec::new();
                loop {
                    let page = search::games(
                        &db,
                        &GameDbQueryFields {
                            sort: Some(sort),
                            offset: paged.len() as u32,
                            limit,
                            ..filter.clone()
                        },
                    )
                    .unwrap();
                    assert_eq!(page.total as usize, whole.len(), "{filter:?}");
                    if page.games.is_empty() {
                        break;
                    }
                    paged.extend(page.games.iter().map(|row| row.id));
                }
                assert_eq!(paged, whole, "{sort:?} by {limit}: {filter:?}");
            }
        }
    }
}

struct PlannedPage {
    steps: Vec<String>,
    from_the_end: bool,
    skipped: rusqlite::types::Value,
}

fn planned_page(db: &rusqlite::Connection, query: &GameDbQueryFields) -> PlannedPage {
    let matches = search::games(db, query).unwrap().total;
    let (clauses, mut args) = search::filters(query, 1, true);
    let page = search::page_sql(db, query, matches, &clauses, &mut args)
        .unwrap()
        .unwrap();
    let skipped = args.last().unwrap().clone();
    let steps = db
        .prepare(&format!("EXPLAIN QUERY PLAN {}", page.sql))
        .unwrap()
        .query_map(rusqlite::params_from_iter(args), |row| row.get(3))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    PlannedPage {
        steps,
        from_the_end: page.from_the_end,
        skipped,
    }
}

fn page_plan(db: &rusqlite::Connection, query: &GameDbQueryFields) -> Vec<String> {
    planned_page(db, query).steps
}

#[test]
fn a_page_sorted_by_date_starts_at_the_years_asked_for() {
    let profile = tempfile::tempdir().unwrap();
    let db = write_games_that_tie(profile.path());
    let both = (Some(2021), Some(2022));
    for sort in [GameDbSort::Newest, GameDbSort::Oldest] {
        for ((year_from, year_to), range) in [
            ((Some(2021), None), "date_key>?"),
            ((None, Some(2021)), "date_key<?"),
            (both, "date_key>? AND date_key<?"),
        ] {
            let query = GameDbQueryFields {
                sort: Some(sort),
                year_from,
                year_to,
                limit: 5,
                ..GameDbQueryFields::default()
            };
            assert_eq!(
                page_plan(&db, &query),
                [format!("SEARCH g USING INDEX games_date ({range})")]
            );
        }
    }
    for (player, min_elo) in [(Some("short".to_string()), None), (None, Some(2600))] {
        let query = GameDbQueryFields {
            year_from: both.0,
            year_to: both.1,
            limit: 5,
            player,
            min_elo,
            ..GameDbQueryFields::default()
        };
        let plan = page_plan(&db, &query);
        assert!(
            !plan.iter().any(|step| step.contains("date_key>")),
            "{plan:?}"
        );
    }
}

fn with_many_more_games(db: &rusqlite::Connection) -> rusqlite::Connection {
    let path = Path::new(db.path().unwrap());
    let write = rusqlite::Connection::open(path).unwrap();
    write
        .execute_batch(
            "WITH RECURSIVE more(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM more WHERE n < 30000)
             INSERT INTO games (import_id, white, black, date_key, year, rating, low_elo,
                                result, plies, moves)
             SELECT 1, 1, 2, (1950 + n * 7 % 76) * 10000 + 101, 1950 + n * 7 % 76,
                    1800 + n * 11 % 900, 1800 + n * 11 % 900, 0, 60, zeroblob(100)
             FROM more;
             UPDATE imports SET games = (SELECT COUNT(*) FROM games);
             ANALYZE;",
        )
        .unwrap();
    schema::open_read(path).unwrap()
}

#[test]
fn a_page_of_a_common_rating_is_read_in_its_order_and_a_rare_one_by_rating() {
    let profile = tempfile::tempdir().unwrap();
    let db = with_many_more_games(&write_games_that_tie(profile.path()));
    for (sort, index) in [
        (GameDbSort::Newest, "games_date"),
        (GameDbSort::Rating, "games_rating"),
    ] {
        let rated = |min_elo| GameDbQueryFields {
            sort: Some(sort),
            min_elo: Some(min_elo),
            limit: 50,
            ..GameDbQueryFields::default()
        };
        assert_eq!(
            page_plan(&db, &rated(2610)),
            [format!("SCAN g USING INDEX {index}")]
        );
        assert_eq!(
            page_plan(&db, &rated(2690)),
            [
                "SEARCH g USING INDEX games_low_elo (low_elo>?)",
                "USE TEMP B-TREE FOR ORDER BY"
            ]
        );
    }
}

#[test]
fn the_last_page_is_read_from_the_end_without_passing_the_games_before_it() {
    let profile = tempfile::tempdir().unwrap();
    let db = with_many_more_games(&write_games_that_tie(profile.path()));
    let last = |sort, filter: GameDbQueryFields| {
        let total = search::games(&db, &filter).unwrap().total as u32;
        planned_page(
            &db,
            &GameDbQueryFields {
                sort: Some(sort),
                offset: total - 5,
                limit: 20,
                ..filter
            },
        )
    };
    let all = GameDbQueryFields::default();
    let early = GameDbQueryFields {
        year_to: Some(1980),
        ..all.clone()
    };
    let common = GameDbQueryFields {
        min_elo: Some(1810),
        ..all.clone()
    };
    let rare = GameDbQueryFields {
        min_elo: Some(2690),
        ..all.clone()
    };
    let by_date = "SCAN g USING INDEX games_date";
    let by_rating = "SCAN g USING INDEX games_rating";
    let by_floor = "SEARCH g USING INDEX games_low_elo (low_elo>?)";
    for (sort, filter, first_step) in [
        (GameDbSort::Newest, &all, by_date),
        (GameDbSort::Oldest, &all, by_date),
        (GameDbSort::Rating, &all, by_rating),
        (
            GameDbSort::Interest,
            &all,
            "SCAN i USING COVERING INDEX interest_score",
        ),
        (
            GameDbSort::Newest,
            &early,
            "SEARCH g USING INDEX games_date (date_key<?)",
        ),
        (GameDbSort::Newest, &common, by_date),
        (GameDbSort::Rating, &common, by_rating),
        (GameDbSort::Newest, &rare, by_floor),
        (GameDbSort::Rating, &rare, by_floor),
    ] {
        let page = last(sort, filter.clone());
        assert!(page.from_the_end, "{sort:?}: {filter:?}");
        assert_eq!(page.skipped, 0.into(), "{sort:?}: {filter:?}");
        assert_eq!(page.steps[0], first_step, "{sort:?}: {filter:?}");
    }
}

#[test]
fn a_page_is_read_from_the_end_only_where_that_is_the_shorter_way() {
    let profile = tempfile::tempdir().unwrap();
    let db = with_many_more_games(&write_games_that_tie(profile.path()));
    let all = GameDbQueryFields::default();
    let recent = GameDbQueryFields {
        year_from: Some(2000),
        ..all.clone()
    };
    let strong = GameDbQueryFields {
        min_elo: Some(2400),
        ..all.clone()
    };
    for (sort, filter, share, from_the_end) in [
        (GameDbSort::Newest, &all, 0.0, false),
        (GameDbSort::Newest, &all, 0.7, false),
        (GameDbSort::Newest, &all, 0.8, true),
        (GameDbSort::Newest, &recent, 0.7, false),
        (GameDbSort::Newest, &recent, 0.8, true),
        (GameDbSort::Rating, &recent, 0.8, false),
        (GameDbSort::Rating, &recent, 0.9999, true),
        (GameDbSort::Newest, &strong, 0.8, false),
        (GameDbSort::Newest, &strong, 0.9999, true),
    ] {
        let total = search::games(&db, filter).unwrap().total;
        let query = GameDbQueryFields {
            sort: Some(sort),
            offset: (total as f64 * share) as u32,
            limit: 20,
            ..filter.clone()
        };
        assert_eq!(
            planned_page(&db, &query).from_the_end,
            from_the_end,
            "{sort:?} at {share}: {filter:?}"
        );
    }
}

#[test]
fn a_few_matches_are_found_and_then_sorted_and_none_are_not_looked_for() {
    let profile = tempfile::tempdir().unwrap();
    let db = with_many_more_games(&write_games_that_tie(profile.path()));
    let short = GameDbQueryFields {
        max_moves: Some(15),
        limit: 200,
        ..GameDbQueryFields::default()
    };
    let short_and_rated = GameDbQueryFields {
        min_elo: Some(2400),
        ..short.clone()
    };
    let short_rated_and_dated = GameDbQueryFields {
        year_from: Some(2020),
        year_to: Some(2022),
        ..short_and_rated.clone()
    };
    for sort in [GameDbSort::Newest, GameDbSort::Oldest, GameDbSort::Rating] {
        let dated = if sort == GameDbSort::Rating {
            "SCAN g"
        } else {
            "SEARCH g USING INDEX games_date (date_key>? AND date_key<?)"
        };
        for (filter, first_step) in [
            (&short, "SCAN g"),
            (&short_and_rated, "SCAN g"),
            (&short_rated_and_dated, dated),
        ] {
            let few = GameDbQueryFields {
                sort: Some(sort),
                ..filter.clone()
            };
            assert_eq!(
                page_plan(&db, &few),
                [first_step, "USE TEMP B-TREE FOR ORDER BY"],
                "{few:?}"
            );
            let one_page_of_them = GameDbQueryFields { limit: 5, ..few };
            assert!(
                !page_plan(&db, &one_page_of_them).contains(&"SCAN g".to_string()),
                "{one_page_of_them:?}"
            );
        }
    }
    for sort in [
        GameDbSort::Newest,
        GameDbSort::Oldest,
        GameDbSort::Rating,
        GameDbSort::Interest,
    ] {
        for (matches, offset) in [(0, 0), (90, 90), (90, 200)] {
            let past = GameDbQueryFields {
                sort: Some(sort),
                offset,
                ..short.clone()
            };
            let (clauses, mut args) = search::filters(&past, 1, true);
            let page = search::page_sql(&db, &past, matches, &clauses, &mut args).unwrap();
            assert!(page.is_none(), "{past:?}");
        }
    }
}

fn with_common_rare_and_bunched_names(db: &rusqlite::Connection) -> rusqlite::Connection {
    let path = Path::new(db.path().unwrap());
    let write = rusqlite::Connection::open(path).unwrap();
    write
        .execute_batch(
            "INSERT INTO players (id, name, norm) VALUES
                 (101, 'Common, C', 'common c'), (102, 'Rare, R', 'rare r'),
                 (103, 'Bunched, B', 'bunched b'), (104, 'Other, O', 'other o');
             INSERT INTO player_words (word, id) VALUES
                 ('common', 101), ('rare', 102), ('bunched', 103), ('other', 104);
             WITH RECURSIVE more(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM more WHERE n < 30000),
             placed AS (SELECT n, CASE WHEN n % 100 = 1 THEN 102 WHEN n % 4 = 0 THEN 101
                                       WHEN n < 9000 OR n > 29995 THEN 103 ELSE 104 END AS player,
                               CASE WHEN n % 11 = 0 THEN NULL ELSE 1500 + n / 50 END AS elo
                        FROM more)
             INSERT INTO games (import_id, white, black, date_key, year, rating, low_elo,
                                result, plies, moves)
             SELECT 1, CASE n % 3 WHEN 0 THEN player ELSE 104 END,
                    CASE n % 3 WHEN 0 THEN 104 ELSE player END,
                    (1950 + n / 400) * 10000 + 101, 1950 + n / 400, elo, elo,
                    0, 60, zeroblob(100)
             FROM placed;
             UPDATE imports SET games = (SELECT COUNT(*) FROM games);
             ANALYZE;",
        )
        .unwrap();
    schema::open_read(path).unwrap()
}

fn named(player: &str, sort: GameDbSort) -> GameDbQueryFields {
    GameDbQueryFields {
        player: Some(player.into()),
        sort: Some(sort),
        limit: 20,
        ..GameDbQueryFields::default()
    }
}

fn among_the_first_games(
    db: &rusqlite::Connection,
    query: &GameDbQueryFields,
) -> Option<(Vec<rusqlite::types::Value>, usize)> {
    let matches = search::games(db, query).unwrap().total;
    let (clauses, mut args) = search::filters(query, 1, true);
    let page = search::page_sql(db, query, matches, &clauses, &mut args)
        .unwrap()
        .unwrap();
    page.among_the_first_games.map(|sql| {
        let column = |sql: &str, column: usize| -> Vec<rusqlite::types::Value> {
            db.prepare(sql)
                .unwrap()
                .query_map(rusqlite::params_from_iter(args.iter()), |row| {
                    row.get(column)
                })
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        (
            column(&format!("EXPLAIN QUERY PLAN {sql}"), 3),
            column(&sql, 0).len(),
        )
    })
}

#[test]
fn pages_of_a_name_are_the_same_whether_its_games_are_common_rare_or_bunched() {
    let profile = tempfile::tempdir().unwrap();
    let db = with_common_rare_and_bunched_names(&write_games_that_tie(profile.path()));
    for (player, id) in [("common", 101), ("rare", 102), ("bunched", 103)] {
        for min_elo in [None, Some(1600)] {
            for (sort, column, direction) in [
                (GameDbSort::Newest, "date_key", "DESC"),
                (GameDbSort::Oldest, "date_key", "ASC"),
                (GameDbSort::Rating, "rating", "DESC"),
            ] {
                let whole: Vec<u64> = db
                    .prepare(&format!(
                        "SELECT id FROM games
                         WHERE (white = ?1 OR black = ?1) AND (?2 IS NULL OR low_elo >= ?2)
                         ORDER BY +{column} {direction}, +id {direction}"
                    ))
                    .unwrap()
                    .query_map(rusqlite::params![id, min_elo], |row| {
                        row.get(0).map(i64::unsigned_abs)
                    })
                    .unwrap()
                    .collect::<rusqlite::Result<_>>()
                    .unwrap();
                let total = whole.len();
                for offset in [
                    0,
                    1,
                    20,
                    60,
                    total / 2,
                    total * 4 / 5,
                    total - 25,
                    total - 5,
                ] {
                    for limit in [1, 20] {
                        let page = search::games(
                            &db,
                            &GameDbQueryFields {
                                min_elo,
                                limit,
                                offset: offset as u32,
                                ..named(player, sort)
                            },
                        )
                        .unwrap();
                        assert_eq!(page.total as usize, total);
                        let ids: Vec<u64> = page.games.iter().map(|row| row.id).collect();
                        let end = total.min(offset + limit as usize);
                        assert_eq!(
                            ids,
                            whole[offset..end],
                            "{player} {min_elo:?} {sort:?} {limit} from {offset}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_common_name_is_looked_for_among_the_first_games_and_not_sorted_whole() {
    let profile = tempfile::tempdir().unwrap();
    let mut db = with_common_rare_and_bunched_names(&write_games_that_tie(profile.path()));
    let steps = Arc::new(AtomicU64::new(0));
    let counted = Arc::clone(&steps);
    db.progress_handler(
        1,
        Some(move || {
            counted.fetch_add(1, Ordering::Relaxed);
            false
        }),
    )
    .unwrap();
    for (sort, index) in [
        (GameDbSort::Newest, "games_date"),
        (GameDbSort::Oldest, "games_date"),
        (GameDbSort::Rating, "games_rating"),
    ] {
        let query = named("common", sort);
        let (clauses, args) = search::filters(&query, 1, true);
        let count = search::count_sql(&db, &query, &clauses).unwrap();
        steps.store(0, Ordering::Relaxed);
        db.query_row(&count, rusqlite::params_from_iter(args), |_| Ok(()))
            .unwrap();
        let to_count = steps.swap(0, Ordering::Relaxed);
        search::games(&db, &query).unwrap();
        let to_count_and_read = steps.load(Ordering::Relaxed);
        assert!(
            to_count_and_read < to_count * 5 / 4,
            "{sort:?}: {to_count} steps to count, {to_count_and_read} with the page"
        );
        let (plan, _) = among_the_first_games(&db, &query).unwrap();
        assert_eq!(plan[1], format!("SCAN g USING INDEX {index}").into());
    }
    let past_most = GameDbQueryFields {
        offset: 3_000,
        ..named("common", GameDbSort::Newest)
    };
    for sorted_whole in [
        named("rare", GameDbSort::Newest),
        named("common", GameDbSort::Interest),
        past_most,
    ] {
        assert_eq!(
            among_the_first_games(&db, &sorted_whole),
            None,
            "{sorted_whole:?}"
        );
    }
}

#[test]
fn a_page_the_first_games_do_not_fill_is_found_among_all_of_them() {
    let profile = tempfile::tempdir().unwrap();
    let db = with_common_rare_and_bunched_names(&write_games_that_tie(profile.path()));
    for sort in [GameDbSort::Newest, GameDbSort::Rating] {
        let query = named("bunched", sort);
        let (_, found) = among_the_first_games(&db, &query).unwrap();
        assert!((1..20).contains(&found), "{sort:?}: {found}");
        assert_eq!(search::games(&db, &query).unwrap().games.len(), 20);
    }
}

#[test]
fn a_page_and_its_total_agree_while_games_are_deleted() {
    let profile = tempfile::tempdir().unwrap();
    let mut db = write_games_that_tie(profile.path());
    let whole: Vec<u64> = search::games(
        &db,
        &GameDbQueryFields {
            limit: 200,
            ..GameDbQueryFields::default()
        },
    )
    .unwrap()
    .games
    .iter()
    .map(|row| row.id)
    .collect();
    let write = rusqlite::Connection::open(db.path().unwrap()).unwrap();
    let mut left = whole.clone();
    db.progress_handler(
        20,
        Some(move || {
            if left.len() > 80 {
                write
                    .execute(
                        "DELETE FROM games WHERE id = ?1",
                        [left.pop().map(|id| id as i64)],
                    )
                    .unwrap();
            }
            false
        }),
    )
    .unwrap();
    let page = search::games(
        &db,
        &GameDbQueryFields {
            offset: 70,
            limit: 200,
            ..GameDbQueryFields::default()
        },
    )
    .unwrap();
    let ids: Vec<u64> = page.games.iter().map(|row| row.id).collect();
    assert_eq!(ids, whole[70..page.total as usize]);
    let after = search::games(&db, &GameDbQueryFields::default()).unwrap();
    assert!(after.total < page.total);
}

#[test]
fn the_most_exciting_games_are_read_best_first_without_scanning_players_or_sorting() {
    let profile = tempfile::tempdir().unwrap();
    let db = write_games_that_tie(profile.path());
    for player in [None, Some("kamsky".to_string())] {
        let query = GameDbQueryFields {
            sort: Some(GameDbSort::Interest),
            limit: 50,
            player,
            ..GameDbQueryFields::default()
        };
        assert_eq!(search::games(&db, &query).unwrap().total, 90);
        let plan = page_plan(&db, &query);
        assert_eq!(
            plan[0], "SCAN i USING COVERING INDEX interest_score",
            "{plan:?}"
        );
        assert!(plan[1].starts_with("SEARCH g USING "), "{plan:?}");
        for unwanted in ["SCAN players", "SCAN w", "SCAN b", "SCAN g", "FOR ORDER BY"] {
            assert!(!plan.iter().any(|step| step.contains(unwanted)), "{plan:?}");
        }
    }
}

fn interest_of(db: &rusqlite::Connection, game: u64) -> i64 {
    db.query_row(
        "SELECT score FROM interest WHERE game = ?1",
        [game as i64],
        |row| row.get(0),
    )
    .unwrap()
}
