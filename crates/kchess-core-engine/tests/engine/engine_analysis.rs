use crate::support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_contracts::types::AnalysisReason as Reason;
use kchess_core_engine::engine::analysis::{Analysis, AnalysisSink, AnalysisUpdate};
use serde_json::json;
use support::{context, fake_path, log_path, received, scheduler, wait_until};

const WAIT: Duration = Duration::from_secs(20);
const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const ITALIAN: &str = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3";
const MATE_IN_ONE: &str = "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1";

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
        analysis
            .start_analysis(json!({ "fen": "startpos", "lines": 1 }), &fake_path(), sink)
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
            analysis
                .start_analysis(request.clone(), &fake_path(), Arc::clone(&sink))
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
    let first = analysis
        .start_analysis(
            json!({ "fen": ITALIAN, "lines": 1, "infinite": true }),
            &fake_path(),
            Arc::clone(&sink),
        )
        .expect("first");

    wait_until(WAIT, "the first search to stream", || {
        find(&updates, |u| u.id == first && !u.lines.is_empty())
    })
    .await;
    let second = analysis
        .start_analysis(
            json!({ "fen": MATE_IN_ONE, "lines": 1, "infinite": true }),
            &fake_path(),
            sink,
        )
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
        let refused = analysis
            .start_analysis(request(client), &fake_path(), Arc::clone(&sink))
            .expect_err("a start its stop already ended");
        assert!(refused.aborted, "{client}: a cancellation, not a failure");
    }
    assert!(!analysis.analysis_running());

    let started = analysis
        .start_analysis(request(21), &fake_path(), Arc::clone(&sink))
        .expect("a newer search");
    wait_until(WAIT, "the newer search's lines", || {
        find(&updates, |u| u.id == started && !u.lines.is_empty())
    })
    .await;

    let late = analysis
        .start_analysis(request(20), &fake_path(), sink)
        .expect_err("an older start");
    assert!(late.aborted);
    assert!(analysis.analysis_running());
    assert!(find(&updates, |u| u.id == started && u.done).is_none());

    let (plain, plain_sink) = recorder();
    let unnumbered = analysis
        .start_analysis(
            json!({ "fen": ITALIAN, "lines": 1, "infinite": true }),
            &fake_path(),
            plain_sink,
        )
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
