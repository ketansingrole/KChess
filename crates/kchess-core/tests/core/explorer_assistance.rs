use crate::fixtures::{Reply, serve};
use crate::signed_in;
use kchess_contracts::core_api::CoreApi;
use kchess_contracts::types::Assistance;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{sync::Arc, time::Duration};

const PLAYING: &str = "/api/account/playing";

#[tokio::test]
async fn a_game_starting_mid_lookup_blocks_the_explorer_answer() {
    let (lookup_open, lookup_gate) = tokio::sync::watch::channel(false);
    let (recovery_open, recovery_gate) = tokio::sync::watch::channel(false);
    let checks = Arc::new(AtomicUsize::new(0));
    let fixture = serve(move |seen| {
        if seen.path() == PLAYING {
            let reply = Box::new(Reply::Json(200, json!({ "nowPlaying": [] }).to_string()));

            return match checks.fetch_add(1, Ordering::SeqCst) {
                0 => *reply,
                _ => Reply::Gated(recovery_gate.clone(), reply),
            };
        }
        Reply::Gated(
            lookup_gate.clone(),
            Box::new(Reply::Json(
                200,
                json!({ "category": "win", "dtz": 1, "moves": [] }).to_string(),
            )),
        )
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;

    core.call("resumeOnline", vec![]).await.unwrap();
    assert_eq!(core.assistance(), Assistance::Allowed);
    let lookup = tokio::spawn({
        let core = Arc::clone(core);
        async move {
            core.call(
                "positionLookup",
                vec![json!("tablebase"), json!("6k1/8/8/8/8/8/8/R5K1 w - - 0 1")],
            )
            .await
        }
    });
    fixture
        .wait_for("the lookup", |requests| {
            requests.iter().any(|seen| seen.path() != PLAYING)
        })
        .await;
    assert!(!lookup.is_finished(), "the gated fixture holds the lookup");

    let recovery = tokio::spawn({
        let core = Arc::clone(core);
        async move { core.call("resumeOnline", vec![]).await }
    });
    fixture.requested(PLAYING, 2).await;
    assert!(!recovery.is_finished(), "the gated fixture holds recovery");
    assert_eq!(
        core.assistance(),
        Assistance::Unverified,
        "recovery is verifying and assistance is blocked mid-lookup"
    );
    lookup_open.send(true).unwrap();
    let error = tokio::time::timeout(Duration::from_secs(30), lookup)
        .await
        .expect("the gated lookup resolves")
        .unwrap()
        .unwrap_err();
    assert_eq!(
        error.message,
        "Position lookups are unavailable until your Lichess game status is verified.",
        "the check under way blocks the answer, and says so"
    );
    recovery_open.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(30), recovery)
        .await
        .expect("the gated recovery resolves")
        .unwrap()
        .unwrap();
    assert_eq!(
        core.assistance(),
        Assistance::Allowed,
        "recovery that finds no game unblocks assistance again"
    );
    core.close().await;
}
