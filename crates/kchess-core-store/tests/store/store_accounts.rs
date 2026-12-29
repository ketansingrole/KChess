use crate::support;

use kchess_core_store::store::games;
use serde_json::{Value, json};
use support::store::{
    check_page_query, check_username, encrypt, game, game_page, lichess_games, parse_settings,
    profile, usernames,
};

#[test]
fn a_login_is_stored_with_its_token_which_reads_back_decrypted() {
    let store = profile();
    let data = store
        .write(|c| games::save_login(c.db, "Alice", &encrypt("lip_alice")))
        .expect("login");
    assert_eq!(usernames(&data), ["Alice"]);
    assert_eq!(data["accounts"][0]["connected"], json!(true));
    assert_eq!(store.token("Alice").as_deref(), Some("lip_alice"));
    assert_eq!(store.token("nobody"), None);
}

#[test]
fn accounts_are_added_followed_dismissed_and_removed() {
    let store = profile();
    store
        .write(|c| games::add_account(c.db, "Alice", true))
        .expect("addAccount");
    assert!(check_username("no good name!").is_err());
    let friends = store
        .write(|c| games::add_friends(c.db, &["Bob".into(), "carol".into()]))
        .expect("addFriends");
    assert_eq!(usernames(&friends), ["Alice", "Bob", "carol"]);
    assert_eq!(
        store
            .read(|c| games::dismissed_friends(c.db))
            .expect("dismissedFriends"),
        json!([])
    );
    store
        .write(|c| games::remove_account(c.db, "carol"))
        .expect("removeAccount");
    assert_eq!(
        store
            .read(|c| games::dismissed_friends(c.db))
            .expect("dismissedFriends"),
        json!(["carol"])
    );
    store
        .write(|c| games::remove_account(c.db, "Bob"))
        .expect("removeAccount");
    let after = store
        .read(|c| games::load_app_data(c.db))
        .expect("loadData");
    assert_eq!(usernames(&after), ["Alice"]);
}

#[test]
fn played_games_are_saved_listed_summarised_and_read_as_pgn() {
    let store = profile();
    store
        .write(|c| games::add_account(c.db, "Alice", true))
        .expect("addAccount");
    store
        .write(|c| {
            games::save_games(
                c.host,
                c.db,
                "Alice",
                &lichess_games(json!([
                    game("Game0001", &[]),
                    game("Game0002", &[("createdAt", json!(2_000))])
                ])),
                3_000,
            )
        })
        .expect("saveGames");
    assert_eq!(
        store
            .read(|c| games::load_app_data(c.db))
            .expect("loadData")["gameCount"],
        json!(2)
    );
    let query = json!({ "offset": 0, "limit": 1, "account": "alice" });
    let page = store.read(|c| game_page(c, &query)).expect("gamePage");
    assert_eq!(page["total"], json!(2));
    assert_eq!(page["games"][0]["id"], json!("Game0002"));
    let invalid = json!({ "offset": -1, "limit": 1 });
    assert!(check_page_query(&invalid).is_err());
    let overview = store
        .read(games::game_library_overview)
        .expect("gameLibraryOverview");
    assert_eq!(overview["byAccount"]["alice"]["total"], json!(2));
    assert_eq!(overview["byAccount"]["alice"]["win"], json!(2));
    let history = store
        .read(|c| games::rating_history(c.db, "Alice"))
        .expect("gameRatingHistory");
    assert_eq!(history.as_array().map(Vec::len), Some(1));
    assert_eq!(history[0]["name"], json!("blitz"));
    assert_eq!(
        store
            .read(|c| games::game_pgn(c.db, "Alice", "Game0001"))
            .expect("gamePgn"),
        Value::Null
    );
    assert_eq!(
        store
            .read(|c| games::pending_game_ids(c.db, "Alice"))
            .expect("pendingGameIds"),
        json!([])
    );
}

#[test]
fn a_sync_whose_account_was_removed_meanwhile_is_refused() {
    let store = profile();
    store
        .write(|c| games::add_account(c.db, "Alice", true))
        .expect("addAccount");
    store
        .write(|c| games::remove_account(c.db, "Alice"))
        .expect("removeAccount");
    assert_eq!(
        store
            .write(|c| games::save_games_page(
                c.host,
                c.db,
                "Alice",
                &lichess_games(json!([game("Game0003", &[])])),
                &[]
            ))
            .expect_err("saveGamesPage")
            .message,
        "This account was removed during sync."
    );
}

#[test]
fn settings_are_saved_and_read_back_and_cache_entries_are_kept() {
    let store = profile();
    let mut settings = store
        .read(|c| games::get_settings(c.db))
        .expect("getSettings");
    let own_looks = json!({
        "zenMode": true,
        "ownBoardLight": "#fafafa",
        "ownBoardDark": "#123456",
        "ownBoardPicture": "own-0123456789abcdef01234567",
        "ownBoardSquares": false,
        "piecesBy": "side",
        "ownPieces": "yB=own-0123456789abcdef01234567,oB=celtic",
    });
    let changed = own_looks.as_object().expect("fields");
    for (field, value) in changed {
        assert_ne!(settings[field], *value, "{field}");
        settings[field] = value.clone();
    }
    let saved = store
        .write(|c| games::save_settings(c.db, &parse_settings(settings)?))
        .expect("saveSettings");
    let read = store
        .read(|c| games::get_settings(c.db))
        .expect("getSettings");
    for (field, value) in changed {
        assert_eq!(saved[field], *value, "{field}");
        assert_eq!(read[field], *value, "{field}");
    }

    store
        .write(|c| games::write_api_cache(c.db, "ratings", &json!({ "perf": 1 })))
        .expect("writeApiCache");
    let cached = store
        .read(|c| games::read_api_cache(c.host, c.db, "ratings"))
        .expect("readApiCache");
    assert_eq!(cached[0], json!({ "perf": 1 }));
    assert!(cached[1].is_number());
}
