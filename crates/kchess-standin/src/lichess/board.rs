use std::net::TcpStream;
use std::time::Instant;

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::account::account;
use super::bench::line_game_next;
use super::tournaments::ARENA;
use super::{GAME, Handle, OPPONENT, START_FEN, Session, reply, stream};

const BLACK_REPLIES: [(&str, &str); 3] = [("e2e4", "e7e5"), ("g1f3", "b8c6"), ("f1c4", "g8f6")];

pub(super) fn own_games(
    request: &Request,
    session: &Handle,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    let stream_path = format!("/api/board/game/stream/{GAME}");
    let path = request.path();
    Some(match (request.method.as_str(), path) {
        ("GET", "/api/account") => {
            let username = session.lock().username.clone();
            reply(out, &account(&username))
        }
        ("GET", "/api/account/playing") => playing(session, out),
        ("GET", "/api/stream/event") => event_stream(session, out),
        ("GET", p) if p == stream_path => board_stream(session, out),
        ("POST", p) if p == format!("/api/tournament/{ARENA}/join") => {
            let mut session = session.lock();
            session.writes.push(format!("POST {p} {}", request.body));
            reply(out, &json!({ "ok": true }))
        }
        ("POST", p) if p.starts_with("/api/board/game/") => {
            write_game(session, p);
            reply(out, &json!({ "ok": true }))
        }
        ("GET", "/api/challenge") => reply(out, &json!({ "in": [], "out": [] })),
        _ => return None,
    })
}

fn game_under_way(session: &Handle) -> Vec<Value> {
    let session = session.lock();
    (session.game && session.finished.is_none())
        .then(summary)
        .into_iter()
        .collect()
}

fn playing(session: &Handle, out: &mut TcpStream) -> std::io::Result<()> {
    reply(out, &json!({ "nowPlaying": game_under_way(session) }))
}

fn event_stream(session: &Handle, out: &mut TcpStream) -> std::io::Result<()> {
    let started = game_under_way(session)
        .into_iter()
        .map(|game| json!({ "type": "gameStart", "game": game }))
        .collect();
    stream(out, started, || true, |_| None)
}

fn board_stream(session: &Handle, out: &mut TcpStream) -> std::io::Result<()> {
    let (first, mut seen, autoplay) = {
        let session = session.lock();
        (full(&session), session.version, session.autoplay)
    };
    if let Some(line) = autoplay {
        let since = Instant::now();
        return stream(
            out,
            vec![first],
            || true,
            move |sent| line_game_next(line, sent, since),
        );
    }
    stream(
        out,
        vec![first],
        || true,
        move |_| {
            let session = session.lock();
            (session.version != seen).then(|| {
                seen = session.version;
                state(&session)
            })
        },
    )
}

fn write_game(session: &Handle, path: &str) {
    let mut session = session.lock();
    session.writes.push(format!("POST {path}"));
    let action = path.trim_start_matches("/api/board/game/");
    let action = action.split_once('/').map_or("", |(_, action)| action);
    match action.split('/').collect::<Vec<_>>().as_slice() {
        ["move", uci] => {
            session.moves.push((*uci).to_string());
            if let Some((_, reply)) = BLACK_REPLIES.iter().find(|(played, _)| played == uci) {
                session.moves.push((*reply).to_string());
            }
        }
        ["resign"] => {
            session.finished = Some("resign");
            session.winner = Some("black");
        }
        ["abort"] => session.finished = Some("aborted"),
        ["draw", "yes"] if session.draw_offered => {
            session.draw_offered = false;
            session.finished = Some("draw");
        }
        ["draw", "no" | "false"] => session.draw_offered = false,
        _ => {}
    }
    session.changed();
}

fn summary() -> Value {
    json!({
        "gameId": GAME,
        "fullId": format!("{GAME}abcd"),
        "color": "white",
        "fen": START_FEN,
        "hasMoved": false,
        "isMyTurn": true,
        "lastMove": "",
        "opponent": { "id": OPPONENT.to_lowercase(), "username": OPPONENT, "rating": 1700 },
        "perf": "rapid",
        "rated": false,
        "secondsLeft": 600,
        "source": "lobby",
        "speed": "rapid",
        "variant": { "key": "standard" },
        "compat": { "bot": false, "board": true }
    })
}

fn full(session: &Session) -> Value {
    json!({
        "type": "gameFull",
        "id": GAME,
        "rated": false,
        "variant": { "key": "standard" },
        "clock": { "initial": 600_000, "increment": 5_000 },
        "speed": "rapid",
        "perf": { "name": "Rapid" },
        "createdAt": 1_600_000_000_000u64,
        "white": { "id": session.username.to_lowercase(), "name": session.username, "rating": 1720 },
        "black": { "id": OPPONENT.to_lowercase(), "name": OPPONENT, "rating": 1700 },
        "initialFen": "startpos",
        "state": state(session)
    })
}

fn state(session: &Session) -> Value {
    let mut state = json!({
        "type": "gameState",
        "moves": session.moves.join(" "),
        "wtime": 600_000,
        "btime": 600_000,
        "winc": 5_000,
        "binc": 5_000,
        "status": session.finished.unwrap_or("started"),
        "bdraw": session.draw_offered,
    });
    if let Some(winner) = session.winner {
        state["winner"] = json!(winner);
    }
    state
}
