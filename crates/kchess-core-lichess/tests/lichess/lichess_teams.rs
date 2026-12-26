use crate::fixtures;

use std::sync::Arc;
use std::time::Duration;

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, capabilities_for, http_client, serve};
use kchess_contracts::types::{Reply as Answer, UsageKind};
use kchess_core_base::host::Host;
use kchess_core_lichess::lichess::accounts::{Lichess, LichessStore};
use kchess_core_lichess::lichess::client::{LichessClient, TokenSource};
use kchess_core_lichess::lichess::policy::Policy;
use kchess_core_lichess::lichess::teams::{answer_team_request, message_team, teams_of};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

fn lichess(base: &str, host: &Arc<Recording>, tokens: Arc<MemoryTokens>) -> Lichess {
    let policy = Policy::with_timeout(
        Arc::clone(host) as Arc<dyn Host>,
        Arc::clone(host) as Arc<dyn kchess_core_store::usage::Meter>,
        http_client(),
        CancellationToken::new(),
        Duration::from_secs(5),
    );
    let client = LichessClient::with_base(base, policy);
    Lichess::new(
        client,
        capabilities_for(host),
        MemoryStore::with_accounts(&[]) as Arc<dyn LichessStore>,
        tokens as Arc<dyn TokenSource>,
        Arc::clone(host) as Arc<dyn Host>,
    )
}

fn club() -> Value {
    json!({
        "id": "club",
        "name": "The Club",
        "description": "Thursday blitz and a monthly Swiss.",
        "open": false,
        "leader": { "name": "Founder", "id": "founder" },
        "leaders": [
            { "name": "Alice", "id": "alice", "patron": true },
            { "name": "Founder", "id": "founder" },
        ],
        "nbMembers": 42,
        "flair": "activity.trophy",
        "joined": true,
        "requested": false,
    })
}

#[tokio::test]
async fn reads_a_players_teams_with_their_login() {
    let fixture = serve(|seen| match seen.path() {
        "/api/team/of/Alice" => Reply::Json(200, json!([club(), { "name": "no id" }]).to_string()),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = lichess(
        &fixture.base,
        &host,
        MemoryTokens::with(&[("Alice", "Alice-token")]),
    );
    let teams = teams_of(&lichess, "Alice", UsageKind::Profile)
        .await
        .unwrap();
    crate::support::wire::assert_wire("teamsOf", &teams);
    assert_eq!(teams.len(), 1);
    assert_eq!(teams[0].leaders, ["Alice", "Founder"]);
    assert_eq!(teams[0].nb_members, 42);
    let asked = &fixture.to("/api/team/of/Alice")[0];
    assert_eq!(asked.header("Authorization"), Some("Bearer Alice-token"));
}

fn request(name: &str) -> Value {
    json!({
        "request": { "userId": name.to_lowercase(), "teamId": "club", "message": "Let me in",
                     "date": 1_700_000_000_000_i64 },
        "user": { "id": name.to_lowercase(), "username": name },
    })
}

#[tokio::test]
async fn an_answer_to_a_join_request_that_failed_counts_once_the_request_is_gone() {
    for (waiting, given) in [(json!([]), true), (json!([request("Newcomer")]), false)] {
        let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
            ("GET", "/api/team/club/requests") => Reply::Json(200, waiting.to_string()),
            _ => Reply::Json(502, "{}".into()),
        })
        .await;
        let host = Arc::new(Recording::default());
        let lichess = lichess(
            &fixture.base,
            &host,
            MemoryTokens::with(&[("Alice", "Alice-token")]),
        );
        let answered = answer_team_request(&lichess, "Alice", "club", "newcomer", true).await;
        assert_eq!(
            answered.is_ok_and(|reply| matches!(reply, Answer::Done(true))),
            given
        );
        let posts = fixture.to("/api/team/club/request/newcomer/accept");
        assert_eq!(posts.len(), 1);
    }
}

#[tokio::test]
async fn a_team_message_that_failed_counts_once_the_team_holds_it() {
    let now = kchess_core_base::time::now_ms();
    for (text, date, sent) in [
        ("Round one\nat eight", now, true),
        ("Round one\nat eight", now - 60 * 60_000, false),
        ("Another message", now, false),
    ] {
        let held = json!({ "updates": {
            "currentPage": 1, "nbPages": 1, "nbResults": 1,
            "currentPageResults": [{
                "msg": { "id": "m1", "team": { "id": "club", "name": "The Club" }, "text": text,
                         "sender": { "id": "alice", "name": "Alice" }, "date": date },
                "seen": true,
            }],
        } });
        let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
            ("GET", "/team/updates/club") => Reply::Json(200, held.to_string()),
            _ => Reply::Json(502, "{}".into()),
        })
        .await;
        let host = Arc::new(Recording::default());
        let lichess = lichess(
            &fixture.base,
            &host,
            MemoryTokens::with(&[("Alice", "Alice-token")]),
        );
        let told = message_team(&lichess, "Alice", "club", "Round one\r\nat eight").await;
        assert_eq!(
            told.is_ok_and(|reply| matches!(reply, Answer::Done(true))),
            sent,
            "{text} at {date}"
        );
        assert_eq!(fixture.to("/team/club/pm-all").len(), 1);
    }
}
