use std::net::TcpStream;

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::{Handle, Stand, ndjson_lines, reply};

const AUTO_QUEEN_ALWAYS: u8 = 3;
const COORDINATES_OUTSIDE: u8 = 2;

pub(super) fn public_accounts(
    stand: &Stand,
    request: &Request,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    if (request.method.as_str(), request.path()) == ("POST", "/api/token/test") {
        let sessions = kchess_host::lock(&stand.sessions);
        let answer: serde_json::Map<String, Value> = request
            .body
            .split(',')
            .map(|token| {
                let known = token
                    .strip_prefix("lip_e2e_")
                    .and_then(|code| sessions.get(code))
                    .map(|_| json!({ "scopes": stand.every_scope, "expires": null }))
                    .unwrap_or(Value::Null);
                (token.to_string(), known)
            })
            .collect();
        drop(sessions);
        return Some(reply(out, &Value::Object(answer)));
    }
    if (request.method.as_str(), request.path()) == ("GET", "/api/version") {
        return Some(reply(
            out,
            &json!({ "server": { "date": "2026-11-30T16:36:04Z", "commit": "090c812efcf2" } }),
        ));
    }
    if let Some(name) = request
        .path()
        .strip_prefix("/api/user/")
        .and_then(|rest| rest.strip_suffix("/activity"))
    {
        return Some(reply(out, &activity(name)));
    }
    if request.method == "POST" && request.path() == "/api/users" {
        let played = kchess_host::lock(&stand.played);
        let users: Vec<Value> = request
            .body
            .split(',')
            .map(|name| {
                let mut user = account(name.trim());
                user["playTime"]["total"] = json!(
                    360_000
                        + played
                            .get(&name.trim().to_lowercase())
                            .copied()
                            .unwrap_or(0)
                );
                user
            })
            .collect();
        return Some(reply(out, &json!(users)));
    }
    None
}

pub(super) fn own_account(
    request: &Request,
    session: &Handle,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    Some(match (request.method.as_str(), path) {
        ("GET", p) if p.ends_with("/chat") => reply(out, &json!([])),
        ("GET", p) if p.starts_with("/api/crosstable/") => {
            reply(out, &json!({ "users": {}, "nbGames": 0 }))
        }
        ("GET", p) if p.starts_with("/api/games/user/") => {
            let synced = session.lock().synced.clone();
            ndjson_lines(out, &synced)
        }
        ("GET", "/api/external-engine") => reply(out, &json!([])),
        ("GET", "/api/account/kid") => {
            let kid = session.lock().kid;
            reply(out, &json!({ "kid": kid }))
        }
        ("POST", "/api/account/kid") => {
            let mut session = session.lock();
            session.kid = request.query("v").as_deref() == Some("true");
            session
                .writes
                .push(format!("POST /api/account/kid?{}", request.query_string()));
            reply(out, &json!({ "ok": true }))
        }
        ("GET", "/api/account/preferences") => reply(
            out,
            &json!({ "prefs": {
                "pieceSet": "merida", "theme": "blue",
                "autoQueen": AUTO_QUEEN_ALWAYS, "coords": COORDINATES_OUTSIDE,
                "premove": true, "destination": true, "highlight": true
            }, "language": "en-GB" }),
        ),
        _ => return None,
    })
}

pub(super) fn account(username: &str) -> Value {
    json!({
        "id": username.to_lowercase(),
        "username": username,
        "createdAt": 1_600_000_000_000u64,
        "seenAt": 1_600_000_000_000u64,
        "perfs": { "rapid": { "games": 80, "rating": 1720, "rd": 60, "prog": 4 } },
        "count": { "all": 80, "rated": 80, "win": 40, "loss": 30, "draw": 10 },
        "playTime": { "total": 360_000, "tv": 0 }
    })
}

fn activity(name: &str) -> Value {
    const DAY: u64 = 86_400_000;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    let today = now - now % DAY;
    let seed = name.bytes().map(u64::from).sum::<u64>();
    let shift = seed % 3;
    let base = 1800 + (seed % 7) * 110;
    let day = |ago: u64, body: Value| {
        let start = today - (ago + shift) * DAY;
        let mut day = json!({ "interval": { "start": start, "end": start + DAY } });
        if let (Some(day), Some(body)) = (day.as_object_mut(), body.as_object()) {
            day.extend(body.clone());
        }
        day
    };
    let (win, loss) = (1 + seed % 6, seed % 4);
    let moved = (win as i64 - loss as i64) * 6;
    json!([
        day(
            0,
            json!({
                "games": { "blitz": { "win": win, "loss": loss, "draw": seed % 2,
                                      "rp": { "before": base, "after": base as i64 + moved } } },
                "puzzles": { "score": { "win": 4 + seed % 9, "loss": 1 + seed % 5, "draw": 0,
                                        "rp": { "before": base + 300, "after": base as i64 + 300 - 7 } } },
            })
        ),
        day(
            1,
            json!({
                "tournaments": { "nb": 1, "best": [{ "tournament": { "id": "t", "name": "Hourly Blitz Arena" },
                                                     "nbGames": 6 + seed % 5, "rank": 2 + seed % 30,
                                                     "rankPercent": 1 + seed % 20 }] },
            })
        ),
        day(
            2 + seed % 2,
            json!({
                "follows": { "out": { "ids": ["Fiona"] } },
                "games": { "rapid": { "win": 1, "loss": 0, "draw": 0,
                                      "rp": { "before": base - 90, "after": base - 82 } } },
            })
        ),
        day(
            9,
            json!({
                "studies": [{ "name": "Caro-Kann ideas" }],
                "storm": { "runs": 3, "score": 20 + seed % 30 },
            })
        ),
        day(
            40,
            json!({
                "games": { "bullet": { "win": 0, "loss": 3, "draw": 0,
                                       "rp": { "before": base + 40, "after": base + 4 } } },
            })
        ),
    ])
}
