use std::path::{Path, PathBuf};

use kchess_core_store::store::{games, library_import, runs};
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::support::store::{Secrets, Store};

const NOW: f64 = 1_790_000_500_000.0;

fn released() -> Vec<(String, String)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/profiles");
    let mut samples: Vec<PathBuf> = std::fs::read_dir(folder)
        .expect("the sample profiles")
        .map(|entry| entry.expect("a sample profile").path())
        .collect();
    samples.sort();
    samples
        .iter()
        .map(|path| {
            let release = path.file_stem().expect("a release").to_string_lossy();
            let sql = std::fs::read_to_string(path).expect("a sample profile");
            (release.into_owned(), sql)
        })
        .collect()
}

fn opened(sql: &str) -> Store {
    let dir = tempfile::tempdir().expect("a temporary profile");
    Connection::open(dir.path().join("kchess.db"))
        .and_then(|db| {
            db.execute_batch("PRAGMA journal_mode = WAL;")?;
            db.execute_batch(sql)
        })
        .expect("the sample profile is written");
    Store::in_dir(dir, None, Secrets::ON)
}

fn contents(store: &Store) -> Value {
    let read = store.read(|c| {
        let library = library_import::library(c.host, c.db, NOW)?;
        Ok(json!({
            "data": games::load_app_data(c.db)?,
            "settings": games::get_settings(c.db)?,
            "pgn": games::game_pgn(c.db, "sample_player", "abcd1234")?,
            "library": library,
            "storm": runs::run_summary(c.host, c.db, kchess_contracts::types::RunKind::Storm)?,
        }))
    });
    read.expect("the profile reads")
}

#[test]
fn a_profile_of_every_sampled_release_opens_with_everything_in_it() {
    let samples = released();
    assert!(samples.len() >= 2, "the sample profiles are missing");
    for (release, sql) in samples {
        let store = opened(&sql);
        let all = contents(&store);
        let (data, library) = (&all["data"], &all["library"]);
        let settings = &all["settings"];
        for (name, kept) in [
            ("appearance", json!("dark")),
            ("boardTheme", json!("brown")),
            ("soundEnabled", json!(false)),
            ("soundVolume", json!(0.35)),
            ("pieceSet", json!("merida")),
            ("promotion", json!("queen")),
            ("correspondencePoll", json!(10.0)),
            ("zenMode", json!(true)),
        ] {
            assert_eq!(settings[name], kept, "{release}: {name}");
        }
        assert_eq!(
            data["accounts"].as_array().map(Vec::len),
            Some(2),
            "{release}"
        );
        assert_eq!(data["gameCount"], json!(1), "{release}");
        assert!(
            all["pgn"]
                .as_str()
                .is_some_and(|pgn| pgn.contains("a sideline"))
        );

        let study = &library["studies"][0];
        assert_eq!(library["studyError"], Value::Null, "{release}");
        assert_eq!(study["name"], json!("Openings"), "{release}");
        let chapters: Vec<&Value> = study["chapters"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|chapter| &chapter["name"])
            .collect();
        assert_eq!(
            chapters,
            [&json!("Main line"), &json!("Atomic")],
            "{release}"
        );
        let atomic = study["chapters"][1]["pgn"].as_str().unwrap_or_default();
        assert!(
            atomic.contains("Atomic") && atomic.contains("%cal"),
            "{release}"
        );

        let sessions = &library["sessions"];
        let computer = &sessions["computer"];
        assert_eq!(
            computer["moves"],
            json!(["e2e4", "e7e5", "g1f3"]),
            "{release}"
        );
        assert_eq!(computer["times"]["black"], json!(165_500.5), "{release}");
        assert_eq!(
            sessions["local"]["setup"]["variant"],
            json!("crazyhouse"),
            "{release}"
        );
        assert_eq!(sessions["analysis"]["study"], json!("s1"), "{release}");

        assert_eq!(
            library["games"][0]["moves"].as_array().map(Vec::len),
            Some(7),
            "{release}"
        );
        assert_eq!(all["storm"]["total"], json!(2), "{release}");
        assert_eq!(
            all["storm"]["best"]["standard"]["score"],
            json!(21),
            "{release}"
        );

        let reopened = store.reopen_with(Secrets::ON);
        assert_eq!(contents(&reopened), all, "{release}: opened a second time");
    }
}

#[test]
fn a_profile_from_a_newer_release_is_refused_and_left_untouched() {
    for (release, sql) in released() {
        let store = opened(&format!("{sql}\nPRAGMA user_version = 9999;"));
        let database = store.path().join("kchess.db");
        let before = std::fs::read(&database).expect("the profile");
        let refused = store.db.read(|_| Ok(())).expect_err("a newer profile");
        assert!(
            refused.message.contains("newer KChess"),
            "{}",
            refused.message
        );
        store.close();
        let after = std::fs::read(&database).expect("the profile");
        assert!(
            before == after,
            "{release}: the refused profile was written to"
        );
    }
}
