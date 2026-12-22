use std::sync::Arc;
use std::time::Duration;

use kchess_core::{Config, Core};
use serde_json::{Value, json};

use crate::support;

const GAMES: &str = "[Event \"Open\"]\n[White \"Ana\"]\n[Black \"Ben\"]\n[Result \"1-0\"]\n\n\
    1. e4 e5 2. Nf3 1-0\n\n[Event \"Open\"]\n[White \"Ben\"]\n[Black \"Ana\"]\n[Result \"0-1\"]\n\n\
    1. d4 d5 0-1\n";

fn pgn_file(dir: &std::path::Path, text: &str) -> String {
    let path = dir.join("open.pgn");
    std::fs::write(&path, text).expect("writes");
    path.to_string_lossy().into_owned()
}

#[tokio::test]
async fn an_archive_is_imported_through_the_core() {
    use std::io::Write as _;
    let (profile, files) = (
        tempfile::tempdir().expect("profile"),
        tempfile::tempdir().expect("files"),
    );
    let host = support::host();
    let core = Core::open(Config::new(profile.path().to_path_buf()), host.clone()).expect("opens");
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    writer
        .start_file("round1.pgn", zip::write::SimpleFileOptions::default())
        .expect("starts");
    writer.write_all(GAMES.as_bytes()).expect("writes");
    let path = files.path().join("twic1620g.zip");
    std::fs::write(&path, writer.finish().expect("finishes").into_inner()).expect("saves");
    let imported = core
        .call("gameDbImport", vec![json!(path.to_string_lossy())])
        .await
        .expect("imports");
    assert_eq!(imported["added"], 2);
    assert_eq!(imported["database"]["name"], "twic1620g");
    let path = files.path().join("CCRL-4040.[120].pgn.7z");
    std::fs::write(
        &path,
        include_bytes!("../../../kchess-core-gamedb/src/gamedb/fixtures/many.7z"),
    )
    .expect("saves");
    let imported = core
        .call("gameDbImport", vec![json!(path.to_string_lossy())])
        .await
        .expect("imports");
    assert_eq!(imported["added"], 120);
    assert_eq!(imported["database"]["name"], "CCRL-4040.[120]");
    core.close().await;
}

#[tokio::test]
async fn a_file_is_imported_searched_and_read_through_the_core() {
    let (profile, files) = (
        tempfile::tempdir().expect("profile"),
        tempfile::tempdir().expect("files"),
    );
    let host = support::host();
    let core = Core::open(Config::new(profile.path().to_path_buf()), host.clone()).expect("opens");
    let refused = core
        .call("gameDbImport", vec![json!("relative/open.pgn")])
        .await
        .expect_err("a relative path is refused");
    assert_eq!(
        refused.message,
        "Choose a .pgn, .pgn.zst, .pgn.bz2, .zip or .7z file."
    );
    let imported = core
        .call(
            "gameDbImport",
            vec![
                json!(pgn_file(files.path(), GAMES)),
                Value::Null,
                json!(" Club open "),
            ],
        )
        .await
        .expect("imports");
    assert_eq!(imported["added"], 2);
    assert_eq!(imported["database"]["name"], "Club open");
    let id = imported["database"]["id"]
        .as_str()
        .expect("an id")
        .to_string();
    let withheld = core
        .call("gameDbGame", vec![json!(id), json!(1)])
        .await
        .expect_err("withheld until the game status is known");
    assert_eq!(withheld.kind, Some(kchess_contracts::ErrorKind::Withheld));
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let in_database = json!({ "database": id, "player": "ana", "color": "black" });
    let lookup = core
        .call(
            "positionLookup",
            vec![json!("database"), json!(start), in_database.clone()],
        )
        .await
        .expect_err("the explorer is withheld too");
    assert_eq!(lookup.kind, Some(kchess_contracts::ErrorKind::Withheld));
    core.call("resumeOnline", vec![])
        .await
        .expect("no game is live");
    let lookup = core
        .call(
            "positionLookup",
            vec![json!("database"), json!(start), in_database],
        )
        .await
        .expect("looks up");
    assert_eq!(lookup["kind"], "database");
    assert_eq!(lookup["cached"], false);
    assert_eq!(lookup["total"], 1);
    assert_eq!(lookup["moves"][0]["san"], "d4");
    assert_eq!(lookup["moves"][0]["black"], 1);
    assert_eq!(lookup["games"][0]["black"], "Ana");
    let refused = core
        .call("positionLookup", vec![json!("database"), json!(start)])
        .await
        .expect_err("no database named");
    assert_eq!(refused.message, "Choose a game database.");
    let page = core
        .call(
            "gameDbGames",
            vec![json!({ "database": id, "player": "ana", "side": "white", "offset": 0, "limit": 20 })],
        )
        .await
        .expect("searches");
    assert_eq!(page["total"], 1);
    let game = page["games"][0]["id"].clone();
    let pgn = core
        .call("gameDbGame", vec![json!(id), game])
        .await
        .expect("reads the game");
    assert!(
        pgn.as_str().expect("text").contains("1. e4 e5 2. Nf3 1-0"),
        "{pgn}"
    );
    let status = core.call("gameDbStatus", vec![]).await.expect("status");
    assert_eq!(status["databases"][0]["games"], 2);
    let free = core.call("freeSpace", vec![]).await.expect("free space");
    assert!(free.as_u64().is_some_and(|free| free > 0), "{free}");
    let profile = core
        .call("profileSize", vec![])
        .await
        .expect("profile size");
    let database = status["databases"][0]["bytes"].as_u64().expect("its size");
    assert!(
        profile.as_u64().is_some_and(|profile| profile >= database),
        "{profile} holds {database}"
    );
    let changed: Vec<Value> = host.named("profile:changed");
    assert!(
        changed
            .iter()
            .any(|change| change.to_string().contains("gameDb")),
        "{changed:?}"
    );
    let deleted = core
        .call("gameDbDelete", vec![json!(id)])
        .await
        .expect("deletes");
    assert_eq!(deleted["databases"], json!([]));
    core.close().await;
}

#[tokio::test]
async fn your_games_are_a_database_the_core_keeps() {
    use kchess_core_store::store::games;
    use support::store::{library_game, list};

    let profile = tempfile::tempdir().expect("profile");
    let host = support::host();
    let core = Core::open(Config::new(profile.path().to_path_buf()), host.clone()).expect("opens");
    let status = core.call("gameDbStatus", vec![]).await.expect("status");
    assert_eq!(status["databases"], json!([]));
    core.call("addAccount", vec![json!("Alice")])
        .await
        .expect("adds the account");
    let pgn = "[White \"Alice\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 1-0\n";
    let synced = json!([
        library_game("g1", &[("pgn", json!(pgn))]),
        library_game("g2", &[("pgn", json!(pgn.replace("e4 e5", "d4 d5")))]),
    ]);
    core.database_for_tests()
        .write_async(move |c| games::save_games(c.host, c.db, "Alice", list(&synced), Some(1)))
        .await
        .expect("synced");
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    core.call(
        "saveArchivedGame",
        vec![json!({
            "id": "board1", "source": "board", "startedAt": 1, "updatedAt": 2, "white": "Ana",
            "black": "Ben", "result": "1/2-1/2", "reason": "agreement", "timeControl": "-",
            "finished": true, "setup": { "variant": "standard", "fen": start },
            "moves": ["e2e4", "c7c5"],
        })],
    )
    .await
    .expect("saves the played game");
    let report = core.own_games_settled_for_tests().await;
    assert_eq!(report.rebuilds, 1);
    let status = core.call("gameDbStatus", vec![]).await.expect("status");
    let own = &status["databases"][0];
    assert_eq!(
        (&own["id"], &own["name"], &own["source"], &own["games"]),
        (
            &json!("own"),
            &json!("Your games"),
            &json!("own"),
            &json!(3)
        )
    );
    core.call("resumeOnline", vec![])
        .await
        .expect("no game is live");
    let lookup = core
        .call(
            "positionLookup",
            vec![
                json!("database"),
                json!(start),
                json!({ "database": "own" }),
            ],
        )
        .await
        .expect("looks up");
    assert_eq!(lookup["total"], 3);
    let page = core
        .call(
            "gameDbGames",
            vec![json!({ "database": "own", "player": "alice", "offset": 0, "limit": 20 })],
        )
        .await
        .expect("searches");
    assert_eq!(page["total"], 2);
    let refused = core
        .call("gameDbDelete", vec![json!("own")])
        .await
        .expect_err("Your games stays");
    assert!(refused.message.starts_with("Your games"), "{refused:?}");
    let changed: Vec<Value> = host.named("profile:changed");
    assert!(
        changed
            .iter()
            .any(|change| change["areas"] == json!(["gameDb"])),
        "{changed:?}"
    );
    core.close().await;
}

#[tokio::test]
async fn each_import_is_listed_as_a_job_with_how_it_ended() {
    let (profile, files) = (
        tempfile::tempdir().expect("profile"),
        tempfile::tempdir().expect("files"),
    );
    let host = support::host();
    let core = Core::open(Config::new(profile.path().to_path_buf()), host.clone()).expect("opens");
    core.call("gameDbImport", vec![json!(pgn_file(files.path(), GAMES))])
        .await
        .expect("imports");
    let missing = files.path().join("missing.pgn");
    core.call("gameDbImport", vec![json!(missing.to_string_lossy())])
        .await
        .expect_err("a missing file is not imported");
    let jobs = core
        .call("watchJobs", vec![])
        .await
        .expect("lists the jobs");
    let ended: Vec<(&str, &str)> = jobs["value"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|job| {
            (
                job["kind"].as_str().expect("a kind"),
                job["phase"]["state"].as_str().expect("a state"),
            )
        })
        .collect();
    assert_eq!(
        ended,
        [("gameImport", "finished"), ("gameImport", "failed")]
    );
    assert!(!jobs["value"][1]["phase"]["message"].is_null());
    let detail = &jobs["value"][0]["detail"];
    assert_eq!(detail["of"], "gameDb");
    assert_eq!(detail["progress"]["phase"], "done");
    assert!(detail["progress"]["games"].as_u64() > Some(0), "{detail}");
    core.close().await;
}

#[tokio::test]
async fn closing_the_core_ends_an_import_and_leaves_no_database() {
    let (profile, files) = (
        tempfile::tempdir().expect("profile"),
        tempfile::tempdir().expect("files"),
    );
    let host = support::host();
    let core = Arc::new(
        Core::open(Config::new(profile.path().to_path_buf()), host.clone()).expect("opens"),
    );
    let path = pgn_file(files.path(), &GAMES.repeat(20_000));
    let import = {
        let core = Arc::clone(&core);
        tokio::spawn(async move { core.call("gameDbImport", vec![json!(path)]).await })
    };
    support::until("the import to report progress", || {
        !host.named("gamedb:progress").is_empty()
    })
    .await;
    tokio::time::timeout(Duration::from_secs(60), core.close())
        .await
        .expect("closing returns while the import runs");
    let answer = import.await.expect("the import task");
    assert!(answer.is_err(), "{answer:?}");
    let left: Vec<String> = std::fs::read_dir(profile.path().join("databases"))
        .map(|entries| {
            entries
                .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
}
