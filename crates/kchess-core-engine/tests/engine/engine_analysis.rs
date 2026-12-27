use crate::support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::ready;
use kchess_contracts::check::check;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::AnalysisReason as Reason;
use kchess_core_engine::engine::analysis::{Analysis, AnalysisSink, AnalysisUpdate, Configured};
use serde_json::{Value, json};
use support::{context, fake_path, log_path, received, scheduler, wait_until};

const WAIT: Duration = Duration::from_secs(20);
const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const ITALIAN: &str = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3";
const MATE_IN_ONE: &str = "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1";

async fn start(
    analysis: &Analysis,
    raw: Value,
    configured: Configured,
    sink: AnalysisSink,
) -> Result<u64> {
    let request = check(raw).map_err(CoreError::new)?;
    analysis
        .start_analysis_with_settings(request, ready(Ok(configured)), sink, None)
        .await
}

fn alone() -> Configured {
    beside("")
}

type Updates = Arc<Mutex<Vec<AnalysisUpdate>>>;

fn recorder() -> (Updates, AnalysisSink) {
    let updates: Updates = Arc::new(Mutex::new(Vec::new()));
    let sink_updates = Arc::clone(&updates);
    let sink: AnalysisSink = Arc::new(move |update| {
        sink_updates.lock().expect("updates").push(update);
    });
    (updates, sink)
}

fn analysis_with(mode: &str, log: &std::path::Path) -> (Analysis, Arc<support::Recording>) {
    let host = support::host();
    let ctx = context(&host, scheduler(4, false), mode, log);
    (Analysis::new(ctx), host)
}

#[tokio::test]
async fn requests_that_are_not_positions_are_refused() {
    let log = log_path("analysis-refused");
    let (analysis, _) = analysis_with("search", &log);
    let (_updates, sink) = recorder();
    assert!(
        start(
            &analysis,
            json!({ "fen": "startpos", "lines": 1 }),
            alone(),
            sink
        )
        .await
        .is_err()
    );
    assert!(!analysis.analysis_running());
}

#[tokio::test]
async fn a_variant_request_is_checked_under_its_rules() {
    let log = log_path("analysis-variant-invalid");
    let (analysis, _) = analysis_with("search", &log);
    let (_, sink) = recorder();
    let root = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
    for request in [
        json!({ "fen": root, "rootFen": root, "moves": ["P@e4"], "lines": 1, "variant": "crazyhouse" }),
        json!({ "fen": root, "lines": 1, "variant": "shogi" }),
    ] {
        assert!(
            start(&analysis, request.clone(), alone(), Arc::clone(&sink))
                .await
                .is_err(),
            "{request}"
        );
    }
}

fn find(updates: &Updates, test: impl Fn(&AnalysisUpdate) -> bool) -> Option<AnalysisUpdate> {
    updates
        .lock()
        .expect("updates")
        .iter()
        .find(|update| test(update))
        .cloned()
}

#[tokio::test]
async fn a_superseded_request_is_interrupted_and_the_newer_one_wins() {
    let log = log_path("analysis-superseded");
    let (analysis, _) = analysis_with("search", &log);
    let (updates, sink) = recorder();
    let first = start(
        &analysis,
        json!({ "fen": ITALIAN, "lines": 1, "infinite": true }),
        alone(),
        Arc::clone(&sink),
    )
    .await
    .expect("first");

    wait_until(WAIT, "the first search to stream", || {
        find(&updates, |u| u.id == first && !u.lines.is_empty())
    })
    .await;
    let second = start(
        &analysis,
        json!({ "fen": MATE_IN_ONE, "lines": 1, "infinite": true }),
        alone(),
        sink,
    )
    .await
    .expect("second");
    let mate = wait_until(WAIT, "the mate line", || {
        find(&updates, |u| {
            u.id == second && u.lines.first().and_then(|l| l.mate) == Some(1.0)
        })
    })
    .await;
    assert_eq!(mate.lines[0].pv[0], "a1a8");
    let interrupted = wait_until(WAIT, "the superseded request's final update", || {
        find(&updates, |u| u.id == first && u.done)
    })
    .await;
    assert_eq!(
        interrupted.reason,
        Some(Reason::Interrupted),
        "superseded output is never completed"
    );
    let after_switch: Vec<AnalysisUpdate> = updates
        .lock()
        .expect("updates")
        .iter()
        .filter(|u| u.id == second)
        .cloned()
        .collect();
    assert!(after_switch.iter().all(|u| u.fen == MATE_IN_ONE));
    assert!(
        received(&log).iter().any(|line| line == "stop"),
        "the engine was told to stop"
    );
    analysis.stop_analysis(true);
}

#[tokio::test]
async fn a_start_that_lands_after_its_stop_is_refused() {
    let log = log_path("analysis-late-start");
    let (analysis, _) = analysis_with("search", &log);
    let (updates, sink) = recorder();
    let request =
        |client: u64| json!({ "fen": START, "lines": 1, "infinite": true, "clientId": client });

    analysis.stop_mine(false, Some(20));
    for client in [20, 19] {
        let refused = start(&analysis, request(client), alone(), Arc::clone(&sink))
            .await
            .expect_err("a start its stop already ended");
        assert!(refused.aborted, "{client}: a cancellation, not a failure");
    }
    assert!(!analysis.analysis_running());

    let started = start(&analysis, request(21), alone(), Arc::clone(&sink))
        .await
        .expect("a newer search");
    wait_until(WAIT, "the newer search's lines", || {
        find(&updates, |u| u.id == started && !u.lines.is_empty())
    })
    .await;

    let late = start(&analysis, request(20), alone(), sink)
        .await
        .expect_err("an older start");
    assert!(late.aborted);
    assert!(analysis.analysis_running());
    assert!(find(&updates, |u| u.id == started && u.done).is_none());

    let (plain, plain_sink) = recorder();
    let unnumbered = start(
        &analysis,
        json!({ "fen": ITALIAN, "lines": 1, "infinite": true }),
        alone(),
        plain_sink,
    )
    .await
    .expect("an unnumbered search");
    wait_until(WAIT, "the numbered search interrupted", || {
        find(&updates, |u| {
            u.id == started && u.reason == Some(Reason::Interrupted)
        })
    })
    .await;
    wait_until(WAIT, "the unnumbered search's lines", || {
        find(&plain, |u| u.id == unnumbered && !u.lines.is_empty())
    })
    .await;
    analysis.stop_analysis(true);
}

fn beside(second: &str) -> Configured {
    Configured {
        first: fake_path(),
        second: second.to_string(),
    }
}

#[tokio::test]
async fn two_engines_search_one_position_at_the_same_time() {
    let log = log_path("analysis-beside");
    let (analysis, _) = analysis_with("search", &log);
    let (updates, sink) = recorder();
    let id = start(
        &analysis,
        json!({ "fen": MATE_IN_ONE, "lines": 1, "infinite": true, "beside": true }),
        beside(&fake_path()),
        sink,
    )
    .await
    .expect("started");
    for second in [false, true] {
        let found = wait_until(WAIT, "a line from each engine", || {
            find(&updates, |u| {
                u.id == id && u.beside == second && !u.done && !u.lines.is_empty()
            })
        })
        .await;
        assert_eq!(found.fen, MATE_IN_ONE);
    }
    let threads: Vec<String> = received(&log)
        .into_iter()
        .filter(|line| line.contains("name Threads"))
        .collect();
    assert_eq!(
        threads,
        [
            "setoption name Threads value 2",
            "setoption name Threads value 2"
        ],
        "the budget of four is shared"
    );
    analysis.stop_analysis(false);
    for second in [false, true] {
        let ended = wait_until(WAIT, "each engine's last update", || {
            find(&updates, |u| u.beside == second && u.done)
        })
        .await;
        assert_eq!(ended.reason, Some(Reason::Interrupted));
    }
    analysis.stop_analysis(true);
}

#[tokio::test]
async fn a_second_engine_that_is_gone_leaves_the_first_searching() {
    let log = log_path("analysis-beside-gone");
    let (analysis, _) = analysis_with("search", &log);
    let (updates, sink) = recorder();
    start(
        &analysis,
        json!({ "fen": MATE_IN_ONE, "lines": 1, "infinite": true, "beside": true }),
        beside("/nowhere/lc0"),
        sink,
    )
    .await
    .expect("started");
    let failed = wait_until(WAIT, "the second engine's failure", || {
        find(&updates, |u| u.beside && u.done)
    })
    .await;
    assert_eq!(failed.reason, Some(Reason::Failed));
    assert_eq!(
        failed.error,
        Some(kchess_contracts::said::THE_SECOND_ENGINE_COULD_NOT_BE_FOUND)
    );
    wait_until(WAIT, "the first engine's line", || {
        find(&updates, |u| !u.beside && !u.lines.is_empty())
    })
    .await;
    assert!(find(&updates, |u| !u.beside && u.done).is_none());
    analysis.stop_analysis(true);
}

#[tokio::test]
async fn lines_an_engine_prints_in_one_burst_all_arrive_while_it_thinks_on() {
    let log = log_path("analysis-burst");
    let (analysis, _) = analysis_with("burst", &log);
    let (updates, sink) = recorder();
    start(
        &analysis,
        json!({ "fen": START, "lines": 5, "infinite": true }),
        alone(),
        sink,
    )
    .await
    .expect("started");
    wait_until(WAIT, "all five lines", || {
        find(&updates, |u| !u.done && u.lines.len() == 5)
    })
    .await;
    analysis.stop_analysis(true);
}
