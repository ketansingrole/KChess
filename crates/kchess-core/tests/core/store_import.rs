use crate::support;

use std::fs;
use std::path::PathBuf;

use kchess_core_store::store::{games, import, lookups};
use rusqlite::Connection;
use serde_json::{Value, json};
use support::store::{Secrets, Store, encrypt, game_page};

fn earlier_database(sql: &str) -> (Store, PathBuf) {
    let earlier = Store::new(None, Secrets::OFF);
    earlier.read(|_| Ok(())).expect("the database opens");
    earlier.close();
    let path = earlier.path().join("kchess.db");
    Connection::open(&path)
        .and_then(|connection| connection.execute_batch(sql))
        .expect("the earlier database is written");
    (earlier, path)
}

fn usernames(data: &Value) -> Vec<String> {
    data["accounts"]
        .as_array()
        .expect("accounts")
        .iter()
        .map(|account| account["username"].as_str().unwrap_or("<null>").to_string())
        .collect()
}

fn ids(page: &Value) -> Vec<String> {
    page["games"]
        .as_array()
        .expect("games")
        .iter()
        .map(|game| game["id"].as_str().expect("id").to_string())
        .collect()
}

#[test]
fn the_json_backup_is_taken_with_its_tokens_and_both_files_are_archived() {
    let store = Store::new(None, Secrets::ON);
    let dir = store.path().to_path_buf();
    fs::write(
        dir.join("kchess-data.json"),
        json!({
            "settings": {
                "appearance": "dark",
                "boardPreset": "chess.com",
                "soundVolume": 80,
                "promotion": "odd",
            },
            "accounts": [
                { "username": "Alice", "connected": true },
                { "username": "Bob", "connected": false },
            ],
            "games": [
                {
                    "id": "Old0001",
                    "account": "Alice",
                    "createdAt": 1,
                    "lastMoveAt": 1,
                    "rated": true,
                    "speed": "blitz",
                    "perf": "blitz",
                    "status": "mate",
                    "color": "white",
                    "opponent": "Bob",
                    "moves": "e4 e5",
                },
                {
                    "id": "Live0001",
                    "account": "Alice",
                    "createdAt": 2,
                    "lastMoveAt": 2,
                    "rated": false,
                    "speed": "rapid",
                    "perf": "rapid",
                    "status": "started",
                    "color": "black",
                    "opponent": "Bob",
                    "moves": "",
                },
            ],
        })
        .to_string(),
    )
    .expect("backup written");
    fs::write(
        dir.join("lichess-tokens.json"),
        json!({ "Alice": encrypt("lip_alice") }).to_string(),
    )
    .expect("tokens written");

    let settings = store
        .read(|c| games::get_settings(c.db))
        .expect("getSettings");
    assert_eq!(settings["appearance"], json!("dark"));
    assert_eq!(settings["boardTheme"], json!("green"));
    assert_eq!(settings["promotion"], json!("premove"));
    assert_eq!(settings["soundVolume"], json!(0.8));

    let data = store
        .read(|c| games::load_app_data(c.db))
        .expect("loadData");
    assert_eq!(usernames(&data), ["Alice", "Bob"]);
    assert_eq!(data["accounts"][0]["connected"], json!(true));
    assert_eq!(data["gameCount"], json!(1));
    let page = store
        .read(|c| game_page(c, &json!({ "offset": 0, "limit": 10 })))
        .expect("gamePage");
    assert_eq!(ids(&page), ["Old0001"]);
    assert_eq!(store.token("Alice").as_deref(), Some("lip_alice"));

    assert!(!dir.join("kchess-data.json").exists());
    assert!(dir.join("kchess-data.json.bak").exists());
    assert!(dir.join("lichess-tokens.json.bak").exists());
}

#[test]
fn an_earlier_main_database_is_imported_once_with_its_plaintext_tokens_encrypted() {
    let (_earlier, legacy) = earlier_database(
        "CREATE TABLE app_settings (key TEXT, value TEXT);
         INSERT INTO app_settings VALUES ('app.appearance_mode', 'light'), ('sound.enabled', 'false'),
           ('sound.volume', '40'), ('engine.custom_path', '/opt/fish');
         CREATE TABLE lichess_accounts (username TEXT, auth_kind TEXT, last_synced_at INTEGER);
         INSERT INTO lichess_accounts VALUES ('Carol', 'oauth', 5);
         CREATE TABLE lichess_games (game_id TEXT, account_username TEXT, played_at INTEGER, rated INTEGER,
           speed TEXT, perf TEXT, status TEXT, winner TEXT, color TEXT, opponent_name TEXT,
           opponent_rating INTEGER, player_rating INTEGER, rating_diff INTEGER, opening_name TEXT, moves TEXT);
         INSERT INTO lichess_games VALUES ('Legacy01', 'Carol', 7, 1, 'bullet', 'bullet', 'resign', 'black',
           'white', 'Dan', 1500, 1510, -4, NULL, 'e4 e5');
         CREATE TABLE lichess_tokens (username TEXT, token TEXT);
         INSERT INTO lichess_tokens VALUES ('Carol', 'lip_carol');",
    );
    let store = Store::new(Some(legacy.clone()), Secrets::ON);

    let settings = store
        .read(|c| games::get_settings(c.db))
        .expect("getSettings");
    assert_eq!(settings["appearance"], json!("light"));
    let earlier = Connection::open(&legacy).expect("the earlier database");
    let count = |sql: &str| -> i64 { earlier.query_row(sql, [], |row| row.get(0)).expect(sql) };
    assert_eq!(count("SELECT COUNT(*) FROM lichess_tokens"), 0);
    assert_eq!(count("SELECT COUNT(*) FROM lichess_games"), 1);
    drop(earlier);
    assert_eq!(settings["soundEnabled"], json!(false));
    assert_eq!(settings["soundVolume"], json!(0.4));
    assert_eq!(settings["enginePath"], json!("/opt/fish"));
    let data = store
        .read(|c| games::load_app_data(c.db))
        .expect("loadData");
    assert_eq!(usernames(&data), ["Carol"]);
    assert_eq!(data["accounts"][0]["connected"], json!(true));
    let page = store
        .read(|c| game_page(c, &json!({ "offset": 0, "limit": 10 })))
        .expect("gamePage");
    assert_eq!(page["games"][0]["id"], json!("Legacy01"));
    assert_eq!(page["games"][0]["opponentRating"], json!(1500));
    assert_eq!(store.token("Carol").as_deref(), Some("lip_carol"));
    store.close();
    Connection::open(&legacy)
        .and_then(|earlier| {
            earlier.execute_batch(
                "INSERT INTO lichess_accounts VALUES ('Dora', 'oauth', 6);
                 INSERT INTO app_settings VALUES ('app.appearance_mode', 'dark');",
            )
        })
        .expect("the earlier database changes");
    let store = store.reopen_with(Secrets::ON);
    assert_eq!(
        usernames(
            &store
                .read(|c| games::load_app_data(c.db))
                .expect("loadData")
        ),
        ["Carol"]
    );
    assert_eq!(
        store
            .read(|c| games::load_app_data(c.db))
            .expect("loadData")["gameCount"],
        json!(1)
    );
    assert_eq!(
        store
            .read(|c| lookups::explorer_account(c.db))
            .expect("explorerAccount"),
        json!("Carol")
    );
}

#[test]
fn an_earlier_database_leaves_its_tokens_out_when_os_encryption_is_unavailable() {
    let (_earlier, legacy) = earlier_database(
        "CREATE TABLE lichess_accounts (username TEXT, auth_kind TEXT, last_synced_at INTEGER);
         INSERT INTO lichess_accounts VALUES ('Erin', 'password', NULL);
         CREATE TABLE lichess_tokens (username TEXT, token TEXT);
         INSERT INTO lichess_tokens VALUES ('Erin', 'lip_erin');",
    );
    let store = Store::new(Some(legacy), Secrets::OFF);
    let data = store
        .read(|c| games::load_app_data(c.db))
        .expect("loadData");
    assert_eq!(usernames(&data), ["Erin"]);
    assert_eq!(data["accounts"][0]["connected"], json!(false));
    assert_eq!(store.token("Erin"), None);
}

#[test]
fn a_waiting_login_gives_way_to_what_the_player_did_since() {
    let (_earlier, legacy) = earlier_database(
        "CREATE TABLE lichess_accounts (username TEXT, auth_kind TEXT, last_synced_at INTEGER);
         INSERT INTO lichess_accounts VALUES ('Carol', 'oauth', NULL);
         INSERT INTO lichess_accounts VALUES ('Dave', 'oauth', NULL);
         INSERT INTO lichess_accounts VALUES ('Erin', 'oauth', NULL);
         CREATE TABLE lichess_tokens (username TEXT, token TEXT);
         INSERT INTO lichess_tokens VALUES ('Carol', 'lip_carol');
         INSERT INTO lichess_tokens VALUES ('Dave', 'lip_dave');
         INSERT INTO lichess_tokens VALUES ('Erin', 'lip_erin');",
    );
    let store = Store::new(Some(legacy), Secrets::OFF);
    let data = store
        .read(|c| games::load_app_data(c.db))
        .expect("imported");
    assert!(
        data["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|account| account["connected"] == json!(false)),
        "{data}"
    );
    assert_eq!(
        store.rows("SELECT COUNT(*) AS n FROM legacy_logins"),
        [json!({ "n": 3 })]
    );
    store
        .write(|c| games::save_login(c.db, "Carol", &encrypt("lip_new")))
        .expect("Carol signs in");
    store
        .write(|c| games::remove_account(c.db, "Dave"))
        .expect("Dave is removed");
    let due = |store: &Store| {
        store
            .write(|c| {
                import::due_legacy_logins(c).map(|logins| {
                    let due: Vec<_> = logins.due.into_iter().map(|e| e.account).collect();
                    (due, logins.done)
                })
            })
            .expect("due")
    };
    assert_eq!(due(&store), json!([["Erin"], ["Carol", "Dave"]]));
    assert_eq!(due(&store), json!([["Erin"], ["Carol", "Dave"]]));
    let gone = vec![Some("Carol".to_string()), Some("Dave".to_string())];
    store
        .write(|c| import::forget_legacy_logins(c.db, &gone))
        .expect("removed");
    assert_eq!(due(&store), json!([[], ["Erin"]]));
    assert_eq!(
        store
            .read(|c| games::token_ciphertext(c.db, "Carol"))
            .expect("Carol's login"),
        json!(encrypt("lip_new"))
    );
}

#[test]
fn damaged_backups_are_read_as_no_backup_and_nothing_is_imported_from_them() {
    let store = Store::new(None, Secrets::ON);
    let dir = store.path().to_path_buf();
    fs::write(dir.join("kchess-data.json"), "{ not json").expect("backup written");
    fs::write(dir.join("lichess-tokens.json"), "{ not json").expect("tokens written");
    assert_eq!(
        usernames(
            &store
                .read(|c| games::load_app_data(c.db))
                .expect("loadData")
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        fs::read_to_string(dir.join("kchess-data.json")).expect("backup kept"),
        "{ not json"
    );
}

#[test]
fn a_null_token_is_skipped_and_the_rest_imported() {
    let (_earlier, legacy) = earlier_database(
        "CREATE TABLE app_settings (key TEXT, value TEXT);
         INSERT INTO app_settings VALUES ('app.appearance_mode', 'dark');
         CREATE TABLE lichess_accounts (username TEXT, auth_kind TEXT, last_synced_at INTEGER);
         INSERT INTO lichess_accounts VALUES ('Frank', 'oauth', NULL);
         CREATE TABLE lichess_tokens (username TEXT, token TEXT);
         INSERT INTO lichess_tokens VALUES ('Frank', NULL);",
    );
    let store = Store::new(Some(legacy), Secrets::ON);
    assert_eq!(
        store
            .read(|c| games::get_settings(c.db))
            .expect("getSettings")["appearance"],
        json!("dark")
    );
    assert_eq!(
        usernames(
            &store
                .read(|c| games::load_app_data(c.db))
                .expect("loadData")
        ),
        ["Frank"]
    );
}

#[test]
fn null_accounts_and_null_tokens_are_skipped_without_encryption() {
    let (_earlier, legacy) = earlier_database(
        "CREATE TABLE app_settings (key TEXT, value TEXT);
         INSERT INTO app_settings VALUES ('app.appearance_mode', 'dark');
         CREATE TABLE lichess_accounts (username TEXT, auth_kind TEXT, last_synced_at INTEGER);
         INSERT INTO lichess_accounts VALUES (NULL, 'password', NULL);
         CREATE TABLE lichess_tokens (username TEXT, token TEXT);
         INSERT INTO lichess_tokens VALUES (NULL, 'lip_orphan'), ('Grace', NULL);",
    );
    let store = Store::new(Some(legacy), Secrets::OFF);
    assert_eq!(
        store
            .read(|c| games::get_settings(c.db))
            .expect("getSettings")["appearance"],
        json!("dark")
    );
    assert_eq!(
        store.rows("SELECT username FROM accounts"),
        Vec::<Value>::new()
    );
    assert_eq!(
        usernames(
            &store
                .read(|c| games::load_app_data(c.db))
                .expect("loadData")
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        store.rows("SELECT COUNT(*) AS n FROM tokens WHERE username = 'null'"),
        [json!({ "n": 0 })]
    );
}

#[test]
fn a_backup_with_invalid_times_and_nameless_accounts_still_imports_and_loads() {
    let store = Store::new(None, Secrets::OFF);
    let dir = store.path().to_path_buf();
    let game = |id: &str, created: Value| {
        json!({
            "id": id, "account": "Alice", "createdAt": created, "lastMoveAt": 1, "rated": true,
            "speed": "blitz", "perf": "blitz", "status": "mate", "color": "white",
            "opponent": "Bob", "moves": "e4 e5",
        })
    };
    let mut games = Vec::new();
    for n in 0..40 {
        let created = if n % 3 == 0 { json!("soon") } else { json!(n) };
        games.push(game(&format!("Game{n:04}"), created));
    }
    fs::write(
        dir.join("kchess-data.json"),
        json!({
            "accounts": [{ "connected": true }, { "username": "Alice", "connected": true }],
            "games": games,
        })
        .to_string(),
    )
    .expect("backup written");
    let data = store
        .read(|c| games::load_app_data(c.db))
        .expect("loadData");
    assert_eq!(usernames(&data), ["Alice"]);
    assert_eq!(data["gameCount"], json!(26));
    let page = store
        .read(|c| game_page(c, &json!({ "offset": 0, "limit": 1 })))
        .expect("gamePage");
    assert_eq!(ids(&page), ["Game0038"]);
}

#[test]
fn an_earlier_database_that_fails_to_read_is_not_half_imported() {
    let (_earlier, legacy) = earlier_database(
        "CREATE TABLE app_settings (key TEXT, value TEXT);
         INSERT INTO app_settings VALUES ('app.appearance_mode', 'dark');
         CREATE TABLE lichess_accounts (username TEXT, auth_kind TEXT, last_synced_at INTEGER);
         INSERT INTO lichess_accounts VALUES ('Grace', 'oauth', NULL);
         CREATE VIEW lichess_tokens AS SELECT json('not json') AS username, 'lip_grace' AS token;",
    );
    let store = Store::new(Some(legacy), Secrets::OFF);
    assert_eq!(
        store
            .read(|c| games::get_settings(c.db))
            .expect("getSettings")["appearance"],
        json!("system")
    );
    assert_eq!(
        store.rows("SELECT username FROM accounts"),
        Vec::<Value>::new()
    );
    assert_eq!(store.rows("SELECT id FROM settings"), Vec::<Value>::new());
}

#[test]
fn an_older_schema_imports_what_it_has_once() {
    let (_earlier, legacy) = earlier_database(
        "CREATE TABLE lichess_accounts (username TEXT, auth_kind TEXT, last_synced_at INTEGER);
         INSERT INTO lichess_accounts VALUES ('Heidi', 'oauth', NULL);
         CREATE TABLE lichess_games (game_id TEXT, account_username TEXT);
         INSERT INTO lichess_games VALUES ('g1', 'Heidi');",
    );
    let store = Store::new(Some(legacy), Secrets::OFF);
    let data = store
        .read(|c| games::load_app_data(c.db))
        .expect("loadData");
    assert_eq!(usernames(&data), ["Heidi"]);
}

#[test]
fn an_earlier_database_unreadable_at_first_is_merged_once_it_reads() {
    let (_earlier, legacy) = earlier_database(
        "CREATE TABLE app_settings (key TEXT, value TEXT);
         INSERT INTO app_settings VALUES ('app.appearance_mode', 'dark');
         CREATE TABLE lichess_accounts (username TEXT, auth_kind TEXT, last_synced_at INTEGER);
         INSERT INTO lichess_accounts VALUES ('Grace', 'oauth', NULL);
         INSERT INTO lichess_accounts VALUES ('Heidi', 'oauth', NULL);
         CREATE TABLE lichess_games (game_id TEXT, account_username TEXT, played_at INTEGER, rated INTEGER,
           speed TEXT, perf TEXT, status TEXT, winner TEXT, color TEXT, opponent_name TEXT,
           opponent_rating INTEGER, player_rating INTEGER, rating_diff INTEGER, opening_name TEXT, moves TEXT);
         INSERT INTO lichess_games VALUES ('Legacy01', 'Grace', 7, 1, 'bullet', 'bullet', 'resign', 'black',
           'white', 'Dan', 1500, 1510, -4, NULL, 'e4 e5');
         INSERT INTO lichess_games VALUES ('Legacy02', 'Heidi', 8, 1, 'blitz', 'blitz', 'mate', 'white',
           'white', 'Erin', 1500, 1510, 6, NULL, 'd4 d5');
         CREATE VIEW lichess_tokens AS SELECT json('not json') AS username, 'lip_grace' AS token;",
    );
    let store = Store::new(Some(legacy.clone()), Secrets::ON);
    assert_eq!(
        store.rows("SELECT username FROM accounts"),
        Vec::<Value>::new()
    );
    store
        .write(|c| {
            let mut settings = games::get_settings(c.db)?.into_inner();
            settings.frontend.appearance = kchess_contracts::types::Appearance::Light;
            games::save_settings(c.db, &kchess_contracts::types::Settings::new(settings)?)
        })
        .expect("saveSettings");
    store
        .save_login("heidi", "lip_heidi_new", true)
        .expect("saveLogin");

    Connection::open(&legacy)
        .and_then(|connection| {
            connection.execute_batch(
                "DROP VIEW lichess_tokens;
                 CREATE TABLE lichess_tokens (username TEXT, token TEXT);
                 INSERT INTO lichess_tokens VALUES ('Grace', 'lip_grace');
                 INSERT INTO lichess_tokens VALUES ('Heidi', 'lip_heidi_old');",
            )
        })
        .expect("the earlier database reads again");
    let store = store.reopen_with(Secrets::ON);
    let data = store
        .read(|c| games::load_app_data(c.db))
        .expect("loadData");
    let mut names = usernames(&data);
    names.sort();
    assert_eq!(names, ["Grace", "heidi"], "no second Heidi");
    assert_eq!(data["gameCount"], json!(2));
    assert_eq!(
        store
            .read(|c| games::get_settings(c.db))
            .expect("getSettings")["appearance"],
        json!("light"),
        "the setting chosen since stays"
    );
    assert_eq!(store.token("Grace").as_deref(), Some("lip_grace"));
    assert_eq!(
        store.token("heidi").as_deref(),
        Some("lip_heidi_new"),
        "the login made since stays"
    );
    assert_eq!(
        store.rows("SELECT username FROM accounts WHERE connected = 1 ORDER BY username"),
        vec![
            json!({ "username": "Grace" }),
            json!({ "username": "heidi" })
        ]
    );
    assert_eq!(
        store.rows("SELECT id FROM legacy_import"),
        Vec::<Value>::new(),
        "the finished import does not run again"
    );
    let plaintext: i64 = Connection::open(&legacy)
        .and_then(|c| c.query_row("SELECT COUNT(*) FROM lichess_tokens", [], |row| row.get(0)))
        .expect("plaintext counted");
    assert_eq!(plaintext, 0, "both plaintext logins are removed");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_call_finds_an_earlier_releases_games_whatever_it_is() {
    let (_earlier, legacy) = earlier_database(
        "CREATE TABLE lichess_accounts (username TEXT, auth_kind TEXT, last_synced_at INTEGER);
         INSERT INTO lichess_accounts VALUES ('Carol', 'oauth', 5);
         CREATE TABLE lichess_games (game_id TEXT, account_username TEXT, played_at INTEGER, rated INTEGER,
           speed TEXT, perf TEXT, status TEXT, winner TEXT, color TEXT, opponent_name TEXT,
           opponent_rating INTEGER, player_rating INTEGER, rating_diff INTEGER, opening_name TEXT, moves TEXT);
         INSERT INTO lichess_games VALUES ('Legacy01', 'Carol', 7, 1, 'bullet', 'bullet', 'resign', 'black',
           'white', 'Dan', 1500, 1510, -4, NULL, 'e4 e5');",
    );
    let profile = tempfile::tempdir().expect("profile");
    let config = kchess_core::Config {
        legacy_database_path: Some(legacy),
        system_credentials: true,
        test: Some(kchess_core::TestSwitches::default()),
        ..kchess_core::Config::new(profile.path().to_path_buf())
    };
    let core = kchess_core::Core::open(config, support::host()).expect("opens");
    let report = core
        .call("insights", vec![json!({ "account": "Carol" })])
        .await
        .expect("insights");
    assert_eq!(report["total"], json!(1), "{report}");
    core.close().await;
}

#[test]
fn a_backup_whose_games_or_accounts_are_not_a_list_is_refused_in_plain_words() {
    let store = Store::new(None, Secrets::OFF);
    let backup = store.path().join("kchess-data.json");
    fs::write(&backup, json!({ "games": "none" }).to_string()).expect("backup written");
    let refused = store
        .db
        .write(import::migrate)
        .expect_err("games that are not a list");
    assert_eq!(refused.message, "The old profile's games are not a list.");
    assert!(backup.exists());

    let store = Store::new(None, Secrets::OFF);
    let backup = store.path().join("kchess-data.json");
    fs::write(
        &backup,
        json!({ "accounts": { "username": "Alice" } }).to_string(),
    )
    .expect("backup written");
    store
        .db
        .write(import::migrate)
        .expect("an import that fails is logged");
    assert!(
        store
            .host
            .logged("JSON migration failed: The old profile's accounts are not a list.")
    );
    assert!(backup.exists());
}

#[test]
fn a_backups_chess_com_preset_becomes_the_green_board_only_without_a_theme() {
    let cases = [
        (json!({ "boardPreset": "chess.com" }), "green"),
        (
            json!({ "boardPreset": "chess.com", "boardTheme": null }),
            "green",
        ),
        (
            json!({ "boardPreset": "chess.com", "boardTheme": "blue" }),
            "blue",
        ),
        (json!({ "boardPreset": "lichess" }), "brown"),
        (json!({}), "brown"),
    ];
    for (stored, theme) in cases {
        let settings = import::backup_settings(stored.as_object().expect("settings object"));
        assert_eq!(
            serde_json::to_value(settings).expect("settings")["boardTheme"],
            json!(theme),
            "{stored}"
        );
    }
}
