use std::time::{Duration, Instant};

use kchess_contracts::types::{DatabaseSource, GameDbQueryFields, GameDbSort};
use kchess_core_base::host::Config;
use kchess_core_gamedb::gamedb::{GameDbService, schema};
use kchess_testkit::random::Rng;
use rusqlite::OptionalExtension as _;

use crate::support;

fn percentiles(mut samples: Vec<Duration>) -> String {
    samples.sort();
    let at = |p: f64| samples[((samples.len() - 1) as f64 * p) as usize];
    format!(
        "p50 {:.1} ms, p95 {:.1} ms, max {:.1} ms ({} samples)",
        at(0.5).as_secs_f64() * 1e3,
        at(0.95).as_secs_f64() * 1e3,
        at(1.0).as_secs_f64() * 1e3,
        samples.len()
    )
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a large PGN file: KCHESS_GAMEDB_SCALE"]
async fn gamedb_scale() {
    let Some(file) = kchess_host::env::var("KCHESS_GAMEDB_SCALE") else {
        panic!("set KCHESS_GAMEDB_SCALE to a .pgn or .pgn.zst file");
    };
    let profile = tempfile::tempdir_in(
        kchess_host::env::var("KCHESS_GAMEDB_SCALE_DIR").unwrap_or_else(|| ".".into()),
    )
    .expect("profile");
    let host = support::host();
    let games = GameDbService::new(&Config::new(profile.path().to_path_buf()), host.clone());
    let started = Instant::now();
    let sampler = {
        let host = host.clone();
        tokio::spawn(async move {
            let pid = std::process::id().to_string();
            let run = async |program: &str, args: &[&str]| {
                tokio::process::Command::new(program)
                    .args(args)
                    .output()
                    .await
                    .ok()
                    .and_then(|out| String::from_utf8(out.stdout).ok())
                    .unwrap_or_default()
            };
            let (mut peak_rss, mut peak_footprint) = (0f64, 0f64);
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let rss = run("ps", &["-o", "rss=", "-p", &pid])
                    .await
                    .trim()
                    .parse::<f64>()
                    .unwrap_or(0.0)
                    / 1024.0;
                let footprint = run("footprint", &[&pid])
                    .await
                    .split("Footprint: ")
                    .nth(1)
                    .and_then(|rest| {
                        let mut words = rest.split_whitespace();
                        let value: f64 = words.next()?.parse().ok()?;
                        Some(match words.next()? {
                            "KB" => value / 1024.0,
                            "GB" => value * 1024.0,
                            _ => value,
                        })
                    })
                    .unwrap_or(0.0);
                peak_rss = peak_rss.max(rss);
                peak_footprint = peak_footprint.max(footprint);
                let last = host.named("gamedb:progress").pop().unwrap_or_default();
                println!(
                    "memory {:>5.0} s: footprint {footprint:>6.0} MB (peak {peak_footprint:>6.0}), \
                     resident {rss:>6.0} MB (peak {peak_rss:>6.0}) {} {} games",
                    started.elapsed().as_secs_f64(),
                    last["phase"].as_str().unwrap_or("?"),
                    last["games"]
                );
            }
        })
    };
    let imported = games
        .import(
            file.clone(),
            kchess_contracts::check::PgnFilePath::new(file.clone())
                .unwrap()
                .packing(),
            None,
            Some("Scale".into()),
            DatabaseSource::Imported,
        )
        .await
        .expect("imports");
    let took = started.elapsed();
    sampler.abort();
    let info = &imported.database;
    println!(
        "import: {} games kept, {} skipped in {:.1} s ({:.0} games/s)",
        imported.added,
        imported.skipped,
        took.as_secs_f64(),
        imported.added as f64 / took.as_secs_f64()
    );
    let path = profile
        .path()
        .join("databases")
        .join(format!("{}.kdb", info.id));
    let db = schema::open_read(&path).expect("opens");
    let pages: i64 = db
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .expect("pages");
    let page: i64 = db
        .query_row("PRAGMA page_size", [], |r| r.get(0))
        .expect("page size");
    println!(
        "file: {:.0} MB ({:.0} bytes a game)",
        (pages * page) as f64 / 1e6,
        (pages * page) as f64 / imported.added.max(1) as f64
    );
    let tree_rows: i64 = db
        .query_row("SELECT COUNT(*) FROM tree", [], |r| r.get(0))
        .expect("rows");
    println!(
        "tree: {tree_rows} rows ({:.1} a game)",
        tree_rows as f64 / imported.added.max(1) as f64
    );
    let by_games = |condition: &str| -> i64 {
        db.query_row(
            &format!("SELECT COUNT(*) FROM tree WHERE {condition}"),
            [],
            |r| r.get(0),
        )
        .unwrap_or(-1)
    };
    let lone = by_games("white + draws + black = 1");
    let none = by_games("white + draws + black = 0");
    let lone_rows: i64 = db
        .query_row(
            "SELECT COALESCE(SUM(LENGTH(entries)), 0) / 6 FROM lone_games",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    println!(
        "tree rows of one game: {lone} ({:.1}%), of none: {none}, of more: {}; lone rows: {lone_rows}",
        100.0 * lone as f64 / tree_rows.max(1) as f64,
        tree_rows - lone - none
    );
    for table in [
        "games",
        "games_replay",
        "tree",
        "lone_games",
        "players",
        "player_words",
        "events",
        "event_words",
    ] {
        let bytes: Option<i64> = db
            .query_row(
                "SELECT SUM(pgsize) FROM dbstat WHERE name = ?1",
                [table],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
            .flatten();
        if let Some(bytes) = bytes {
            println!("  {table}: {:.0} MB", bytes as f64 / 1e6);
        }
    }
    let mut rng = Rng::new(7);
    let mut keys = Vec::new();
    for _ in 0..2_000 {
        let probe = rng.next_u64() as i64;
        let key: Option<i64> = db
            .query_row(
                "SELECT key FROM tree WHERE key >= ?1 LIMIT 1",
                [probe],
                |r| r.get(0),
            )
            .optional()
            .expect("probe");
        if let Some(key) = key {
            keys.push(key as u64);
        }
    }
    let start = kchess_domain::gamedb::position_key(&kchess_domain::rules::default_position(
        shakmaty::variant::Variant::Chess,
    ));
    keys.insert(0, start);
    let mut samples = Vec::new();
    for key in &keys {
        let begun = Instant::now();
        games.tree(&info.id, *key).await.expect("tree");
        samples.push(begun.elapsed());
    }
    println!("tree lookup: {}", percentiles(samples));
    let players: i64 = db
        .query_row("SELECT MAX(id) FROM players", [], |r| r.get(0))
        .expect("players");
    let query = |q: GameDbQueryFields| GameDbQueryFields {
        database: info.id.clone(),
        offset: 0,
        limit: 20,
        ..q
    };
    let mut by_player = Vec::new();
    for _ in 0..200 {
        let id = 1 + (rng.next_u64() % players.max(1) as u64) as i64;
        let name: Option<String> = db
            .query_row("SELECT norm FROM players WHERE id = ?1", [id], |r| r.get(0))
            .optional()
            .expect("name");
        let Some(name) = name.filter(|n| !n.is_empty()) else {
            continue;
        };
        let surname = name.split(' ').next().unwrap_or(&name).to_string();
        let begun = Instant::now();
        games
            .games(query(GameDbQueryFields {
                player: Some(surname),
                ..GameDbQueryFields::default()
            }))
            .await
            .expect("search");
        by_player.push(begun.elapsed());
    }
    println!("search by player: {}", percentiles(by_player));
    let fixed = [
        ("every game, newest", GameDbQueryFields::default()),
        (
            "every game, by rating",
            GameDbQueryFields {
                sort: Some(GameDbSort::Rating),
                ..GameDbQueryFields::default()
            },
        ),
        (
            "both 2600+",
            GameDbQueryFields {
                min_elo: Some(2600),
                ..GameDbQueryFields::default()
            },
        ),
        (
            "event \"olympiad\"",
            GameDbQueryFields {
                event: Some("olympiad".into()),
                ..GameDbQueryFields::default()
            },
        ),
        (
            "player \"carlsen\" 2020-2024",
            GameDbQueryFields {
                player: Some("carlsen".into()),
                year_from: Some(2020),
                year_to: Some(2024),
                ..GameDbQueryFields::default()
            },
        ),
    ];
    for (label, q) in fixed {
        let mut samples = Vec::new();
        let mut total = 0;
        for _ in 0..5 {
            let begun = Instant::now();
            total = games.games(query(q.clone())).await.expect("search").total;
            samples.push(begun.elapsed());
        }
        println!("search {label} ({total} games): {}", percentiles(samples));
    }
    games.close().await;
}

#[test]
#[ignore = "needs a .pgn.zst file: KCHESS_GAMEDB_SAMPLE"]
fn gamedb_sample() {
    use std::io::Read as _;
    let Some(file) = kchess_host::env::var("KCHESS_GAMEDB_SAMPLE") else {
        panic!("set KCHESS_GAMEDB_SAMPLE to a .pgn.zst file");
    };
    let bytes = std::fs::read(file).expect("reads");
    let mut at = 0;
    while bytes.len() >= at + 8
        && u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes")) & 0xFFFF_FFF0
            == 0x184D_2A50
    {
        let length = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().expect("four bytes"));
        at += 8 + length as usize;
    }
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(&bytes[at..]).expect("a zstd frame");
    let mut text = vec![0; 6_000];
    decoder.read_exact(&mut text).expect("reads");
    println!("{}", String::from_utf8_lossy(&text));
}
