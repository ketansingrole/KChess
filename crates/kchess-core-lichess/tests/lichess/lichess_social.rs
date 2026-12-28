use std::sync::Arc;

use crate::fixtures;
use crate::support::alice_service;

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, lichess_service, serve};
use kchess_core_lichess::lichess::accounts::{Lichess, Reply as Outcome};
use serde_json::json;

fn following(base: &str, store: &Arc<MemoryStore>) -> Arc<Lichess> {
    lichess_service(
        base,
        &Arc::new(Recording::default()),
        store.clone(),
        MemoryTokens::with(&[]),
    )
}

#[tokio::test]
async fn the_kept_timeline_asks_lichess_nothing_and_names_only_who_is_followed_now() {
    let fixture = serve(|seen| {
        let start = if seen.path().contains("/Bob/") {
            2000
        } else {
            1000
        };
        Reply::Json(
            200,
            json!([{ "interval": { "start": start }, "storm": { "runs": 2, "score": 30 } }])
                .to_string(),
        )
    })
    .await;
    let store = MemoryStore::with_accounts(&[("Alice", true), ("Carol", false), ("Bob", false)]);
    let asked = following(&fixture.base, &store);
    assert_eq!(asked.cached_timeline().await.unwrap(), []);
    assert_eq!(fixture.requests().len(), 0);
    let fresh = asked.timeline().await.unwrap();
    assert_eq!(fixture.requests().len(), 2);

    let next_launch = following(&fixture.base, &store);
    let kept = next_launch.cached_timeline().await.unwrap();
    assert_eq!(kept, fresh);
    let players: Vec<&str> = kept.iter().map(|entry| entry.player.as_str()).collect();
    assert_eq!(players, ["Bob", "Carol"]);

    store
        .accounts
        .lock()
        .unwrap()
        .retain(|row| row.username != "Bob");
    let kept = next_launch.cached_timeline().await.unwrap();
    assert!(kept.iter().all(|entry| entry.player == "Carol"));
    assert_eq!(kept.len(), 1);
    assert_eq!(fixture.requests().len(), 2);
}

#[tokio::test]
async fn imported_games_read_from_their_pgn() {
    const IMPORTS: &str = "[Event \"Casual game\"]\n[Site \"https://lichess.org\"]\n\
        [Date \"1858.11.02\"]\n[White \"Paul Morphy\"]\n[Black \"Duke Karl / Count Isouard\"]\n\
        [Result \"1-0\"]\n\n1. e4 e5 2. Nf3 d6 3. d4 Bg4 1-0\n\n\n\
        [Event \"?\"]\n[Date \"????.??.??\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. d4 *\n\n\n\
        [White \"C\"]\n[Black \"D\"]\n[Result \"*\"]\n[FEN \"\"]\n\n*\n\n\n\
        [White \"E\"]\n[Black \"F\"]\n[Result \"*\"]\n[SetUp \"1\"]\n\
        [FEN \"8/8/8/8/8/8/1k6/R3K3 w - - 0 1\"]\n\n*\n\n\n";
    let fixture = serve(|_| Reply::Text(200, "application/x-chess-pgn", IMPORTS.into())).await;
    let lichess = alice_service(&fixture.base);
    let Outcome::Done(games) = lichess.imported_games("Alice").await.unwrap() else {
        panic!("the login is connected");
    };
    type Read<'a> = (&'a str, &'a str, &'a str, Option<&'a str>, Option<&'a str>);
    let read: Vec<Read> = games
        .iter()
        .map(|game| {
            (
                game.white.as_str(),
                game.black.as_str(),
                game.result.as_str(),
                game.event.as_deref(),
                game.date.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            (
                "Paul Morphy",
                "Duke Karl / Count Isouard",
                "1-0",
                Some("Casual game"),
                Some("1858.11.02")
            ),
            ("A", "B", "*", None, None),
            ("E", "F", "*", None, None),
        ]
    );
    assert!(games[0].pgn.contains("3. d4 Bg4"));
    let sent = &fixture.requests()[0];
    assert_eq!(
        (sent.method.as_str(), sent.target.as_str()),
        ("GET", "/api/games/export/imports")
    );
    assert_eq!(sent.header("accept"), Some("application/x-chess-pgn"));
    assert_eq!(sent.header("authorization"), Some("Bearer lip_alice"));
}
