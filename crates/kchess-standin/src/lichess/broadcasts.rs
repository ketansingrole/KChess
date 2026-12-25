use std::net::TcpStream;

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::{not_found, now_ms, reply};

pub(super) fn public_broadcasts(
    request: &Request,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    match (request.method.as_str(), request.path()) {
        ("GET", "/api/broadcast/top") => return Some(reply(out, &broadcast_listing())),
        ("GET", "/display") => {
            let cover: &[u8] = match request.query("path").as_deref() {
                Some("light.png") => include_bytes!("../../../../apps/gpui/build/icon-light.png"),
                Some("dark.png") => include_bytes!("../../../../apps/gpui/build/icon-dark.png"),
                _ => return Some(not_found(out)),
            };
            return Some(kchess_testkit::respond(out, 200, "image/png", cover));
        }
        _ => {}
    }
    None
}

fn broadcast_listing() -> Value {
    let now = now_ms() as i64;
    let hour = 3_600_000;
    let entry = |tour: &str, name: &str, cover: Option<&str>, round: Value| {
        let image = cover.map(|cover| {
            format!(
                "https://image.lichess.org/display?fmt=png&h=400&op=thumbnail&path={cover}&w=800"
            )
        });
        json!({
            "tour": {
                "id": tour,
                "name": name,
                "image": image,
                "info": { "players": "Carlsen, Nakamura, Firouzja, Caruana" },
            },
            "round": round,
        })
    };
    let round = |id: &str, name: &str, state: Value| {
        let mut round = json!({ "id": id, "name": name });
        if let (Some(round), Some(state)) = (round.as_object_mut(), state.as_object()) {
            round.extend(state.clone());
        }
        round
    };
    let past: Vec<Value> = [
        "Spring Blitz",
        "City Championship",
        "Women's Open",
        "Club Rapid",
    ]
    .iter()
    .enumerate()
    .map(|(index, name)| {
        entry(
            &format!("kcPast{index:02}"),
            name,
            (index % 2 == 0).then_some(if index % 4 == 0 {
                "dark.png"
            } else {
                "light.png"
            }),
            round(
                &format!("kcPastR{index}"),
                "Round 9",
                json!({ "finished": true, "finishedAt": now - (index as i64 + 1) * 24 * hour }),
            ),
        )
    })
    .collect();
    json!({
        "active": [
            entry("kcTour01", "KChess Open", Some("light.png"),
                round("kcRound2", "Round 2", json!({ "ongoing": true, "startsAt": now - hour }))),
            entry("kcTour02", "Lakeside Rapid", Some("dark.png"),
                round("kcRound3", "Round 5", json!({ "ongoing": true, "startsAt": now - 2 * hour }))),
        ],
        "upcoming": [
            entry("kcTour03", "Autumn Classic", Some("dark.png"),
                round("kcRound4", "Round 1", json!({ "startsAt": now + 3 * hour }))),
            entry("kcTour04", "Junior Masters", None,
                round("kcRound5", "Round 1", json!({ "startsAt": now + 26 * hour }))),
        ],
        "past": { "currentPageResults": past },
    })
}
