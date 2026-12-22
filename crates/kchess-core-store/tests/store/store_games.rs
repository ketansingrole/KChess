use crate::support;

use kchess_core_store::store::{
    games::{self, MAX_GAMES},
    reviews,
};
use serde_json::{Value, json};
use support::store::{Secrets, Store, check_page_query, game_page, library_game, list, profile};

const SYNCED_AT: i64 = 1_790_812_800_000;
const PAGE_TRANSFER_BUDGET: usize = 64 * 1024;

fn fresh() -> Store {
    let store = profile();
    store.exec("INSERT INTO accounts (username, connected) VALUES ('Alice', 1), ('Bob', 0)");
    store
        .write(|c| games::save_games(c.host, c.db, "Alice", &[], Some(1)))
        .expect("saveGames");
    store
}

fn save_games(store: &Store, account: &str, games: &[Value], synced_at: i64) -> Value {
    store
        .write(|c| games::save_games(c.host, c.db, account, list(&json!(games)), Some(synced_at)))
        .expect("saveGames")
}

fn save_page(store: &Store, account: &str, games: &[Value]) -> Value {
    store
        .write(|c| games::save_games_page(c.host, c.db, account, list(&json!(games)), &[]))
        .expect("saveGamesPage")
}

fn page(store: &Store, query: Value) -> Value {
    store.read(|c| game_page(c, &query)).expect("gamePage")
}

fn ids(page: &Value) -> Vec<String> {
    page["games"]
        .as_array()
        .expect("games")
        .iter()
        .map(|game| game["id"].as_str().expect("id").to_string())
        .collect()
}

fn usernames(data: &Value) -> Vec<String> {
    data["accounts"]
        .as_array()
        .expect("accounts")
        .iter()
        .map(|account| account["username"].as_str().expect("username").to_string())
        .collect()
}

fn rows(store: &Store, sql: &str) -> Vec<Value> {
    store.rows(sql)
}

#[test]
fn logging_out_every_connected_account_erases_their_data_and_keeps_public_following() {
    let store = fresh();
    store.exec(
        "INSERT INTO accounts (username, connected) VALUES ('Carol', 1);
         INSERT INTO tokens VALUES ('Alice', 'secret'), ('Carol', 'secret');
         INSERT INTO api_cache VALUES ('alice:profile', '{}', 0), ('carol:rating', '[]', 0), ('bob:profile', '{}', 0);
         INSERT INTO usage VALUES ('alice', 'games', 2, 200, 0), ('bob', 'games', 3, 300, 0)",
    );
    save_games(&store, "Alice", &[library_game("Private1", &[])], SYNCED_AT);
    save_games(
        &store,
        "Carol",
        &[library_game("Private2", &[("account", json!("Carol"))])],
        SYNCED_AT,
    );
    save_games(
        &store,
        "Bob",
        &[library_game("Public01", &[("account", json!("Bob"))])],
        SYNCED_AT,
    );
    save_page(
        &store,
        "Alice",
        &[library_game("Pending1", &[("status", json!("started"))])],
    );
    store.exec(
        "INSERT INTO lichess_review_checks VALUES ('Private1', 0), ('Public01', 0);
         INSERT INTO reviews VALUES ('private', 'Private1', 'local', 0, 0, '{}', '{}', 0), ('shared', 'Private2', 'local', 0, 0, '{}', '{}', 0);
         INSERT INTO game_reviews VALUES ('Private1', 'private'), ('Private2', 'shared'), ('Public01', 'shared')",
    );

    let result = store
        .write(|c| games::logout_accounts(c.db, None))
        .expect("logoutAccounts");
    assert_eq!(usernames(&result), ["Bob"]);
    assert_eq!(result["accounts"][0]["connected"], json!(false));
    assert_eq!(result["gameCount"], json!(1));
    assert_eq!(
        rows(&store, "SELECT key FROM reviews"),
        [json!({ "key": "shared" })]
    );
    assert_eq!(
        rows(&store, "SELECT id FROM lichess_review_checks"),
        [json!({ "id": "Public01" })]
    );
    assert_eq!(rows(&store, "SELECT * FROM tokens"), Vec::<Value>::new());
    assert_eq!(
        rows(&store, "SELECT * FROM pending_game_sync"),
        Vec::<Value>::new()
    );
    assert_eq!(
        rows(&store, "SELECT key FROM api_cache"),
        [json!({ "key": "bob:profile" })]
    );
    assert_eq!(
        rows(&store, "SELECT account FROM usage"),
        [json!({ "account": "bob" })]
    );
    assert_eq!(
        ids(&page(&store, json!({ "offset": 0, "limit": 20 })))[0],
        "Public01"
    );
    let again = store
        .write(|c| games::logout_accounts(c.db, None))
        .expect("logoutAccounts");
    assert_eq!(usernames(&again), ["Bob"]);
    assert_eq!(again["accounts"][0]["connected"], json!(false));
}

#[test]
fn logging_out_one_account_keeps_another_connected_account_and_a_followed_player() {
    let store = fresh();
    store.exec(
        "INSERT INTO accounts (username, connected, lastSyncedAt) VALUES ('Carol', 1, NULL);
         INSERT INTO tokens VALUES ('Alice', 'secret-a'), ('Carol', 'secret-c');
         INSERT INTO api_cache VALUES ('alice:profile', '{}', 0), ('carol:profile', '{}', 0)",
    );
    save_games(&store, "Alice", &[library_game("Private1", &[])], SYNCED_AT);
    save_games(
        &store,
        "Carol",
        &[library_game("Private2", &[("account", json!("Carol"))])],
        SYNCED_AT,
    );
    save_games(
        &store,
        "Bob",
        &[library_game("Public01", &[("account", json!("Bob"))])],
        SYNCED_AT,
    );
    let result = store
        .write(|c| games::logout_accounts(c.db, Some("aLiCe")))
        .expect("logoutAccounts");
    let mut names = usernames(&result);
    names.sort();
    assert_eq!(names, ["Bob", "Carol"]);
    let carol = result["accounts"]
        .as_array()
        .expect("accounts")
        .iter()
        .find(|account| account["username"] == "Carol")
        .expect("Carol remains");
    assert_eq!(carol["connected"], json!(true));
    assert_eq!(result["gameCount"], json!(2));
    assert_eq!(
        rows(&store, "SELECT username FROM tokens"),
        [json!({ "username": "Carol" })]
    );
    assert_eq!(
        rows(&store, "SELECT key FROM api_cache"),
        [json!({ "key": "carol:profile" })]
    );
    store
        .write(|c| games::logout_accounts(c.db, Some("Bob")))
        .expect("logoutAccounts");
    assert_eq!(
        usernames(
            &store
                .read(|c| games::load_app_data(c.db))
                .expect("loadData")
        )
        .len(),
        2
    );
}

#[test]
fn bounded_pages_transfer_with_combined_filters_and_pgn_is_read_on_demand() {
    let store = fresh();
    let games: Vec<Value> = (0..240)
        .map(|i| {
            library_game(
                &format!("G{i:07}"),
                &[
                    ("rated", json!(i % 2 == 0)),
                    ("winner", json!(if i % 3 == 0 { "black" } else { "white" })),
                    ("createdAt", json!(i)),
                ],
            )
        })
        .collect();
    save_games(&store, "Alice", &games, SYNCED_AT);
    let data = store
        .read(|c| games::load_app_data(c.db))
        .expect("loadData");
    assert_eq!(data["gameCount"], json!(240));
    assert!(data.get("games").is_none());

    let query = |offset: i64| json!({ "account": "alice", "result": "loss", "rated": true, "offset": offset, "limit": 10 });
    let first = page(&store, query(0));
    let next = page(&store, query(10));
    assert_eq!(first["total"], json!(40));
    assert_eq!(first["games"].as_array().map(Vec::len), Some(10));
    let mut seen = ids(&first);
    seen.extend(ids(&next));
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 20);
    for entry in first["games"].as_array().expect("games") {
        assert_eq!(entry["rated"], json!(true));
        assert_ne!(entry["winner"], entry["color"]);
        assert!(entry.get("pgn").is_none());
    }
    let first_id = ids(&first)[0].clone();
    assert_eq!(
        store
            .read(|c| games::game_pgn(c.db, "ALICE", &first_id))
            .expect("gamePgn"),
        json!("1. e4 e5 *")
    );

    let full = page(&store, json!({ "offset": 0, "limit": 100 }));
    assert_eq!(full["games"].as_array().map(Vec::len), Some(100));
    assert!(
        full["games"]
            .as_array()
            .expect("games")
            .iter()
            .all(|g| g.get("pgn").is_none())
    );
    assert!(serde_json::to_string(&full).expect("json").len() <= PAGE_TRANSFER_BUDGET);

    for invalid in [
        json!({ "limit": 101, "offset": 0 }),
        json!({ "limit": 10, "offset": -1 }),
        json!({ "limit": 10, "offset": 0, "result": "other" }),
        json!({ "limit": 10, "offset": 0, "account": "Alice' OR 1=1" }),
    ] {
        assert!(
            check_page_query(&invalid).is_err(),
            "{invalid} must be refused"
        );
    }
}

#[test]
fn stable_tie_ordering_and_aggregates_match_the_daily_rating_fallback() {
    let store = fresh();
    let games = [
        library_game("Abcd0001", &[]),
        library_game(
            "Abcd0002",
            &[
                ("winner", json!("black")),
                ("ratingDiff", json!(-8)),
                ("createdAt", json!(1_790_899_200_000_i64)),
            ],
        ),
        library_game(
            "Abcd0003",
            &[("winner", Value::Null), ("rated", json!(false))],
        ),
        library_game(
            "Abcd0004",
            &[
                ("account", json!("Bob")),
                ("opponent", json!("Alice")),
                ("color", json!("black")),
                ("winner", json!("black")),
                ("perf", json!("rapid")),
            ],
        ),
    ];
    save_games(&store, "Alice", &games[..3], SYNCED_AT);
    save_games(&store, "Bob", &games[3..], SYNCED_AT);
    let overview = store
        .read(games::game_library_overview)
        .expect("gameLibraryOverview");
    assert_eq!(
        overview["byAccount"]["alice"],
        json!({ "total": 3, "win": 1, "loss": 1, "draw": 1 })
    );
    assert_eq!(
        overview["versus"]["bob"],
        json!({ "total": 3, "win": 1, "loss": 1, "draw": 1 })
    );
    assert!(overview["versus"].get("alice").is_none());

    assert_eq!(
        store
            .read(|c| games::rating_history(c.db, "alice"))
            .expect("gameRatingHistory"),
        json!([{ "name": "blitz", "points": [[2026, 9, 1, 1508], [2026, 9, 2, 1492]] }])
    );

    let first = page(&store, json!({ "offset": 0, "limit": 2 }));
    let next = page(&store, json!({ "offset": 2, "limit": 2 }));
    let mut keys: Vec<String> = first["games"]
        .as_array()
        .expect("games")
        .iter()
        .chain(next["games"].as_array().expect("games"))
        .map(|game| {
            format!(
                "{}{}",
                game["account"].as_str().unwrap_or(""),
                game["id"].as_str().unwrap_or("")
            )
        })
        .collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), 4);

    store
        .write(|c| games::clear_account_data(c.db, "Alice"))
        .expect("clearAccountData");
    assert_eq!(
        store
            .read(|c| games::load_app_data(c.db))
            .expect("loadData")["gameCount"],
        json!(1)
    );
    assert!(
        store
            .read(games::game_library_overview)
            .expect("gameLibraryOverview")["byAccount"]
            .get("alice")
            .is_none()
    );
}

#[test]
fn pending_changes_are_saved_atomically_live_games_are_excluded_and_cleaned_up_with_accounts() {
    let store = fresh();
    save_page(
        &store,
        "Alice",
        &[library_game("Pending1", &[("status", json!("started"))])],
    );
    assert_eq!(
        store
            .read(|c| games::pending_game_ids(c.db, "alice"))
            .expect("pendingGameIds"),
        json!(["Pending1"])
    );
    assert_eq!(
        store
            .read(|c| games::load_app_data(c.db))
            .expect("loadData")["gameCount"],
        json!(0)
    );

    let broken = library_game("Broken01", &[("createdAt", Value::Null)]);
    store
        .write(|c| {
            games::save_games_page(
                c.host,
                c.db,
                "Alice",
                list(&json!([library_game("Pending1", &[]), broken])),
                &[],
            )
        })
        .expect_err("saveGamesPage");
    assert_eq!(
        store
            .read(|c| games::pending_game_ids(c.db, "Alice"))
            .expect("pendingGameIds"),
        json!(["Pending1"])
    );
    assert_eq!(
        ids(&page(&store, json!({ "offset": 0, "limit": 20 }))),
        Vec::<String>::new()
    );

    store
        .write(|c| games::clear_account_data(c.db, "Alice"))
        .expect("clearAccountData");
    assert_eq!(
        store
            .read(|c| games::pending_game_ids(c.db, "Alice"))
            .expect("pendingGameIds"),
        json!([])
    );
    save_page(
        &store,
        "Alice",
        &[library_game("Pending2", &[("status", json!("created"))])],
    );
    store
        .write(|c| games::remove_account(c.db, "Alice"))
        .expect("removeAccount");
    assert_eq!(
        store
            .read(|c| games::pending_game_ids(c.db, "Alice"))
            .expect("pendingGameIds"),
        json!([])
    );
    let refused = store
        .write(|c| {
            games::save_games_page(
                c.host,
                c.db,
                "Alice",
                list(&json!([library_game("Pending2", &[])])),
                &[],
            )
        })
        .expect_err("saveGamesPage")
        .message;
    assert!(refused.contains("removed"), "{refused}");
}

#[test]
fn pending_ids_survive_closing_and_reopening_the_database() {
    let store = profile();
    store.exec("INSERT INTO accounts (username, connected) VALUES ('Alice', 1)");
    save_games(
        &store,
        "Alice",
        &[library_game("Pending1", &[("status", json!("started"))])],
        1000,
    );
    store.close();
    let store = store.reopen_with(Secrets::ON);
    assert_eq!(
        store
            .read(|c| games::pending_game_ids(c.db, "Alice"))
            .expect("pendingGameIds"),
        json!(["Pending1"])
    );
    save_games(&store, "Alice", &[library_game("Pending1", &[])], 2000);
    assert_eq!(
        store
            .read(|c| games::pending_game_ids(c.db, "Alice"))
            .expect("pendingGameIds"),
        json!([])
    );
    assert_eq!(
        ids(&page(&store, json!({ "offset": 0, "limit": 20 }))),
        ["Pending1"]
    );
}

#[test]
fn a_synced_game_is_found_by_its_id_alone() {
    let store = fresh();
    seed_shared_and_private(&store);
    let found = |id: &str| {
        store
            .read(|c| games::synced_game(c.db, id))
            .expect("syncedGame")
    };
    let private = found("Private1");
    assert_eq!(private["account"], json!("Alice"));
    assert_eq!(private["pgn"], json!("1. e4 e5 *"));
    assert_eq!(found("Shared01")["account"], json!("Alice"));
    assert_eq!(found("Missing1"), Value::Null);
}

fn seed_shared_and_private(store: &Store) {
    save_games(
        store,
        "Alice",
        &[library_game("Private1", &[]), library_game("Shared01", &[])],
        SYNCED_AT,
    );
    save_games(
        store,
        "Bob",
        &[library_game("Shared01", &[("account", json!("Bob"))])],
        SYNCED_AT,
    );
    store.exec(
        "INSERT INTO reviews VALUES ('rp', 'Private1', 'local', 1, 0, '{}', '{}', 0),
           ('rs', 'Shared01', 'local', 1, 0, '{}', '{}', 0);
         INSERT INTO game_reviews VALUES ('Private1', 'rp'), ('Shared01', 'rs');
         INSERT INTO lichess_review_checks VALUES ('Private1', 0), ('Shared01', 0);
         INSERT INTO usage VALUES ('alice', 'games', 1, 10, 0), ('bob', 'games', 1, 10, 0);
         INSERT INTO api_cache VALUES ('alice:profile', '{}', 0), ('bob:profile', '{}', 0);
         INSERT INTO position_lookups VALUES
           ('player:{\"player\":\"ALICE\",\"color\":\"white\"}:fen', '{}', 0),
           ('player:{\"player\":\"Bob\",\"color\":\"white\"}:fen', '{}', 0),
           ('opening:fen', '{}', 0);",
    );
}

fn kept(store: &Store) -> Value {
    json!({
        "reviews": rows(store, "SELECT key FROM reviews ORDER BY key"),
        "checks": rows(store, "SELECT id FROM lichess_review_checks ORDER BY id"),
        "cache": rows(store, "SELECT key FROM api_cache ORDER BY key"),
        "lookups": rows(store, "SELECT key FROM position_lookups ORDER BY key"),
    })
}

fn others() -> Value {
    json!({
        "reviews": [{ "key": "rs" }],
        "checks": [{ "id": "Shared01" }],
        "cache": [{ "key": "bob:profile" }],
        "lookups": [
            { "key": "opening:fen" },
            { "key": "player:{\"player\":\"Bob\",\"color\":\"white\"}:fen" },
        ],
    })
}

#[test]
fn removing_an_account_deletes_its_reviews_checks_lookups_and_usage_but_spares_shared_games() {
    let store = fresh();
    seed_shared_and_private(&store);
    store
        .write(|c| games::remove_account(c.db, "alice"))
        .expect("removeAccount");
    assert_eq!(kept(&store), others());
    assert_eq!(
        rows(&store, "SELECT account FROM usage"),
        [json!({ "account": "bob" })]
    );
    assert_eq!(
        store
            .read(|c| reviews::has_account(c.db, "Alice"))
            .expect("hasAccount"),
        json!(false)
    );
}

#[test]
fn clearing_data_deletes_it_too_but_keeps_the_account_and_its_usage_history() {
    let store = fresh();
    seed_shared_and_private(&store);
    store
        .write(|c| games::clear_account_data(c.db, "Alice"))
        .expect("clearAccountData");
    assert_eq!(kept(&store), others());
    assert_eq!(
        rows(&store, "SELECT account FROM usage WHERE account = 'alice'").len(),
        1
    );
    assert_eq!(
        store
            .read(|c| reviews::has_account(c.db, "Alice"))
            .expect("hasAccount"),
        json!(true)
    );
}

#[test]
fn with_os_encryption_a_login_and_its_account_are_stored_together_or_neither_after_a_logout() {
    let mut store = fresh();
    store.secrets = Secrets::ON;
    let cancelled = store.save_login("Carol", "lip_carol", false).unwrap_err();
    assert!(cancelled.contains("cancelled"), "{cancelled}");
    assert_eq!(
        rows(
            &store,
            "SELECT username FROM tokens WHERE username = 'Carol'"
        ),
        Vec::<Value>::new()
    );
    assert_eq!(
        store
            .read(|c| reviews::has_account(c.db, "Carol"))
            .expect("hasAccount"),
        json!(false)
    );
    let data = store.save_login("Carol", "lip_carol", true).expect("login");
    let carol = data["accounts"]
        .as_array()
        .expect("accounts")
        .iter()
        .find(|account| account["username"] == "Carol")
        .expect("Carol");
    assert_eq!(carol["connected"], json!(true));
    assert_eq!(
        rows(
            &store,
            "SELECT username FROM tokens WHERE username = 'Carol'"
        )
        .len(),
        1
    );
}

#[test]
fn a_legacy_token_that_cannot_be_stored_disconnects_its_account_but_keeps_its_games() {
    let store = fresh();
    save_page(&store, "Alice", &[library_game("Private1", &[])]);
    store.exec("INSERT INTO tokens (username, encrypted) VALUES ('Alice', 'x')");
    store
        .write(|c| games::disconnect_account(c.db, "aLiCe"))
        .expect("disconnectAccount");
    assert_eq!(
        page(&store, json!({ "offset": 0, "limit": 20 }))["total"],
        json!(1)
    );
    assert_eq!(
        store.rows("SELECT username, connected FROM accounts WHERE username = 'Alice'"),
        [json!({ "username": "Alice", "connected": 0 })]
    );
    assert_eq!(store.rows("SELECT * FROM tokens"), Vec::<Value>::new());
}

fn overview(store: &Store) -> Value {
    store
        .read(games::game_library_overview)
        .expect("gameLibraryOverview")
}

#[test]
fn library_overview_is_recomputed_after_a_login_connects_an_account() {
    let store = fresh();
    let game = library_game(
        "Login001",
        &[
            ("account", json!("Bob")),
            ("opponent", json!("Alice")),
            ("color", json!("black")),
        ],
    );
    save_games(&store, "Bob", &[game], SYNCED_AT);
    assert!(overview(&store)["versus"].get("alice").is_none());

    store
        .write(|c| games::save_login(c.db, "Bob", "ciphertext"))
        .expect("saveTokenCiphertext");
    assert_eq!(overview(&store)["versus"]["alice"]["total"], json!(1));
}

#[cfg(unix)]
#[test]
fn the_database_and_its_write_ahead_files_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let store = fresh();
    for name in ["kchess.db", "kchess.db-wal", "kchess.db-shm"] {
        let mode = std::fs::metadata(store.path().join(name))
            .unwrap_or_else(|cause| panic!("{name}: {cause}"))
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "{name}");
    }
}

#[test]
fn a_page_is_searched_by_opponent_and_opening() {
    let store = fresh();
    let game = |id: &str, opponent: &str, opening: Value, at: i64| {
        library_game(
            id,
            &[
                ("opponent", json!(opponent)),
                ("opening", opening),
                ("createdAt", json!(at)),
            ],
        )
    };
    save_games(
        &store,
        "Alice",
        &[
            game("Game0001", "Bob", json!("Sicilian Defense: Najdorf"), 4),
            game("Game0002", "Carol", json!("French Defense"), 3),
            game("Game0003", "bobby_fischer", Value::Null, 2),
            game("Game0004", "Dave", json!("Ruy Lopez"), 1),
        ],
        SYNCED_AT,
    );
    let search = |text: &str| {
        page(
            &store,
            json!({ "account": "Alice", "search": text, "offset": 0, "limit": 20 }),
        )
    };
    assert_eq!(ids(&search("BOB")), ["Game0001", "Game0003"]);
    assert_eq!(ids(&search("defense")), ["Game0001", "Game0002"]);
    assert_eq!(search("defense")["total"], json!(2));
    assert_eq!(ids(&search("najdorf")), ["Game0001"]);
    assert_eq!(ids(&search("y_f")), ["Game0003"]);
    assert_eq!(ids(&search("o%")), Vec::<String>::new());
    assert_eq!(ids(&search("  ")).len(), 4);
    assert!(
        check_page_query(&json!({ "search": "x".repeat(101), "offset": 0, "limit": 20 })).is_err()
    );
}

#[test]
fn the_retention_cap_is_applied_once_per_completed_sync_not_on_every_page() {
    let store = fresh();
    let games: Vec<Value> = (0..=MAX_GAMES)
        .map(|i| library_game(&format!("T{i:07}"), &[("createdAt", json!(i + 1))]))
        .collect();
    save_page(&store, "Alice", &games);
    assert_eq!(
        store
            .read(|c| games::load_app_data(c.db))
            .expect("loadData")["gameCount"],
        json!(MAX_GAMES + 1)
    );
    save_games(&store, "Alice", &[], 3000);
    assert_eq!(
        store
            .read(|c| games::load_app_data(c.db))
            .expect("loadData")["gameCount"],
        json!(MAX_GAMES)
    );
    assert_eq!(
        store
            .read(|c| games::game_pgn(c.db, "Alice", "T0000000"))
            .expect("gamePgn"),
        Value::Null
    );
}
