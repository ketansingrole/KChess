use crate::fixtures;
use crate::support::alice_service;

use fixtures::{Reply, serve};
use kchess_contracts::types::{PuzzleSolveRequest, PuzzleSolveRequestFields};
use kchess_core_lichess::lichess::accounts::Reply as Outcome;
use kchess_core_lichess::lichess::puzzles::puzzle_solve;

#[tokio::test]
async fn reports_a_solved_puzzle_as_json_and_returns_the_rating_change() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            "{\"rounds\":[{\"id\":\"p0001\",\"ratingDiff\":12}]}".into(),
        )
    })
    .await;
    let lichess = alice_service(&fixture.base);
    let request = PuzzleSolveRequest::new(PuzzleSolveRequestFields {
        account: "Alice".into(),
        angle: "mateIn2".into(),
        id: "p0001".into(),
        win: true,
        rated: true,
    })
    .unwrap();
    let Outcome::Done(result) = puzzle_solve(&lichess, &request).await.unwrap() else {
        panic!("the login is connected");
    };
    assert_eq!(result.rating_diff, Some(Some(12)));
    let sent = &fixture.requests()[0];
    assert_eq!(sent.method, "POST");
    assert_eq!(sent.path(), "/api/puzzle/batch/mateIn2");
    assert_eq!(sent.header("authorization"), Some("Bearer lip_alice"));
    let body: serde_json::Value = serde_json::from_str(&sent.body).unwrap();
    assert_eq!(
        body,
        serde_json::json!({ "solutions": [{ "id": "p0001", "win": true, "rated": true }] })
    );
}
