use std::io::Write;
use std::net::TcpStream;

use serde_json::json;

use super::{Handle, ndjson_lines, pgn};

const STUDIES_MODIFIED: &str = "Wed, 01 Jan 2020 00:00:00 GMT";

pub(super) fn own_studies(
    session: &Handle,
    method: &str,
    path: &str,
    out: &mut TcpStream,
) -> Option<std::io::Result<()>> {
    Some(match (method, path) {
        ("GET", "/api/study/by/Tester") => ndjson_lines(
            out,
            &[
                json!({ "id": OWN_STUDIES[0], "name": "Tester's openings", "updatedAt": 1_700_000_000_000_i64 }),
                json!({ "id": OWN_STUDIES[1], "name": "Tester's endgames", "updatedAt": 1_700_000_000_000_i64 }),
            ],
        ),
        ("GET", "/api/study/by/Tester/export.pgn") => {
            session.lock().writes.push(format!("GET {path}"));
            let both = format!("{}\n\n\n{}", own_study(0), own_study(1));
            pgn(out, &both)
        }
        ("GET", p)
            if OWN_STUDIES
                .iter()
                .any(|id| p == format!("/api/study/{id}.pgn")) =>
        {
            session.lock().writes.push(format!("GET {p}"));
            let index = usize::from(p.contains(OWN_STUDIES[1]));
            let body = own_study(index);
            let head = kchess_testkit::sized_head(
                200,
                &[
                    ("Content-Type", "application/x-chess-pgn"),
                    ("Last-Modified", STUDIES_MODIFIED),
                ],
                body.len(),
            );
            out.write_all(head.as_bytes())
                .and_then(|()| out.write_all(body.as_bytes()))
                .and_then(|()| kchess_testkit::answered(out))
        }
        ("HEAD", p)
            if OWN_STUDIES
                .iter()
                .any(|id| p == format!("/api/study/{id}.pgn")) =>
        {
            session.lock().writes.push(format!("HEAD {p}"));
            let head = kchess_testkit::sized_head(200, &[("Last-Modified", STUDIES_MODIFIED)], 0);
            out.write_all(head.as_bytes())
                .and_then(|()| kchess_testkit::answered(out))
        }
        ("DELETE", p) if p.starts_with("/api/study/") => {
            session.lock().writes.push(format!("DELETE {p}"));
            kchess_testkit::respond(out, 204, "text/plain", b"")
        }
        _ => return None,
    })
}

pub const STUDY: &str = "kcStudy1";
pub const STUDY_CHAPTER: &str = "kcChap01";
pub const VARIANT_STUDY: &str = "kcStudy2";
pub const OWN_STUDIES: [&str; 2] = ["kcOwnSt1", "kcOwnSt2"];

fn own_study(index: usize) -> String {
    let (id, name) = [
        (OWN_STUDIES[0], "Tester's openings"),
        (OWN_STUDIES[1], "Tester's endgames"),
    ][index];
    (1..=2)
        .map(|chapter| {
            format!(
                "[Event \"{name}: Chapter {chapter}\"]\n[StudyName \"{name}\"]\n\
                 [ChapterName \"Chapter {chapter}\"]\n\
                 [Site \"https://lichess.org/study/{id}/kcChap0{chapter}\"]\n\n1. e4 *"
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n\n")
}
pub(super) const STUDY_PGN: &str = "[Event \"KChess study: Queen's Gambit\"]\n[ChapterName \"Queen's Gambit\"]\n\
[Orientation \"black\"]\n\n1. d4 d5 2. c4 e6 { Declined } *\n\n\n\
[Event \"KChess study: Second\"]\n\n1. e4 *\n\n\n";
