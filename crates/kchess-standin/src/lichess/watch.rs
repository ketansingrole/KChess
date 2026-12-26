use std::net::TcpStream;

use kchess_testkit::Request;
use serde_json::json;

use super::account::account;
use super::bench::{BENCH_USERNAME, tv_line};
use super::{ndjson_lines, pgn, reply, stream};

const TV_RAPID: &str = "kcTvRap1";
const TV_ATOMIC: &str = "kcTvAto1";
const TV_BLITZ: &str = "kcTvBlz1";
const TV_BULLET: &str = "kcTvBul1";
const TV_CLASSICAL: &str = "kcTvCls1";
const TV_FEATURED: &str = "kcTvFea1";

const STREAMER: &str = "Stella";
const SIMUL_HOST: &str = "Simone";
const SIMUL_GAME: &str = "kcSimul1";

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const AFTER_E4_C5: &str = "rnbqkbnr/pp1ppppp/8/2p5/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2";
const AFTER_E4_D5_EXD5_QXD5_NC3: &str =
    "rnb1kbnr/ppp1pppp/8/3q4/8/2N5/PPPP1PPP/R1BQKBNR b KQkq - 1 3";
const AFTER_E4_E5_NF3_NC6_BC4_BC5: &str =
    "r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4";

pub(super) fn watching(
    stand: &super::Stand,
    out: &mut TcpStream,
    request: &Request,
) -> Option<std::io::Result<()>> {
    let path = request.path();
    let method = request.method.as_str();
    if method == "GET" && path.eq_ignore_ascii_case(&format!("/api/user/{BENCH_USERNAME}")) {
        return Some(reply(out, &account(BENCH_USERNAME)));
    }
    if method == "GET"
        && path == format!("/api/game/{TV_FEATURED}/chat")
        && kchess_host::lock(&stand.tv_line).is_some()
    {
        return Some(reply(out, &json!({ "lines": [] })));
    }
    if (method, path) == ("GET", "/api/streamer/live") {
        return Some(reply(
            out,
            &json!([{
                "name": STREAMER, "id": STREAMER.to_lowercase(), "title": "IM",
                "stream": { "service": "twitch", "status": "Blitz with viewers", "lang": "en" },
                "streamer": { "name": STREAMER, "headline": "Daily blitz" },
            }]),
        ));
    }
    if (method, path) == ("GET", "/api/simul") {
        let simul = |id: &str, host: &str, running: bool| {
            json!({
                "id": id, "name": host, "fullName": format!("{host} simul"),
                "host": { "name": host, "id": host.to_lowercase(), "rating": 2210,
                          "gameId": running.then_some(SIMUL_GAME) },
                "variants": [{ "key": "standard", "name": "Standard" }],
                "isCreated": !running, "isRunning": running, "isFinished": false,
                "nbApplicants": if running { 0 } else { 4 },
                "nbPairings": if running { 12 } else { 0 },
            })
        };
        return Some(reply(
            out,
            &json!({
                "pending": [],
                "created": [simul("kcSimWt1", "Walter", false)],
                "started": [simul("kcSimRn1", SIMUL_HOST, true)],
                "finished": [],
            }),
        ));
    }
    if method == "POST" && path.starts_with("/api/stream/games") {
        if path.ends_with("/add") {
            return Some(reply(out, &json!({ "ok": true })));
        }
        return Some(stream(out, Vec::new(), || true, |_| None));
    }
    if (method, path) == ("POST", "/api/games/export/_ids") {
        return Some(pgn(out, ""));
    }
    None
}

pub(super) fn tv(
    stand: &super::Stand,
    out: &mut TcpStream,
    request: &Request,
) -> Option<std::io::Result<()>> {
    let games = [
        ("rapid", TV_RAPID, "standard", AFTER_E4_C5, "e4 c5"),
        ("atomic", TV_ATOMIC, "atomic", START, ""),
        ("featured", TV_FEATURED, "standard", AFTER_E4_C5, "e4 c5"),
        (
            "blitz",
            TV_BLITZ,
            "standard",
            AFTER_E4_D5_EXD5_QXD5_NC3,
            "e4 d5",
        ),
        (
            "bullet",
            TV_BULLET,
            "standard",
            AFTER_E4_E5_NF3_NC6_BC4_BC5,
            "e4 e5 Nf3",
        ),
        ("classical", TV_CLASSICAL, "standard", AFTER_E4_C5, ""),
    ];
    let players = json!([
        { "color": "white", "user": { "name": "A" }, "rating": 2000, "seconds": 600 },
        { "color": "black", "user": { "name": "B" }, "rating": 2000, "seconds": 600 },
    ]);
    let path = request.path();
    let channel = if path == "/api/tv/feed" {
        Some("featured")
    } else {
        path.strip_prefix("/api/tv/")
            .and_then(|rest| rest.strip_suffix("/feed"))
            .filter(|channel| *channel != "featured")
    };
    if request.method == "GET"
        && let Some(channel) = channel
    {
        if let Some(line) = *kchess_host::lock(&stand.tv_line) {
            let id = games
                .iter()
                .find(|game| game.0 == channel)
                .map_or(TV_FEATURED, |game| game.1);
            return Some(tv_line(out, id, players, line));
        }
        let (_, id, _, fen, _) = games.iter().find(|game| game.0 == channel)?;
        let featured = json!({
            "t": "featured",
            "d": { "id": id, "orientation": "white", "players": players, "fen": fen },
        });
        return Some(stream(out, vec![featured], || true, |_| None));
    }
    if (request.method.as_str(), path) == ("POST", "/api/games/export/_ids") {
        let (_, id, variant, _, moves) = games.iter().find(|game| request.body.trim() == game.1)?;
        if *id == TV_CLASSICAL {
            return Some(kchess_testkit::json(
                out,
                500,
                &json!({ "error": "Internal server error" }),
            ));
        }
        let game = json!({
            "id": id, "variant": variant, "speed": "rapid", "rated": true,
            "status": "started", "moves": moves,
            "clock": { "initial": 600, "increment": 0 },
            "players": {
                "white": { "user": { "name": "A" }, "rating": 2000 },
                "black": { "user": { "name": "B" }, "rating": 2000 },
            },
        });
        return Some(ndjson_lines(out, &[game]));
    }
    None
}
