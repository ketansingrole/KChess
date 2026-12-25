use std::net::TcpStream;
use std::sync::atomic::Ordering;

use kchess_testkit::Request;
use serde_json::json;

use super::account::account;
use super::showcase::showcase_games;
use super::{Handle, ndjson_lines, now_ms, pgn, reply};

pub(super) fn public_games(
    stand: &super::Stand,
    request: &Request,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    if (request.method.as_str(), request.path()) == ("POST", "/api/games/export/_ids")
        && let Some(game) = showcase_games(SHOWCASE_PLAYER)
            .into_iter()
            .find(|game| game["id"].as_str() == Some(request.body.trim()))
    {
        return Some(pgn(out, game["pgn"].as_str().unwrap_or_default()));
    }
    if (request.method.as_str(), request.path()) == ("POST", "/api/games/export/_ids")
        && request.body.trim() == LINKED_GAME
    {
        return Some(pgn(out, LINKED_PGN));
    }
    if (request.method.as_str(), request.path()) == ("GET", "/api/puzzle/next")
        && request
            .query_string()
            .contains(&format!("angle={TRAINED_THEME}"))
    {
        let drawn = stand.puzzles_drawn.fetch_add(1, Ordering::Relaxed);
        return Some(reply(
            out,
            &json!({
                "game": { "id": LINKED_GAME },
                "puzzle": {
                    "id": format!("KcTr{drawn}"),
                    "fen": "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
                    "lastMove": "g8f6",
                    "solution": ["h5f7"],
                    "rating": 1100,
                    "themes": [TRAINED_THEME],
                },
            }),
        ));
    }
    None
}

pub const RIVAL: &str = "Rival";

pub(super) fn social_public(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
    if request.method != "GET" {
        return None;
    }
    if request
        .path()
        .eq_ignore_ascii_case(&format!("/api/user/{RIVAL}"))
    {
        return Some(reply(out, &account(RIVAL)));
    }
    if request.path() == "/api/player" {
        let user = |name: &str, perf: &str, rating: u32| {
            json!({ "username": name, "id": name.to_lowercase(),
                    "perfs": { perf: { "rating": rating, "progress": 0 } } })
        };
        return Some(reply(
            out,
            &json!({
                "bullet": [user("BulletKing", "bullet", 3200), user("FastHands", "bullet", 3100)],
                "blitz": [user("BlitzQueen", "blitz", 3050)],
            }),
        ));
    }
    None
}

pub(super) fn social_signed(
    session: &Handle,
    request: &Request,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    let username = session.lock().username.clone();
    match request.method.as_str() {
        "GET" if path.starts_with("/api/puzzle/dashboard/") => Some(reply(
            out,
            &json!({ "days": 30, "global": { "nb": 12, "firstWins": 7, "performance": 1600 },
                     "themes": { TRAINED_THEME: { "theme": "Mate in 1", "results": {
                         "nb": 6, "firstWins": 2, "replayWins": 1, "performance": 1400 } } } }),
        )),
        "GET" if path == "/api/games/export/bookmarks" => {
            Some(ndjson_lines(out, &showcase_games(&username)[..2]))
        }
        "GET" if path == "/api/games/export/imports" => Some(pgn(
            out,
            "[Event \"Club Championship\"]\n[Date \"2026.10.02\"]\n[White \"Ann\"]\n\
             [Black \"Bo\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0\n\n",
        )),
        _ => {
            path.strip_prefix("/api/user/")
                .and_then(|rest| rest.strip_suffix("/note"))?;
            if request.method == "POST" {
                let text = request
                    .body
                    .strip_prefix("text=")
                    .unwrap_or_default()
                    .replace('+', " ");
                let mut session = session.lock();
                session.writes.push(format!("POST {path} {}", request.body));
                session
                    .notes
                    .insert(0, json!({ "text": text, "date": now_ms() }));
                return Some(reply(out, &json!({ "ok": true })));
            }
            let notes = session.lock().notes.clone();
            Some(reply(out, &json!(notes)))
        }
    }
}

pub const LINKED_GAME: &str = "kchessE2";

pub const TRAINED_THEME: &str = "mateIn1";
const SHOWCASE_PLAYER: &str = "Showcase";
const LINKED_PGN: &str = "[Event \"Rated rapid game\"]\n[Site \"https://lichess.org/kchessE2\"]\n\
[White \"alice\"]\n[Black \"Tester\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 1-0\n";
