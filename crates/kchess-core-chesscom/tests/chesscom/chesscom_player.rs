use kchess_contracts::types::{ChesscomPlayer, ChesscomRating, ChesscomSpeed};
use kchess_core_store::store::chesscom;
use serde_json::json;

use crate::fixtures::{Reply, Request, serve};
use crate::support::profile;

fn profile_body() -> String {
    json!({
        "username": "alice",
        "url": "https://www.chess.com/member/Alice",
        "title": "IM",
        "name": " Alice Example ",
        "joined": 1_300_000_000,
        "last_online": 1_700_000_000,
        "status": "premium",
    })
    .to_string()
}

fn stats_body() -> String {
    json!({
        "chess_blitz": {
            "last": { "rating": 2410, "date": 1_699_000_000, "rd": 45 },
            "best": { "rating": 2502, "date": 1_650_000_000, "game": "https://www.chess.com/game/live/1" },
            "record": { "win": 300, "loss": 200, "draw": 50 },
        },
        "chess_daily": {
            "last": { "rating": 1900, "date": 1_690_000_000, "rd": 120 },
            "record": { "win": 4, "loss": 1, "draw": 0, "time_per_move": 3000, "timeout_percent": 0 },
        },
        "chess_rapid": { "record": { "win": 1, "loss": 0, "draw": 0 } },
        "tactics": { "highest": { "rating": 2800, "date": 1_600_000_000 } },
        "fide": 2350,
    })
    .to_string()
}

#[tokio::test]
async fn a_player_is_read_with_each_speeds_rating_best_and_record() {
    let fixture = serve(|seen: &Request| match seen.path() {
        "/pub/player/alice" => Reply::Json(200, profile_body()),
        "/pub/player/alice/stats" => Reply::Json(200, stats_body()),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let profile = profile(&fixture);
    let player = profile.chesscom.profile("ALICE").await.expect("the player");
    assert_eq!(
        player,
        ChesscomPlayer {
            username: "Alice".into(),
            title: Some("IM".into()),
            name: Some("Alice Example".into()),
            joined_at: Some(1_300_000_000_000),
            seen_at: Some(1_700_000_000_000),
            ratings: vec![
                ChesscomRating {
                    speed: ChesscomSpeed::Blitz,
                    rating: 2410,
                    deviation: Some(45),
                    rated_at: Some(1_699_000_000_000),
                    best: Some(2502),
                    best_at: Some(1_650_000_000_000),
                    win: 300,
                    draw: 50,
                    loss: 200,
                },
                ChesscomRating {
                    speed: ChesscomSpeed::Daily,
                    rating: 1900,
                    deviation: Some(120),
                    rated_at: Some(1_690_000_000_000),
                    best: None,
                    best_at: None,
                    win: 4,
                    draw: 0,
                    loss: 1,
                },
            ],
        }
    );
    assert_eq!(player.ratings[0].games(), 550);
    let paths: Vec<String> = fixture
        .requests()
        .iter()
        .map(|request| request.path().to_string())
        .collect();
    assert_eq!(paths, ["/pub/player/alice", "/pub/player/alice/stats"]);
    let accounts = profile
        .database
        .read_async(|c| chesscom::accounts(c.db))
        .await
        .unwrap();
    assert!(accounts.is_empty());
}
