use crate::fixtures;

use std::sync::{Arc, OnceLock};

use fixtures::{
    MemoryStore, MemoryTokens, Recording, Reply, game_json, lichess_service, ndjson, serve,
};
use kchess_core_lichess::lichess::accounts::Lichess;
use serde_json::{Value, json};

fn page_of(prefix: &str, count: usize, first_created: i64) -> Vec<Value> {
    (0..count)
        .map(|i| {
            game_json(
                &format!("{prefix}{i:04}"),
                first_created - i as i64,
                "Alice",
                "Bob",
            )
        })
        .collect()
}

#[tokio::test]
async fn syncing_pages_backwards_and_saves_each_page() {
    let fixture = serve(|seen| {
        let games = match seen.query("max").as_deref() {
            Some("100") => page_of("Newest", 100, 10_000_000),
            Some("901") => page_of("Newer", 901, 9_999_901),
            _ => page_of("Older", 5, 9_000_000),
        };
        Reply::Text(200, "application/x-ndjson", ndjson(&games))
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let tokens = MemoryTokens::with(&[("Alice", "lip_alice")]);
    let lichess = lichess_service(&fixture.base, &host, store.clone(), tokens);

    lichess.sync_games(Some("Alice")).await.unwrap();

    let pages = fixture.to("/api/games/user/Alice");
    assert_eq!(pages.len(), 3);
    assert_eq!(pages[0].query("ongoing").as_deref(), Some("true"));
    let asked: Vec<_> = pages
        .iter()
        .map(|seen| (seen.query("max"), seen.query("until")))
        .collect();
    let page = |max: &str, until: Option<&str>| (Some(max.into()), until.map(String::from));
    assert_eq!(
        asked,
        [
            page("100", None),
            page("901", Some("9999902")),
            page("1000", Some("9999001")),
        ]
    );
    assert!(
        pages
            .iter()
            .all(|seen| seen.header("authorization") == Some("Bearer lip_alice"))
    );
    assert_eq!(store.games.lock().unwrap().len(), 1006);
    assert!(store.cursors.lock().unwrap().contains_key("alice"));
}

#[tokio::test]
async fn data_cleared_while_the_play_times_are_read_stops_the_sync() {
    let (store, outcome) = interrupted_sync("/api/users", |lichess| {
        lichess.cancel_account_syncs(&["Alice".to_string()]);
    })
    .await;
    assert_eq!(outcome.unwrap_err(), "Sync was cancelled.");
    assert!(store.games.lock().unwrap().is_empty());
    assert!(store.cursors.lock().unwrap().is_empty());
}

async fn interrupted_sync(
    during: &'static str,
    interrupt: fn(&Lichess),
) -> (Arc<MemoryStore>, Result<(), String>) {
    let slot: Arc<OnceLock<Arc<Lichess>>> = Arc::new(OnceLock::new());
    let for_fixture = Arc::clone(&slot);
    let fixture = serve(move |seen| {
        if seen.path() == during
            && let Some(lichess) = for_fixture.get()
        {
            interrupt(lichess);
        }
        match seen.path() {
            "/api/users" => Reply::Json(
                200,
                json!([{ "username": "Alice", "playTime": { "total": 10 } }]).to_string(),
            ),
            "/api/games/user/Alice" => Reply::Text(
                200,
                "application/x-ndjson",
                ndjson(&page_of("Game", 1, 7_000_000)),
            ),
            _ => Reply::Json(404, "{}".into()),
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let lichess = lichess_service(
        &fixture.base,
        &host,
        store.clone(),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    );
    let _ = slot.set(Arc::clone(&lichess));
    let outcome = lichess
        .sync_games(Some("Alice"))
        .await
        .map_err(|error| error.message);
    (store, outcome)
}

#[tokio::test]
async fn a_logout_during_a_download_saves_nothing() {
    let (store, outcome) = interrupted_sync("/api/games/user/Alice", |lichess| {
        lichess.invalidate_login(&["Alice".to_string()])
    })
    .await;
    assert_eq!(outcome.unwrap_err(), "Sync was cancelled.");
    assert!(store.games.lock().unwrap().is_empty());
    assert!(store.cursors.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_rejected_token_falls_back_to_an_anonymous_export() {
    let fixture = serve(|seen| {
        if seen.header("authorization").is_some() {
            Reply::Json(401, r#"{"error":"No such token"}"#.into())
        } else {
            Reply::Text(
                200,
                "application/x-ndjson",
                ndjson(&page_of("Game", 1, 5_000_000)),
            )
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let lichess = lichess_service(
        &fixture.base,
        &host,
        store.clone(),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    );

    lichess.sync_games(Some("Alice")).await.unwrap();

    let auths: Vec<Option<String>> = fixture
        .to("/api/games/user/Alice")
        .iter()
        .map(|seen| seen.header("authorization").map(str::to_string))
        .collect();
    assert_eq!(auths, vec![Some("Bearer lip_alice".to_string()), None]);
    assert_eq!(store.games.lock().unwrap().len(), 1);

    assert!(store.cursors.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_failed_export_does_not_move_the_cursor() {
    let fixture = serve(|_| Reply::Json(503, String::new())).await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let lichess = lichess_service(
        &fixture.base,
        &host,
        store.clone(),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    );

    let error = lichess.sync_games(Some("Alice")).await.unwrap_err();
    assert_eq!(error.kind, Some(kchess_contracts::ErrorKind::Unavailable));
    assert!(store.cursors.lock().unwrap().is_empty());
    assert!(store.games.lock().unwrap().is_empty());
}

#[tokio::test]
async fn signing_out_revokes_each_connected_login_on_lichess() {
    let fixture = serve(|seen| match seen.header("authorization") {
        Some("Bearer lip_alice") => Reply::Json(500, String::new()),
        _ => Reply::Text(204, "text/plain", String::new()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true), ("Bob", true), ("Carol", false)]);
    let lichess = lichess_service(
        &fixture.base,
        &host,
        store.clone(),
        MemoryTokens::with(&[("Alice", "lip_alice"), ("Bob", "lip_bob")]),
    );

    lichess.revoke_logins(None).await;
    let calls = fixture.to("/api/token");
    assert_eq!(calls.len(), 2, "the connected accounts with a login");
    assert!(calls.iter().all(|seen| seen.method == "DELETE"));
    assert_eq!(calls[1].header("authorization"), Some("Bearer lip_bob"));

    lichess.revoke_logins(Some(&["Bob".to_string()])).await;
    let calls = fixture.to("/api/token");
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].header("authorization"), Some("Bearer lip_bob"));
}
