use crate::fixtures::{Reply, form_field, serve};
use crate::signed_in::{self, ALICE_LOGIN};
use kchess_core_store::store::games;
use serde_json::{Value, json};

fn bulk() -> Value {
    json!({
        "id": "rd6H425E",
        "games": [{ "id": "efC9e9X2", "white": "alice", "black": "bob" }],
        "variant": "standard", "rated": false,
        "pairAt": 1_793_058_153_917_i64, "startClocksAt": null,
        "scheduledAt": 1_793_058_153_917_i64, "pairedAt": 1_793_058_153_937_i64,
        "clock": { "limit": 300, "increment": 2 },
    })
}

const GAME_PGN: &str = "[Event \"Bulk\"]\n[White \"alice\"]\n[Black \"bob\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0\n";

fn pairing(white: &str, black: &str) -> Value {
    json!({
        "pairs": [{ "white": white, "black": black }],
        "clock": { "limit": 300, "increment": 2 },
        "rated": false, "variant": "standard",
        "pairAt": 1_793_058_153_917_i64,
        "rules": ["noAbort", "noRematch"],
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bulk_pairing_carries_every_players_login_and_its_games_come_back() {
    let fixture = serve(|seen| match (seen.method.as_str(), seen.path()) {
        ("GET", "/api/stream/event") => Reply::Hang,
        ("POST", "/api/bulk-pairing") => Reply::Json(200, bulk().to_string()),
        ("GET", "/api/bulk-pairing") => Reply::Json(200, json!({ "bulks": [bulk()] }).to_string()),
        ("GET", "/api/bulk-pairing/rd6H425E") => Reply::Json(200, bulk().to_string()),
        ("GET", "/api/bulk-pairing/rd6H425E/games") => {
            Reply::Text(200, "application/x-chess-pgn", GAME_PGN.into())
        }
        _ => Reply::Json(200, json!({ "ok": true }).to_string()),
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    core.database_for_tests()
        .write(|c| games::save_login(c.db, "Bob", "lip_bob"))
        .unwrap();

    let created = core
        .call(
            "createBulkPairing",
            vec![json!("Alice"), pairing("alice", "bob")],
        )
        .await
        .unwrap();
    assert_eq!(created["id"], json!("rd6H425E"));
    let sent = &fixture.to("/api/bulk-pairing")[0];
    assert_eq!(sent.header("Authorization"), Some(ALICE_LOGIN));
    let field = |name: &str| form_field(&sent.body, name);
    assert_eq!(field("players").as_deref(), Some("lip_alice:lip_bob"));
    assert_eq!(field("clock.limit").as_deref(), Some("300"));
    assert_eq!(field("clock.increment").as_deref(), Some("2"));
    assert_eq!(field("pairAt").as_deref(), Some("1793058153917"));
    assert_eq!(field("rules").as_deref(), Some("noAbort,noRematch"));
    assert_eq!(field("variant").as_deref(), Some("standard"));

    let listed = core
        .call("bulkPairings", vec![json!("Alice")])
        .await
        .unwrap();
    assert_eq!(listed[0]["games"][0]["black"], json!("bob"));
    assert_eq!(listed[0]["clock"]["limit"], json!(300));
    let shown = core
        .call("bulkPairing", vec![json!("Alice"), json!("rd6H425E")])
        .await
        .unwrap();
    assert_eq!(shown["games"][0]["white"], json!("alice"));
    assert_eq!(
        fixture.to("/api/bulk-pairing/rd6H425E")[0].header("Authorization"),
        Some(ALICE_LOGIN)
    );

    let saved = core
        .call(
            "bulkPairingGames",
            vec![json!("Alice"), json!("rd6H425E"), json!("Club night")],
        )
        .await
        .unwrap();
    assert_eq!(saved["database"]["name"], json!("Club night"));
    assert_eq!(saved["database"]["games"], json!(1));

    core.call(
        "startGameClocks",
        vec![json!("efC9e9X2"), json!("Alice"), json!("Bob")],
    )
    .await
    .unwrap();
    let start = &fixture.to("/api/challenge/efC9e9X2/start-clocks")[0];
    assert_eq!(start.query("token1").as_deref(), Some("lip_alice"));
    assert_eq!(start.query("token2").as_deref(), Some("lip_bob"));
    let logs = profile.host.logs.lock().unwrap().join("\n");
    assert!(!logs.contains("lip_bob"), "{logs}");
}
