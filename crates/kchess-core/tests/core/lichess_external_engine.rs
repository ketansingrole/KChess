use crate::fixtures;
use crate::support;

use std::sync::Arc;
use std::time::Duration;

use fixtures::{Reply, Request, serve};
use kchess_core::host::Host;
use kchess_core_engine::engine::provider::{Provider, ProviderParts};
use kchess_core_lichess::lichess::client::LichessClient;
use kchess_core_lichess::lichess::external_engine::EngineHost;
use kchess_core_lichess::lichess::policy::Policy;
use serde_json::{Value, json};

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn engine(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name, "clientSecret": format!("ees_{id}"), "userId": "alice",
            "maxThreads": 4, "maxHash": 512, "variants": ["chess"], "providerData": null })
}

fn body(request: &Request) -> Value {
    serde_json::from_str(&request.body).expect("a JSON body")
}

fn serving(base: &str, log: &std::path::Path) -> Provider {
    serving_unless(base, log, Arc::new(|| false))
}

fn serving_unless(
    base: &str,
    log: &std::path::Path,
    blocked: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Provider {
    serving_through(base, log, blocked, policy())
}

fn policy() -> Arc<Policy> {
    Policy::new(
        support::host() as Arc<dyn Host>,
        Arc::new(kchess_core_store::usage::Unmetered) as Arc<dyn kchess_core_store::usage::Meter>,
        fixtures::http_client(),
        tokio_util::sync::CancellationToken::new(),
    )
}

fn serving_through(
    base: &str,
    log: &std::path::Path,
    blocked: Arc<dyn Fn() -> bool + Send + Sync>,
    policy: Arc<Policy>,
) -> Provider {
    let host = support::host();
    let ctx = support::context(&host, support::scheduler(2, false), "search", log);
    let provider = Provider::new(ctx);
    provider.start(
        "provider-secret".to_string(),
        ProviderParts {
            host: Arc::new(EngineHost::new(LichessClient::with_base(base, policy))),
            configured: Arc::new(|| Box::pin(async { Ok(support::fake_path()) })),
            blocked,
        },
    );
    assert!(provider.serving());
    provider
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_provider_streams_its_search_for_a_request() {
    let mut handed = false;
    let fixture = serve(move |seen| match seen.path() {
        "/api/external-engine/work" if !handed => {
            handed = true;
            Reply::Json(
                200,
                json!({ "id": "job1",
                        "work": { "sessionId": "s", "threads": 64, "hash": 99999, "multiPv": 1,
                                  "variant": "chess", "initialFen": START,
                                  "moves": ["e2e4"], "depth": 12 },
                        "engine": engine("eei_kchess", "KChess") })
                .to_string(),
            )
        }
        "/api/external-engine/work" => Reply::Hang,
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let log = support::log_path("provider-stream");
    let provider = serving(&fixture.base, &log);
    let answered = fixture.requested("/api/external-engine/work/job1", 1).await;
    let lines: Vec<&str> = answered[0].body.lines().collect();
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("info ") && line.contains(" pv ")),
        "{lines:?}"
    );
    assert!(lines.last().unwrap().starts_with("bestmove "), "{lines:?}");
    let received = support::received(&log);
    assert!(
        received.contains(&format!("position fen {START} moves e2e4")),
        "{received:?}"
    );
    assert!(
        received.contains(&"go depth 12".to_string()),
        "{received:?}"
    );
    assert!(received.contains(&"setoption name Hash value 1024".to_string()));
    assert!(received.contains(&"setoption name Threads value 2".to_string()));
    assert!(received.contains(&"setoption name UCI_Chess960 value true".to_string()));
    let polls = fixture.to("/api/external-engine/work");
    assert_eq!(
        body(&polls[0]),
        json!({ "providerSecret": "provider-secret" })
    );
    provider.stop();
    assert!(!provider.serving());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_that_arrives_during_a_live_game_is_not_searched() {
    let game = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut handed = 0;
    let started = Arc::clone(&game);
    let fixture = serve(move |seen| match seen.path() {
        "/api/external-engine/work" if handed < 2 => {
            handed += 1;

            let moves = if handed == 1 {
                started.store(true, std::sync::atomic::Ordering::SeqCst);
                json!(["e2e4"])
            } else {
                json!([])
            };
            Reply::Json(
                200,
                json!({ "id": format!("job{handed}"),
                        "work": { "sessionId": "s", "variant": "chess", "initialFen": START,
                                  "moves": moves, "depth": 12 },
                        "engine": engine("eei_kchess", "KChess") })
                .to_string(),
            )
        }
        "/api/external-engine/work" => Reply::Hang,
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let log = support::log_path("provider-blocked");

    let provider = serving_unless(
        &fixture.base,
        &log,
        Arc::new(move || game.swap(false, std::sync::atomic::Ordering::SeqCst)),
    );
    fixture.requested("/api/external-engine/work/job2", 1).await;
    assert!(
        fixture.to("/api/external-engine/work/job1").is_empty(),
        "the request of the game's time was answered"
    );
    let received = support::received(&log);
    assert!(
        !received.iter().any(|line| line.ends_with("moves e2e4")),
        "{received:?}"
    );
    provider.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_game_or_a_new_engine_ends_the_search_and_serving_goes_on() {
    let mut handed = 0;
    let fixture = serve(move |seen| match seen.path() {
        "/api/external-engine/work" if handed < 3 => {
            handed += 1;

            let mut work = json!({ "sessionId": "s", "variant": "chess", "initialFen": START,
                                   "moves": [] });
            if handed < 3 {
                work["movetime"] = json!(600_000);
            } else {
                work["depth"] = json!(12);
            }
            Reply::Json(
                200,
                json!({ "id": format!("job{handed}"), "work": work,
                        "engine": engine("eei_kchess", "KChess") })
                .to_string(),
            )
        }
        "/api/external-engine/work" => Reply::Hang,
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let log = support::log_path("provider-interrupt");
    let provider = serving(&fixture.base, &log);
    let searches = |log: &std::path::Path| {
        support::received(log)
            .iter()
            .filter(|line| *line == "go movetime 600000")
            .count()
    };
    let searching = |count: usize| {
        let log = log.clone();
        move || (searches(&log) == count).then_some(())
    };

    support::wait_until(Duration::from_secs(20), "the first search", searching(1)).await;
    provider.interrupt();
    let answered = fixture.requested("/api/external-engine/work/job1", 1).await;
    assert!(
        !answered[0].body.contains("bestmove"),
        "{:?}",
        answered[0].body
    );

    support::wait_until(Duration::from_secs(20), "the search stopped", || {
        support::received(&log)
            .contains(&"stop".to_string())
            .then_some(())
    })
    .await;

    support::wait_until(Duration::from_secs(20), "the second search", searching(2)).await;
    provider.restart_engine();
    fixture.requested("/api/external-engine/work/job2", 1).await;

    let answered = fixture.requested("/api/external-engine/work/job3", 1).await;
    assert!(
        answered[0]
            .body
            .lines()
            .last()
            .unwrap()
            .starts_with("bestmove ")
    );
    let received = support::received(&log);
    assert!(
        received.contains(&"go depth 12".to_string()),
        "{received:?}"
    );
    assert_eq!(
        received.iter().filter(|line| *line == "uci").count(),
        2,
        "{received:?}"
    );
    assert!(provider.serving());
    provider.stop();
}
