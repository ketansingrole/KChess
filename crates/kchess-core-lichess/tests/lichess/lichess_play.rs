use crate::fixtures;

use std::sync::Arc;

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, lichess_service, serve};
use kchess_contracts::Variant;
use kchess_contracts::types::{ChallengeColor, GameLinks, OnlineOptions};
use kchess_core_lichess::lichess::accounts::{Lichess, Reply as Outcome};
use serde_json::json;

fn service(base: &str, tokens: Arc<MemoryTokens>) -> Arc<Lichess> {
    lichess_service(
        base,
        &Arc::new(Recording::default()),
        MemoryStore::with_accounts(&[("Alice", true)]),
        tokens,
    )
}

fn options() -> OnlineOptions {
    OnlineOptions {
        minutes: 10,
        increment: 5,
        days: None,
        variant: Some(Variant::Chess960),
        fen: None,
        color: ChallengeColor::White,
        rated: true,
        target: None,
        account: Some("Alice".into()),
        ai_level: None,
    }
}

#[tokio::test]
async fn a_game_link_is_made_and_withdrawn_as_the_account() {
    let fixture = serve(|seen| match seen.path() {
        "/api/challenge/open" => Reply::Json(
            200,
            json!({
                "id": "Bm9vM8bj", "url": "https://lichess.org/Bm9vM8bj", "status": "created",
                "challenger": null, "destUser": null,
                "urlWhite": "https://lichess.org/Bm9vM8bj?color=white",
                "urlBlack": "https://lichess.org/Bm9vM8bj?color=black",
            })
            .to_string(),
        ),
        "/api/challenge/Gone0000/cancel" => {
            Reply::Json(404, json!({ "error": "Not found" }).to_string())
        }
        _ => Reply::Json(200, json!({ "ok": true }).to_string()),
    })
    .await;
    let lichess = service(&fixture.base, MemoryTokens::with(&[("Alice", "lip_alice")]));
    let made = lichess.create_game_link("Alice", &options()).await.unwrap();
    assert_eq!(
        made,
        Outcome::Done(GameLinks {
            id: "Bm9vM8bj".into(),
            url: "https://lichess.org/Bm9vM8bj".into(),
            url_white: "https://lichess.org/Bm9vM8bj?color=white".into(),
            url_black: "https://lichess.org/Bm9vM8bj?color=black".into(),
        })
    );
    let asked = fixture.to("/api/challenge/open");
    assert_eq!(asked[0].method, "POST");
    assert_eq!(asked[0].header("Authorization"), Some("Bearer lip_alice"));
    assert_eq!(
        asked[0].body,
        "clock.limit=600&clock.increment=5&rated=true&variant=chess960"
    );
    let by_post = OnlineOptions {
        days: Some(3),
        variant: None,
        rated: false,
        ..options()
    };
    lichess.create_game_link("Alice", &by_post).await.unwrap();
    assert_eq!(
        fixture.to("/api/challenge/open")[1].body,
        "days=3&rated=false"
    );

    let withdrawn = lichess.cancel_game_link("Alice", "Bm9vM8bj").await.unwrap();
    assert_eq!(withdrawn, Outcome::Done(true));
    let cancel = fixture.to("/api/challenge/Bm9vM8bj/cancel");
    assert_eq!(cancel[0].method, "POST");
    assert_eq!(cancel[0].header("Authorization"), Some("Bearer lip_alice"));
    let gone = lichess.cancel_game_link("Alice", "Gone0000").await.unwrap();
    assert_eq!(gone, Outcome::Done(false));
}
