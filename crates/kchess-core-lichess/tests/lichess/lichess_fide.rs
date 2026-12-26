use crate::fixtures;
use crate::support::alice_service;

use fixtures::{Reply, serve};
use kchess_contracts::types::FidePlayer;
use serde_json::json;

fn arjun() -> serde_json::Value {
    json!({
        "id": 35009192, "name": "Erigaisi Arjun", "federation": "IND", "year": 2003,
        "title": "GM", "standard": 2746, "rapid": 2740, "blitz": 2766, "gender": "M",
        "photo": { "small": "https://image.lichess.org/s.webp", "medium": "https://image.lichess.org/m.webp" }
    })
}

#[tokio::test]
async fn a_fide_search_asks_by_name_and_reads_each_player() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            json!([
                arjun(),
                { "id": 35009060, "name": "Erigaisi Keerthana", "federation": "IND", "year": 2002, "gender": "F" },
                { "name": "No id" },
            ])
            .to_string(),
        )
    })
    .await;
    let lichess = alice_service(&fixture.base);

    assert!(
        lichess
            .search_fide_players(" er ")
            .await
            .unwrap()
            .is_empty()
    );
    assert!(fixture.requests().is_empty());

    let found = lichess
        .search_fide_players(" Erigaisi Arjun ")
        .await
        .unwrap();
    let seen = &fixture.requests()[0];
    assert_eq!(
        (seen.method.as_str(), seen.target.as_str()),
        ("GET", "/api/fide/player?q=Erigaisi+Arjun")
    );
    assert_eq!(seen.header("authorization"), None);
    assert_eq!(
        found,
        [
            FidePlayer {
                id: 35009192,
                name: "Erigaisi Arjun".into(),
                title: Some("GM".into()),
                federation: "IND".into(),
                year: Some(2003),
                inactive: false,
                standard: Some(2746),
                rapid: Some(2740),
                blitz: Some(2766),
            },
            FidePlayer {
                id: 35009060,
                name: "Erigaisi Keerthana".into(),
                federation: "IND".into(),
                year: Some(2002),
                ..FidePlayer::default()
            },
        ]
    );
}
