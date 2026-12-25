use crate::fixtures;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use fixtures::{
    MemoryStore, MemoryTokens, Recording, Reply, Step, capabilities_for, game_json, http_client,
    ndjson, serve,
};
use kchess_contracts::CoreError;
use kchess_core_lichess::lichess::accounts::Lichess;
use kchess_core_lichess::lichess::client::LichessClient;
use kchess_core_lichess::lichess::policy::Policy;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

pub(crate) fn service(
    base: &str,
    host: &Arc<Recording>,
    store: Arc<MemoryStore>,
    tokens: Arc<MemoryTokens>,
) -> Arc<Lichess> {
    let policy = Policy::with_timeout(
        Arc::clone(host) as Arc<dyn kchess_core_base::host::Host>,
        Arc::clone(host) as Arc<dyn kchess_core_store::usage::Meter>,
        http_client(),
        CancellationToken::new(),
        Duration::from_secs(5),
    );
    let client = LichessClient::with_base(base, Arc::clone(&policy));
    Arc::new(Lichess::new(
        client,
        capabilities_for(host),
        store,
        tokens,
        Arc::clone(host) as Arc<dyn kchess_core_base::host::Host>,
    ))
}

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
        if seen.query("until").is_none() {
            Reply::Text(
                200,
                "application/x-ndjson",
                ndjson(&page_of("Newer", 1000, 10_000_000)),
            )
        } else {
            Reply::Text(
                200,
                "application/x-ndjson",
                ndjson(&page_of("Older", 5, 9_000_000)),
            )
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let tokens = MemoryTokens::with(&[("Alice", "lip_alice")]);
    let lichess = service(&fixture.base, &host, Arc::clone(&store), tokens);

    lichess.sync_games(Some("Alice")).await.unwrap();

    let pages = fixture.to("/api/games/user/Alice");
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0].query("ongoing").as_deref(), Some("true"));
    assert_eq!(pages[0].query("max").as_deref(), Some("1000"));
    assert_eq!(pages[1].query("until").as_deref(), Some("9999001"));
    assert!(
        pages
            .iter()
            .all(|seen| seen.header("authorization") == Some("Bearer lip_alice"))
    );
    assert_eq!(store.games.lock().unwrap().len(), 1005);
    assert!(store.cursors.lock().unwrap().contains_key("alice"));
}

#[tokio::test]
async fn data_cleared_while_the_play_times_are_read_stops_the_sync() {
    let slot: Arc<OnceLock<Arc<Lichess>>> = Arc::new(OnceLock::new());
    let for_fixture = Arc::clone(&slot);
    let fixture = serve(move |seen| match seen.path() {
        "/api/users" => {
            if let Some(lichess) = for_fixture.get() {
                lichess.cancel_account_syncs(&["Alice".to_string()]);
            }
            Reply::Json(
                200,
                json!([{ "username": "Alice", "playTime": { "total": 10 } }]).to_string(),
            )
        }
        "/api/games/user/Alice" => Reply::Text(
            200,
            "application/x-ndjson",
            ndjson(&page_of("Game", 1, 7_000_000)),
        ),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let lichess = service(
        &fixture.base,
        &host,
        Arc::clone(&store),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    );
    let _ = slot.set(Arc::clone(&lichess));
    let outcome = lichess.sync_games(Some("Alice")).await;
    assert_eq!(outcome.unwrap_err().message, "Sync was cancelled.");
    assert!(store.games.lock().unwrap().is_empty());
    assert!(store.cursors.lock().unwrap().is_empty());
}

async fn interrupted_sync(interrupt: fn(&Lichess)) -> (Arc<MemoryStore>, Result<(), String>) {
    let slot: Arc<OnceLock<Arc<Lichess>>> = Arc::new(OnceLock::new());
    let for_fixture = Arc::clone(&slot);
    let fixture = serve(move |seen| {
        if seen.path() == "/api/games/user/Alice" {
            if let Some(lichess) = for_fixture.get() {
                interrupt(lichess);
            }
            Reply::Text(
                200,
                "application/x-ndjson",
                ndjson(&page_of("Game", 1, 7_000_000)),
            )
        } else {
            Reply::Json(404, "{}".into())
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let lichess = service(
        &fixture.base,
        &host,
        Arc::clone(&store),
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
    let (store, outcome) =
        interrupted_sync(|lichess| lichess.invalidate_login(&["Alice".to_string()])).await;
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
    let lichess = service(
        &fixture.base,
        &host,
        Arc::clone(&store),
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
    let lichess = service(
        &fixture.base,
        &host,
        Arc::clone(&store),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    );

    let error = lichess.sync_games(Some("Alice")).await.unwrap_err();
    assert_eq!(error.kind, Some(kchess_contracts::ErrorKind::Unavailable));
    assert!(store.cursors.lock().unwrap().is_empty());
    assert!(store.games.lock().unwrap().is_empty());
}

fn library(count: usize, together: i64) -> Vec<Value> {
    (0..count)
        .map(|i| {
            let created = 50_000_000 - i as i64 / together;
            game_json(&format!("Game{i:04}"), created, "Alice", "Bob")
        })
        .collect()
}

fn cut_after(games: &[Value], whole: usize) -> Reply {
    let body = ndjson(games);
    let head = fixtures::sized_head(
        200,
        &[("Content-Type", "application/x-ndjson")],
        body.len() + 1,
    );
    let received: usize = body.split_inclusive('\n').take(whole).map(str::len).sum();
    let half_a_record = received + usize::from(whole < games.len()) * 20;
    Reply::Script(vec![
        Step::Send(head.into_bytes()),
        Step::Send(body.as_bytes()[..half_a_record].to_vec()),
        Step::Close,
    ])
}

fn exported(seen: &fixtures::Request, library: &[Value]) -> Vec<Value> {
    let until: i64 = seen
        .query("until")
        .map_or(i64::MAX, |until| until.parse().unwrap());
    let max: usize = seen.query("max").unwrap().parse().unwrap();
    library
        .iter()
        .filter(|game| game["createdAt"].as_i64().unwrap() < until)
        .take(max)
        .cloned()
        .collect()
}

async fn synced_over_a_dropping_link(
    library: Vec<Value>,
    mut whole_games: impl FnMut(usize) -> Option<usize> + Send + 'static,
    login_works: bool,
) -> (
    Arc<MemoryStore>,
    Vec<fixtures::Request>,
    Result<(), CoreError>,
) {
    let mut asked = 0;
    let fixture = serve(move |seen| {
        if seen.path() != "/api/games/user/Alice" {
            return Reply::Json(404, "{}".into());
        }
        if !login_works && seen.header("authorization").is_some() {
            return Reply::Json(401, r#"{"error":"No such token"}"#.into());
        }
        asked += 1;
        let games = exported(seen, &library);
        match whole_games(asked) {
            Some(whole) => cut_after(&games, whole),
            None => Reply::Text(200, "application/x-ndjson", ndjson(&games)),
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let lichess = service(
        &fixture.base,
        &host,
        Arc::clone(&store),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    );
    let outcome = lichess.sync_games(Some("Alice")).await;
    (store, fixture.to("/api/games/user/Alice"), outcome)
}

fn synced_ids(store: &MemoryStore) -> std::collections::BTreeSet<String> {
    let games = store.games.lock().unwrap();
    games.iter().map(|game| game.id.clone()).collect()
}

#[tokio::test]
async fn a_sync_goes_on_from_the_games_received_before_the_connection_dropped() {
    let (store, asked, outcome) =
        synced_over_a_dropping_link(library(1200, 1), |asked| (asked <= 2).then_some(300), true)
            .await;
    outcome.unwrap();
    let bounds: Vec<Option<String>> = asked.iter().map(|seen| seen.query("until")).collect();
    assert_eq!(
        bounds,
        [None, Some("49999702".into()), Some("49999403".into())]
    );
    assert_eq!(synced_ids(&store).len(), 1200);
    assert!(store.cursors.lock().unwrap().contains_key("alice"));
}

#[tokio::test]
async fn games_created_in_the_millisecond_of_the_drop_are_not_lost() {
    let (store, _, outcome) =
        synced_over_a_dropping_link(library(20, 4), |asked| (asked == 1).then_some(6), true).await;
    outcome.unwrap();
    assert_eq!(synced_ids(&store).len(), 20);
}

#[tokio::test]
async fn a_link_that_brings_no_more_games_ends_the_sync_before_its_cursor_moves() {
    let (store, asked, outcome) = synced_over_a_dropping_link(
        library(50, 1),
        |asked| Some(if asked == 1 { 10 } else { 0 }),
        true,
    )
    .await;
    assert_eq!(
        outcome.unwrap_err().kind,
        Some(kchess_contracts::ErrorKind::Offline)
    );
    assert_eq!(asked.len(), 5);
    assert_eq!(synced_ids(&store).len(), 10);
    assert!(store.cursors.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_sync_that_received_nothing_is_not_asked_again() {
    let (store, asked, outcome) =
        synced_over_a_dropping_link(library(50, 1), |_| Some(0), true).await;
    assert!(outcome.is_err());
    assert_eq!(asked.len(), 1);
    assert!(store.cursors.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_sync_goes_on_when_a_page_falls_silent() {
    let mut asked = 0;
    let fixture = serve(move |seen| {
        if seen.path() != "/api/games/user/Alice" {
            return Reply::Json(404, "{}".into());
        }
        asked += 1;
        let games = exported(seen, &library(50, 1));
        match cut_after(&games, 10) {
            Reply::Script(mut steps) if asked == 1 => {
                steps.pop();
                steps.push(Step::Stall);
                Reply::Script(steps)
            }
            _ => Reply::Text(200, "application/x-ndjson", ndjson(&games)),
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let lichess = fixtures::lichess_service_with_idle(
        &fixture.base,
        &host,
        Arc::clone(&store) as _,
        MemoryTokens::with(&[("Alice", "lip_alice")]),
        Duration::from_millis(300),
    );
    lichess.sync_games(Some("Alice")).await.unwrap();
    assert_eq!(synced_ids(&store).len(), 50);
    assert!(store.cursors.lock().unwrap().contains_key("alice"));
}

#[tokio::test]
async fn a_rate_limit_after_a_drop_ends_the_sync() {
    let mut asked = 0;
    let fixture = serve(move |seen| {
        if seen.path() != "/api/games/user/Alice" {
            return Reply::Json(404, "{}".into());
        }
        asked += 1;
        if asked == 1 {
            cut_after(&exported(seen, &library(50, 1)), 10)
        } else {
            Reply::Json(429, "{}".into())
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let lichess = service(
        &fixture.base,
        &host,
        Arc::clone(&store),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    );
    let error = lichess.sync_games(Some("Alice")).await.unwrap_err();
    assert_eq!(error.kind, Some(kchess_contracts::ErrorKind::RateLimited));
    assert_eq!(fixture.to("/api/games/user/Alice").len(), 2);
    assert_eq!(synced_ids(&store).len(), 10);
    assert!(store.cursors.lock().unwrap().is_empty());
}

#[tokio::test]
async fn public_games_kept_from_a_dropped_page_leave_the_cursor_alone() {
    let (store, _, outcome) =
        synced_over_a_dropping_link(library(50, 1), |asked| (asked == 1).then_some(10), false)
            .await;
    outcome.unwrap();
    assert_eq!(synced_ids(&store).len(), 50);
    assert!(store.cursors.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_logout_while_a_dropped_sync_waits_to_go_on_stops_it() {
    let fixture = serve(move |seen| {
        if seen.path() != "/api/games/user/Alice" {
            return Reply::Json(404, "{}".into());
        }
        cut_after(&exported(seen, &library(50, 1)), 10)
    })
    .await;
    let host = Arc::new(Recording::default());
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let lichess = service(
        &fixture.base,
        &host,
        Arc::clone(&store),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    );
    let logout = async {
        while store.games.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        lichess.invalidate_login(&["Alice".to_string()]);
    };
    let (outcome, ()) = tokio::join!(lichess.sync_games(Some("Alice")), logout);
    assert_eq!(outcome.unwrap_err().message, "Sync was cancelled.");
    assert_eq!(fixture.to("/api/games/user/Alice").len(), 1);
    assert!(store.cursors.lock().unwrap().is_empty());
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
    let lichess = service(
        &fixture.base,
        &host,
        Arc::clone(&store),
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
