use std::net::TcpStream;

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::showcase::{
    Showcase, showcase_account, showcase_games, showcase_history, showcase_public,
};
use super::{Handle, ndjson, ndjson_lines, not_found, reply};

pub(super) fn public_players(
    request: &Request,
    session: Option<&Handle>,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    if request.method == "GET"
        && request.header("accept") == Some("application/x-chess-pgn")
        && let Some(name) = request.path().strip_prefix("/api/games/user/")
    {
        return Some(if name.eq_ignore_ascii_case(SCOUTED) {
            kchess_testkit::respond(
                out,
                200,
                "application/x-chess-pgn",
                SCOUTED_GAMES.as_bytes(),
            )
        } else {
            not_found(out)
        });
    }
    if request.method == "GET"
        && request.path().starts_with("/api/games/user/")
        && session.is_none()
    {
        return Some(ndjson(out));
    }
    if request.path() == "/explorer/lichess" {
        let crazyhouse = request
            .query_string()
            .split('&')
            .any(|pair| pair == "variant=crazyhouse");
        let rated_1600_after_d4 = request.query("fen").is_some_and(|fen| {
            fen.replace("%2F", "/")
                .starts_with("rnbqkbnr/pppppppp/8/8/3P4/")
        }) && request.query("ratings").as_deref() == Some("1600");
        let uci = if crazyhouse {
            "P@e3"
        } else if rated_1600_after_d4 {
            "d7d5"
        } else {
            "e2e4"
        };
        return Some(reply(
            out,
            &json!({
                "white": 70, "draws": 10, "black": 20,
                "moves": [{ "uci": uci, "white": 70, "draws": 10, "black": 20 }],
                "topGames": [], "recentGames": [],
            }),
        ));
    }
    if request.path() == "/api/player/autocomplete" {
        return Some(reply(
            out,
            &json!({ "result": [
                { "id": "magnuscarlsen", "name": "MagnusCarlsen", "title": "GM", "online": true },
                { "id": "magicmike", "name": "MagicMike" },
                { "id": "magnolia_77", "name": "Magnolia_77" },
            ] }),
        ));
    }
    None
}

pub(super) fn public_rankings(
    stand: &super::Stand,
    request: &Request,
    session: Option<&Handle>,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    if request.path() == "/api/users/status" {
        let asked = request.query("ids").unwrap_or_default().replace("%2C", ",");
        let rows: Vec<Value> = asked
            .split(',')
            .filter(|name| !name.is_empty())
            .map(|name| {
                json!({
                    "id": name.to_lowercase(), "name": name,
                    "online": false, "playing": false,
                })
            })
            .collect();
        return Some(reply(out, &json!(rows)));
    }
    if (request.method.as_str(), request.path()) == ("GET", "/api/bot/online") {
        return Some(ndjson_lines(
            out,
            &[
                json!({ "id": "maia1", "username": "maia1", "title": "BOT",
                        "perfs": { "blitz": { "rating": 1342 }, "rapid": { "rating": 1560 },
                                   "classical": { "rating": 1693 } } }),
                json!({ "id": "e2ebot", "username": "E2eBot", "title": "BOT",
                        "perfs": { "rapid": { "rating": 2100 } } }),
            ],
        ));
    }
    if let Some(perf) = request.path().strip_prefix("/api/player/top/100/") {
        let user = |username: &str, title: Option<&str>, rating: u32, progress: i32| {
            json!({
                "username": username,
                "title": title,
                "perfs": { perf: { "rating": rating, "progress": progress } },
            })
        };
        return Some(reply(
            out,
            &json!({ "users": [
                user("FirstGm", Some("GM"), 3004, 3),
                user("Untitled", None, 2974, 16),
                user("SomeIm", Some("IM"), 2916, -8),
                user("SecondGm", Some("GM"), 2908, 0),
            ] }),
        ));
    }
    if let Some(reply_to) = showcase_public(stand, request.path()) {
        return Some(match reply_to {
            Showcase::Profile(name) => reply(out, &showcase_account(&name)),
            Showcase::History => reply(out, &showcase_history()),
            Showcase::Games(name) => {
                let mut games = showcase_games(&name);
                if let Some(session) = &session {
                    games.extend(session.lock().synced.clone());
                }
                ndjson_lines(out, &games)
            }
        });
    }
    None
}

pub const SCOUTED: &str = "Scouted_Player";
pub const SCOUTED_GAMES: &str = "[Event \"Rated blitz game\"]\n[Date \"2026.11.02\"]\n\
     [White \"Scouted_Player\"]\n[Black \"Rival\"]\n[Result \"1-0\"]\n\
     [UTCDate \"2026.11.02\"]\n[UTCTime \"18:00:00\"]\n\
     [WhiteElo \"2210\"]\n[BlackElo \"2190\"]\n[TimeControl \"180+2\"]\n\n\
     1. e4 { [%eval 0.3] [%clk 0:03:00] } 1... c5 { [%eval 0.3] [%clk 0:03:00] } \
     2. Nf3 { [%eval 0.2] [%clk 0:02:55] } 1-0\n\n\n\
     [Event \"Rated blitz game\"]\n[Date \"2026.11.03\"]\n[White \"Rival\"]\n\
     [Black \"Scouted_Player\"]\n[Result \"0-1\"]\n[UTCDate \"2026.11.03\"]\n\
     [UTCTime \"18:00:00\"]\n[TimeControl \"180+2\"]\n\n\
     1. d4 { [%clk 0:03:00] } 1... Nf6 { [%clk 0:02:58] } 0-1\n\n\n";
