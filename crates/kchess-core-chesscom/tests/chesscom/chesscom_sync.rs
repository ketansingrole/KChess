use kchess_core_testkit::store::game_page;
use serde_json::{Value, json};

use crate::fixtures::{Reply, Request, serve};
use crate::support::{Profile, profile};

const PAST: &str = "2020/01";

fn this_month() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        / 86_400;
    let (year, month, _) = kchess_domain::calendar::civil_from_days(days).unwrap();
    format!("{year:04}/{month:02}")
}

fn game(number: u64, white: &str, black: &str, white_result: &str, black_result: &str) -> Value {
    json!({
        "url": format!("https://www.chess.com/game/live/{number}"),
        "pgn": format!("[White \"{white}\"]\n[Black \"{black}\"]\n[UTCDate \"2020.01.0{}\"]\n[UTCTime \"10:00:00\"]\n\n1. e4 e5 2. Nf3 Nc6 *", number % 9 + 1),
        "time_control": "600",
        "time_class": "rapid",
        "end_time": 1_578_000_000 + number as i64,
        "rated": true,
        "rules": "chess",
        "white": { "username": white, "rating": 1500, "result": white_result },
        "black": { "username": black, "rating": 1480, "result": black_result },
    })
}

fn month_body(games: &[Value]) -> String {
    json!({ "games": games }).to_string()
}

impl Profile {
    async fn games(&self, account: &str) -> Vec<Value> {
        let account = account.to_string();
        let page = self
            .database
            .read_async(move |c| {
                game_page(c, &json!({ "account": account, "offset": 0, "limit": 100 }))
            })
            .await
            .unwrap();
        page["games"].as_array().cloned().unwrap_or_default()
    }
}

fn archives(base_month: &str) -> String {
    json!({ "archives": [
        format!("https://api.chess.com/pub/player/alice/games/{PAST}"),
        format!("https://api.chess.com/pub/player/alice/games/{base_month}"),
    ]})
    .to_string()
}

fn profile_body() -> String {
    json!({ "username": "alice", "url": "https://www.chess.com/member/Alice" }).to_string()
}

#[tokio::test]
async fn a_player_is_synced_and_a_second_sync_asks_only_for_this_month_if_changed() {
    let now = this_month();
    let month_path = format!("/pub/player/alice/games/{now}");
    let past_path = format!("/pub/player/alice/games/{PAST}");
    let (month, past) = (month_path.clone(), past_path.clone());
    let fixture = serve(move |seen: &Request| match seen.path() {
        "/pub/player/alice" => Reply::Json(200, profile_body()),
        "/pub/player/alice/games/archives" => Reply::Json(200, archives(&this_month())),
        path if path == past => Reply::WithHeaders(
            200,
            vec![("ETag", "\"past\"".into())],
            month_body(&[
                game(1, "Alice", "bob", "win", "resigned"),
                game(2, "carol", "alice", "agreed", "agreed"),
                json!({ "url": "https://www.chess.com/game/live/3", "rules": "bughouse",
                        "pgn": "1. e4 *", "white": {"username": "alice"}, "black": {"username": "x"} }),
            ]),
        ),
        path if path == month => {
            if seen.header("If-None-Match") == Some("\"now\"") {
                Reply::Text(304, "application/json", String::new())
            } else {
                Reply::WithHeaders(
                    200,
                    vec![("ETag", "\"now\"".into())],
                    month_body(&[game(4, "dave", "Alice", "checkmated", "win")]),
                )
            }
        }
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let profile = profile(&fixture);
    let accounts = profile.chesscom.add("ALICE").await.expect("added");
    assert_eq!(accounts[0].username, "Alice", "{accounts:?}");
    assert!(accounts[0].last_synced_at.is_some(), "{accounts:?}");
    let games = profile.games("Alice@chess.com").await;
    let ids: Vec<&str> = games.iter().map(|g| g["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), 3, "bughouse is not kept: {ids:?}");
    assert!(ids.contains(&"cc-l1") && ids.contains(&"cc-l2") && ids.contains(&"cc-l4"));
    let won = games.iter().find(|g| g["id"] == "cc-l4").unwrap();
    assert_eq!(won["color"], "black");
    assert_eq!(won["winner"], "black");
    assert_eq!(won["speed"], "rapid");

    profile.chesscom.sync(None).await.expect("second sync");
    assert_eq!(
        fixture.to(&past_path).len(),
        1,
        "an ended month is read once"
    );
    let month_requests = fixture.to(&month_path);
    assert_eq!(month_requests.len(), 2);
    assert_eq!(month_requests[1].header("If-None-Match"), Some("\"now\""));
    assert_eq!(profile.games("Alice@chess.com").await.len(), 3);
    assert!(fixture.requests().iter().all(|seen| {
        seen.header("User-Agent")
            .is_some_and(|agent| agent.starts_with("KChess"))
    }));
}
