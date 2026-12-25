use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use kchess_core::{Config, Core, TestSwitches};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::fixtures::{self, Fixture, Reply};
use crate::support;

const ARCHIVE: &str = "/database/standard/";

fn game(month: &str, n: usize, elos: (u32, u32), control: &str, bot: bool) -> String {
    let title = if bot { "[BlackTitle \"BOT\"]\n" } else { "" };
    format!(
        "[Event \"Rated game\"]\n[Site \"https://lichess.org/{month}{n}\"]\n\
         [White \"Ana{n}\"]\n[Black \"Ben{n}\"]\n[Result \"1-0\"]\n[Date \"{}.01\"]\n\
         [WhiteElo \"{}\"]\n[BlackElo \"{}\"]\n{title}[TimeControl \"{control}\"]\n\n\
         1. e4 {{ [%clk 0:03:00] }} 1... e5 {{ [%clk 0:03:00] }} 2. Nf3 1-0\n\n",
        month.replace('-', "."),
        elos.0,
        elos.1,
    )
}

fn month_file(month: &str) -> Vec<u8> {
    let pgn = [
        game(month, 1, (2450, 2410), "180+2", false),
        game(month, 2, (2600, 2550), "60+0", false),
        game(month, 3, (2100, 2050), "600+0", false),
        game(month, 4, (2500, 2900), "300+0", true),
        game(month, 5, (2400, 2400), "-", false),
        game(month, 6, (2399, 2700), "900+10", false),
    ]
    .concat();
    ruzstd::encoding::compress_to_vec(pgn.as_bytes(), ruzstd::encoding::CompressionLevel::Fastest)
}

fn file_name(month: &str) -> String {
    format!("lichess_db_standard_rated_{month}.pgn.zst")
}

#[derive(Clone, Default)]
struct Archive {
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

impl Archive {
    fn publish(&self, months: &[&str], wrong_digest: Option<&str>) {
        let mut files = self.files.lock().unwrap();
        let mut list = Vec::new();
        let mut sums = Vec::new();
        for month in months {
            let name = file_name(month);
            let body = month_file(month);
            let mut digest = kchess_delta::hex(&Sha256::digest(&body));
            if wrong_digest == Some(*month) {
                digest = "0".repeat(64);
            }
            list.push(format!("https://database.lichess.org/standard/{name}"));
            sums.push(format!("{digest}  {name}"));
            files.insert(name, body);
        }
        list.reverse();
        files.insert("list.txt".into(), list.join("\n").into_bytes());
        files.insert(
            "sha256sums.txt".into(),
            format!("{}\n", sums.join("\n")).into_bytes(),
        );
    }

    async fn serve(&self) -> Fixture {
        let archive = self.clone();
        fixtures::serve(move |request| {
            let Some(name) = request.path().strip_prefix(ARCHIVE) else {
                return Reply::Text(404, "text/plain", String::new());
            };
            match archive.files.lock().unwrap().get(name) {
                Some(body) => Reply::Bytes(
                    200,
                    vec![("Content-Type", "application/octet-stream".into())],
                    body.clone(),
                ),
                None => Reply::Text(404, "text/plain", String::new()),
            }
        })
        .await
    }
}

fn open(profile: &Path, base: &str) -> (Arc<Core>, Arc<support::Recording>) {
    let host = support::host();
    let config = Config {
        test: Some(TestSwitches {
            lichess_origin: Some(base.to_string()),
            ..TestSwitches::default()
        }),
        ..Config::new(profile.to_path_buf())
    };
    (
        Arc::new(Core::open(config, host.clone()).expect("opens")),
        host,
    )
}

fn leftovers(profile: &Path) -> Vec<String> {
    std::fs::read_dir(profile.join("databases"))
        .map(|entries| {
            entries
                .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
                .filter(|name| {
                    !name.ends_with(".kdb") && !name.ends_with("-wal") && !name.ends_with("-shm")
                })
                .collect()
        })
        .unwrap_or_default()
}

fn month_requests(fixture: &Fixture, month: &str) -> usize {
    fixture
        .to(&format!("{ARCHIVE}{}", file_name(month)))
        .iter()
        .filter(|request| request.method == "GET")
        .count()
}

async fn install(core: &Core, request: Value) -> kchess_contracts::error::Result<Value> {
    core.call("gameDbLichessInstall", vec![request]).await
}

#[tokio::test]
async fn a_month_keeps_only_its_strong_games_and_the_next_call_brings_another_month() {
    let profile = tempfile::tempdir().expect("profile");
    let archive = Archive::default();
    archive.publish(&["2026-09", "2026-10"], None);
    let fixture = archive.serve().await;
    let (core, host) = open(profile.path(), &fixture.base);
    let installed = install(&core, json!({ "minRating": 2400 }))
        .await
        .expect("installs");
    assert_eq!(installed["added"], 2);
    let database = &installed["database"];
    assert_eq!(database["id"], "lichess-2400");
    assert_eq!(database["name"], "Lichess 2400+");
    assert_eq!(database["source"], "lichess");
    assert_eq!(database["lichessRating"], 2400);
    assert!(database.get("attribution").is_none(), "{database}");
    assert_eq!(
        ["2026-09", "2026-10"].map(|m| month_requests(&fixture, m)),
        [0, 1]
    );
    let progress = host.named("gamedb:progress");
    assert!(
        progress
            .iter()
            .any(|p| p["phase"] == "downloading" && p["month"] == "2026-10"),
        "{progress:?}"
    );
    assert_eq!(progress.last().expect("reported")["phase"], "done");
    assert!(leftovers(profile.path()).is_empty());

    let again = install(&core, json!({ "month": "2026-10", "minRating": 2400 }))
        .await
        .expect_err("already there");
    assert_eq!(again.message, "Lichess 2400+ already has 2026-10.");
    let older = install(&core, json!({ "minRating": 2400 }))
        .await
        .expect("brings the month it lacks");
    assert_eq!(older["added"], 2);
    assert_eq!(older["database"]["games"], 4);
    let full = install(&core, json!({ "minRating": 2400 }))
        .await
        .expect_err("nothing left");
    assert_eq!(full.message, "Lichess 2400+ has every month.");

    let lower = install(&core, json!({ "month": "2026-09", "minRating": 2000 }))
        .await
        .expect("installs");
    assert_eq!(lower["added"], 4);
    assert_eq!(lower["database"]["id"], "lichess-2000");

    let months = core
        .call("gameDbLichessMonths", vec![])
        .await
        .expect("lists");
    assert_eq!(months["months"], json!(["2026-10", "2026-09"]));
    assert_eq!(
        months["held"],
        json!([
            { "minRating": 2000, "months": ["2026-09"] },
            { "minRating": 2400, "months": ["2026-10", "2026-09"] },
        ])
    );

    core.call("resumeOnline", vec![])
        .await
        .expect("no game is live");
    let page = core
        .call(
            "gameDbGames",
            vec![json!({ "database": "lichess-2400", "offset": 0, "limit": 20 })],
        )
        .await
        .expect("searches");
    assert_eq!(page["total"], 4);
    core.close().await;
}

#[tokio::test]
async fn a_month_that_fails_its_checksum_adds_no_games_and_can_be_brought_again() {
    let profile = tempfile::tempdir().expect("profile");
    let archive = Archive::default();
    let fixture = archive.serve().await;
    let (core, host) = open(profile.path(), &fixture.base);
    let request = || json!({ "minRating": 2400 });
    let mut kept = 0;
    for (months, broken) in [
        (vec!["2026-09"], "2026-09"),
        (vec!["2026-09", "2026-10"], "2026-10"),
    ] {
        archive.publish(&months, Some(broken));
        let failed = install(&core, request())
            .await
            .expect_err("the digest does not match");
        assert_eq!(
            failed.message,
            format!("The Lichess games of {broken} did not arrive intact. Try again.")
        );
        let last = host.named("gamedb:progress").pop().expect("reported");
        assert_eq!(last["phase"], "failed");
        assert_eq!(last["message"], json!(failed.said));
        assert!(leftovers(profile.path()).is_empty());
        let status = core.call("gameDbStatus", vec![]).await.expect("status");
        let held = status["databases"]
            .as_array()
            .expect("the databases")
            .iter()
            .find(|database| database["id"] == "lichess-2400")
            .map_or(0, |database| database["games"].as_u64().expect("a count"));
        assert_eq!(held, kept);

        archive.publish(&months, None);
        let brought = install(&core, request()).await.expect("installs");
        assert_eq!(brought["added"], 2);
        kept += 2;
        assert_eq!(brought["database"]["games"], kept);
    }
    core.close().await;
}
