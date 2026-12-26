use crate::fixtures;
use crate::support::signed_out_service;

use std::sync::Arc;

use fixtures::{Recording, Reply, Request, serve};
use kchess_core_lichess::lichess::watch::tv_channel_games;
use serde_json::{Value, json};

fn line(value: Value) -> String {
    format!("{value}\n")
}

#[tokio::test]
async fn a_tv_channels_games_show_where_their_moves_have_reached() {
    let fixture = serve(|seen: &Request| match seen.path() {
        "/api/tv/rapid" => Reply::Text(
            200,
            "application/x-ndjson",
            [
                json!({
                    "id": "uMfNoaRi", "variant": "standard", "speed": "rapid",
                    "status": "started", "moves": "e4 c5",
                    "players": {
                        "white": { "user": { "name": "Heisenberg01", "title": "FM" }, "rating": 3205 },
                        "black": { "user": { "name": "Bandonio" }, "rating": 2938 },
                    },
                }),
                json!({ "id": "noMoves1", "status": "started" }),
            ]
            .map(line)
            .concat(),
        ),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let games = tv_channel_games(&signed_out_service(&fixture.base, &host), "rapid")
        .await
        .unwrap();
    let asked = &fixture.to("/api/tv/rapid")[0];
    assert_eq!(asked.method, "GET");
    assert_eq!(
        asked.query_string(),
        "nb=10&moves=true&tags=false&clocks=false&opening=false"
    );
    assert_eq!(asked.header("accept"), Some("application/x-ndjson"));
    assert_eq!(games.len(), 2);
    assert_eq!(games[0].id, "uMfNoaRi");
    assert_eq!(games[0].white.name, "Heisenberg01");
    assert_eq!(games[0].white.title.as_deref(), Some("FM"));
    assert_eq!(games[0].black.rating, Some(2938.0));
    assert_eq!(
        games[0].fen.as_deref(),
        Some("rnbqkbnr/pp1ppppp/8/2p5/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1")
    );
    assert_eq!(games[0].last_move.as_deref(), Some("c7c5"));
    assert!(!games[0].finished);
    assert_eq!(
        games[1].fen.as_deref(),
        Some("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
    );
}
