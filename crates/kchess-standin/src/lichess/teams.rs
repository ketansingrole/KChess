use std::net::TcpStream;

use kchess_testkit::Request;
use serde_json::{Value, json};

use super::reply;

fn team(id: &str, name: &str, open: bool, leader: &str, members: u32) -> Value {
    json!({
        "id": id,
        "name": name,
        "description": format!("{name} plays every Thursday."),
        "open": open,
        "leader": { "id": leader.to_lowercase(), "name": leader },
        "leaders": [{ "id": leader.to_lowercase(), "name": leader }],
        "nbMembers": members,
    })
}

pub(super) fn team_public(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
    if (request.method.as_str(), request.path()) != ("GET", "/api/team/all") {
        return None;
    }
    let (page, teams) = if request.query("page").as_deref() == Some("2") {
        (
            2,
            vec![team("kc-quiet", "Quiet Bishops", false, "Bishop", 2)],
        )
    } else {
        let club = team("kc-club", "KChess Club", false, "Tester", 25);
        (
            1,
            vec![club, team("kc-open", "Open Knights", true, "Knight", 2)],
        )
    };
    Some(reply(
        out,
        &json!({ "currentPage": page, "maxPerPage": 15, "currentPageResults": teams,
                 "previousPage": null, "nextPage": null, "nbResults": 3, "nbPages": 2 }),
    ))
}

pub(super) fn team_signed(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
    match (request.method.as_str(), request.path()) {
        ("GET", path) if path.starts_with("/api/team/of/") => Some(reply(out, &json!([]))),
        ("GET", "/team/updates") => Some(reply(
            out,
            &json!({ "updates": { "currentPage": 1, "maxPerPage": 6, "currentPageResults": [],
                     "previousPage": null, "nextPage": null, "nbResults": 0, "nbPages": 1 },
                     "byTeam": [] }),
        )),
        _ => None,
    }
}
