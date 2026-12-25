use crate::fixtures;

use std::sync::Arc;
use std::time::Duration;

use fixtures::{
    Fixture, MemoryStore, MemoryTokens, Recording, Reply, Request, lichess_service, serve,
};
use kchess_contracts::types::{
    PuzzleDraw, PuzzleRequest, PuzzleRequestFields, PuzzleSolveRequest, PuzzleSolveRequestFields,
    PuzzleSolveResult,
};
use kchess_core_lichess::lichess::accounts::{Lichess, Reply as Outcome};
use kchess_core_lichess::lichess::puzzles::{puzzle_next, puzzle_solve};
use kchess_domain::color::Color;
use kchess_domain::training::puzzle::PuzzleDifficulty;
use serde_json::{Value, json};
use tokio::sync::watch;

fn service(base: &str) -> Arc<kchess_core_lichess::lichess::accounts::Lichess> {
    lichess_service(
        base,
        &Arc::new(Recording::default()),
        MemoryStore::with_accounts(&[("Alice", true)]),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    )
}

#[tokio::test]
async fn reports_a_solved_puzzle_as_json_and_returns_the_rating_change() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            "{\"rounds\":[{\"id\":\"p0001\",\"ratingDiff\":12}]}".into(),
        )
    })
    .await;
    let lichess = service(&fixture.base);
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

const DRAWN_RATING: f64 = 1500.0;
const SOLVED_RATING: f64 = 1512.0;

fn batch(prefix: &str, turn: &str) -> Value {
    let puzzles: Vec<Value> = (0..10)
        .map(|index| {
            json!({ "game": { "id": "abcdefgh" }, "puzzle": {
                "id": format!("{prefix}{index}"),
                "fen": format!("6k1/5ppp/8/8/8/8/5PPP/R5K1 {turn} - - 0 1"),
                "lastMove": "a2a1", "solution": ["a1a8"], "rating": 1500, "themes": [],
            } })
        })
        .collect();
    json!({ "puzzles": puzzles, "glicko": { "rating": DRAWN_RATING, "deviation": 60 } })
}

fn solved_with(mut next: Value, id: &Value) -> Value {
    next["rounds"] = json!([{ "id": id, "ratingDiff": 12 }]);
    if next["glicko"].is_object() {
        next["glicko"]["rating"] = json!(SOLVED_RATING);
    }
    next
}

fn solved_id(request: &Request) -> Value {
    let body: Value = serde_json::from_str(&request.body).unwrap();
    body["solutions"][0]["id"].clone()
}

fn answered(asked: &mut usize, request: &Request) -> Reply {
    *asked += 1;
    let next = batch(&format!("n{asked:03}"), "w");
    let answer = match request.method.as_str() {
        "GET" => next,
        _ if request.query("nb").is_some() => solved_with(next, &solved_id(request)),
        _ => solved_with(json!({ "puzzles": [] }), &solved_id(request)),
    };
    Reply::Json(200, answer.to_string())
}

async fn lichess_answers() -> Fixture {
    let mut asked = 0;
    serve(move |request| answered(&mut asked, request)).await
}

async fn lichess_answers_results_with(
    answer: impl Fn(&Value) -> Reply + Send + 'static,
) -> Fixture {
    let mut asked = 0;
    serve(move |request| match request.method.as_str() {
        "POST" => answer(&solved_id(request)),
        _ => answered(&mut asked, request),
    })
    .await
}

fn mixed() -> PuzzleRequestFields {
    PuzzleRequestFields {
        account: "Alice".into(),
        angle: "mix".into(),
        difficulty: PuzzleDifficulty::Harder,
        color: None,
    }
}

async fn draw(lichess: &Lichess, request: PuzzleRequestFields) -> PuzzleDraw {
    let request = PuzzleRequest::new(request).unwrap();
    let Outcome::Done(draw) = puzzle_next(lichess, &request).await.unwrap() else {
        panic!("the login is connected");
    };
    draw
}

async fn drawn_id(lichess: &Lichess, request: PuzzleRequestFields) -> String {
    draw(lichess, request).await.puzzle.unwrap().id
}

fn solution(id: &str) -> PuzzleSolveRequest {
    PuzzleSolveRequest::new(PuzzleSolveRequestFields {
        account: "Alice".into(),
        angle: "mix".into(),
        id: id.into(),
        win: true,
        rated: true,
    })
    .unwrap()
}

async fn solve(lichess: &Lichess, id: &str) -> PuzzleSolveResult {
    let Outcome::Done(result) = puzzle_solve(lichess, &solution(id)).await.unwrap() else {
        panic!("the login is connected");
    };
    result
}

fn methods(fixture: &Fixture) -> Vec<String> {
    fixture
        .requests()
        .into_iter()
        .map(|request| request.method)
        .collect()
}

#[tokio::test]
async fn a_result_brings_the_next_puzzle_and_the_rating_after_it() {
    let fixture = lichess_answers().await;
    let lichess = service(&fixture.base);
    let request = PuzzleRequestFields {
        color: Some(Color::White),
        ..mixed()
    };
    let mut id = drawn_id(&lichess, request.clone()).await;
    let mut seen = vec![id.clone()];
    for _ in 0..3 {
        assert_eq!(solve(&lichess, &id).await.rating_diff, Some(Some(12)));
        let next = draw(&lichess, request.clone()).await;
        assert_eq!(next.glicko.unwrap().rating, Some(SOLVED_RATING));
        id = next.puzzle.unwrap().id;
        assert!(!seen.contains(&id), "{id} came back");
        seen.push(id.clone());
    }
    assert_eq!(methods(&fixture), ["GET", "POST", "POST", "POST"]);
    let sent = &fixture.requests()[1];
    assert_eq!(sent.path(), "/api/puzzle/batch/mix");
    assert_eq!(sent.query("nb").as_deref(), Some("10"));
    assert_eq!(sent.query("difficulty").as_deref(), Some("harder"));
    assert_eq!(sent.query("color").as_deref(), Some("white"));
}

#[tokio::test]
async fn a_batch_kept_from_a_result_is_drawn_from_once() {
    let fixture = lichess_answers().await;
    let lichess = service(&fixture.base);
    let id = drawn_id(&lichess, mixed()).await;
    solve(&lichess, &id).await;
    let (first, second) = tokio::join!(drawn_id(&lichess, mixed()), drawn_id(&lichess, mixed()));
    assert_ne!(first, second);
    assert_eq!(methods(&fixture), ["GET", "POST", "GET"]);
}

#[tokio::test]
async fn a_kept_batch_shows_a_puzzle_not_drawn_recently() {
    let fixture = lichess_answers_results_with(|id| {
        Reply::Json(200, solved_with(batch("n001", "w"), id).to_string())
    })
    .await;
    let lichess = service(&fixture.base);
    let id = drawn_id(&lichess, mixed()).await;
    assert_eq!(id, "n0010");
    solve(&lichess, &id).await;
    assert_eq!(drawn_id(&lichess, mixed()).await, "n0011");
    assert_eq!(methods(&fixture), ["GET", "POST"]);
}

#[tokio::test]
async fn a_result_whose_next_puzzles_are_unusable_counts_and_the_next_one_is_asked_for() {
    let unreadable =
        json!({ "puzzles": [{ "puzzle": { "id": "bad01" } }], "glicko": { "rating": 1 } });
    let without_a_rating = json!({ "puzzles": batch("n900", "w")["puzzles"] });
    for next in [
        json!({}),
        json!({ "puzzles": [], "glicko": { "rating": 1 } }),
        json!({ "puzzles": "soon", "glicko": 7 }),
        json!({ "puzzles": [7], "glicko": { "rating": 1 } }),
        unreadable,
        without_a_rating,
    ] {
        let answer = next.clone();
        let fixture = lichess_answers_results_with(move |id| {
            Reply::Json(200, solved_with(answer.clone(), id).to_string())
        })
        .await;
        let lichess = service(&fixture.base);
        let id = drawn_id(&lichess, mixed()).await;
        let result = solve(&lichess, &id).await;
        assert_eq!(result.rating_diff, Some(Some(12)), "{next}");
        let drawn = draw(&lichess, mixed()).await;
        assert_eq!(drawn.puzzle.unwrap().id, "n0020", "{next}");
        assert_eq!(methods(&fixture), ["GET", "POST", "GET"], "{next}");
    }
}

#[tokio::test]
async fn a_kept_puzzle_of_the_other_colour_is_not_shown() {
    let fixture = lichess_answers_results_with(|id| {
        Reply::Json(200, solved_with(batch("n900", "b"), id).to_string())
    })
    .await;
    let lichess = service(&fixture.base);
    let white = PuzzleRequestFields {
        color: Some(Color::White),
        ..mixed()
    };
    let id = drawn_id(&lichess, white.clone()).await;
    solve(&lichess, &id).await;
    assert_eq!(drawn_id(&lichess, white).await, "n0020");
    assert_eq!(methods(&fixture), ["GET", "POST", "GET"]);
}

#[tokio::test]
async fn a_failed_result_keeps_nothing_for_the_next_draw() {
    let fixture = lichess_answers_results_with(|id| {
        Reply::Json(400, solved_with(batch("n900", "w"), id).to_string())
    })
    .await;
    let lichess = service(&fixture.base);
    let id = drawn_id(&lichess, mixed()).await;
    assert!(puzzle_solve(&lichess, &solution(&id)).await.is_err());
    assert_eq!(drawn_id(&lichess, mixed()).await, "n0020");
    assert_eq!(methods(&fixture), ["GET", "POST", "GET"]);
}

#[tokio::test]
async fn another_choice_of_puzzles_drops_the_kept_batch() {
    let easier = PuzzleRequestFields {
        difficulty: PuzzleDifficulty::Easier,
        ..mixed()
    };
    let forks = PuzzleRequestFields {
        angle: "fork".into(),
        ..mixed()
    };
    let white = PuzzleRequestFields {
        color: Some(Color::White),
        ..mixed()
    };
    for other in [easier, forks, white] {
        let fixture = lichess_answers().await;
        let lichess = service(&fixture.base);
        let id = drawn_id(&lichess, mixed()).await;
        solve(&lichess, &id).await;
        drawn_id(&lichess, other).await;
        drawn_id(&lichess, mixed()).await;
        assert_eq!(methods(&fixture), ["GET", "POST", "GET", "GET"]);
    }
}

#[tokio::test]
async fn a_result_of_a_puzzle_not_drawn_last_drops_the_kept_batch_and_asks_for_none() {
    let fixture = lichess_answers().await;
    let lichess = service(&fixture.base);
    let one_window = drawn_id(&lichess, mixed()).await;
    let other_window = drawn_id(&lichess, mixed()).await;
    solve(&lichess, &other_window).await;
    solve(&lichess, &one_window).await;
    let sent = &fixture.requests()[3];
    assert_eq!((sent.method.as_str(), sent.query_string()), ("POST", ""));
    drawn_id(&lichess, mixed()).await;
    assert_eq!(methods(&fixture), ["GET", "GET", "POST", "POST", "GET"]);
}

#[tokio::test]
async fn a_draw_asked_for_before_the_result_is_answered_leaves_nothing_kept() {
    let (open, gate) = watch::channel(false);
    let mut asked = 0;
    let fixture = serve(move |request| {
        let reply = answered(&mut asked, request);
        match request.method.as_str() {
            "POST" => Reply::Gated(gate.clone(), Box::new(reply)),
            _ => reply,
        }
    })
    .await;
    let lichess = service(&fixture.base);
    let id = drawn_id(&lichess, mixed()).await;
    let (_, second, ()) = tokio::join!(solve(&lichess, &id), drawn_id(&lichess, mixed()), async {
        fixture.requested("/api/puzzle/batch/mix", 2).await;
        open.send(true).unwrap();
    });
    let third = drawn_id(&lichess, mixed()).await;
    assert_ne!(second, third);
    assert_eq!(methods(&fixture), ["GET", "POST", "GET", "GET"]);
}

#[tokio::test]
async fn a_logout_or_a_reset_drops_the_kept_batch() {
    for sign_out in [
        (|lichess| lichess.invalidate_login(&["Alice".to_string()])) as fn(&Lichess),
        |lichess| lichess.cancel_account_syncs(&["alice".to_string()]),
        Lichess::reset,
    ] {
        let fixture = lichess_answers().await;
        let lichess = service(&fixture.base);
        let id = drawn_id(&lichess, mixed()).await;
        solve(&lichess, &id).await;
        sign_out(&lichess);
        drawn_id(&lichess, mixed()).await;
        assert_eq!(methods(&fixture), ["GET", "POST", "GET"]);
    }
}

#[tokio::test]
async fn a_kept_batch_needs_the_login() {
    let fixture = lichess_answers().await;
    let tokens = MemoryTokens::with(&[("Alice", "lip_alice")]);
    let lichess = lichess_service(
        &fixture.base,
        &Arc::new(Recording::default()),
        MemoryStore::with_accounts(&[("Alice", true)]),
        tokens.clone(),
    );
    let id = drawn_id(&lichess, mixed()).await;
    solve(&lichess, &id).await;
    tokens.tokens.lock().unwrap().clear();
    let request = PuzzleRequest::new(mixed()).unwrap();
    assert!(matches!(
        puzzle_next(&lichess, &request).await.unwrap(),
        Outcome::NeedsReconnect
    ));
}

#[tokio::test]
async fn a_kept_batch_is_dropped_after_two_minutes() {
    for (waited, sent) in [(119, 2), (121, 3)] {
        let fixture = lichess_answers().await;
        let lichess = service(&fixture.base);
        let id = drawn_id(&lichess, mixed()).await;
        solve(&lichess, &id).await;
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(waited)).await;
        tokio::time::resume();
        drawn_id(&lichess, mixed()).await;
        assert_eq!(fixture.requests().len(), sent, "after {waited} seconds");
    }
}
