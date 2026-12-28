use crate::support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use kchess_contracts::check::check;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{AnalysisReason as Reason, AnalysisRequest};
use kchess_core_base::external_engine::{Acquired, Analysed, AnalysedPv, ExternalEngineHost, Work};
use kchess_core_engine::engine::analysis::{Analysis, AnalysisUpdate, Configured, Remote};
use serde_json::json;
use support::{context, log_path, scheduler};
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const WINDOW: Duration = Duration::from_millis(120);
const TIMER_STEP: Duration = Duration::from_millis(2);
const LONG_AFTER: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
enum End {
    ThinksOn,
    Finishes,
    Dies,
}

struct ScriptedEngine {
    reports: usize,
    every: Duration,
    end: End,
}

impl ExternalEngineHost for ScriptedEngine {
    fn acquire<'a>(
        &'a self,
        _: &'a str,
        _: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<Option<Acquired>>> {
        Box::pin(async { Ok(None) })
    }

    fn submit<'a>(
        &'a self,
        _: &'a str,
        _: reqwest::Body,
        _: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn analyse<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        work: &'a Work,
        cancel: &'a CancellationToken,
        on_report: &'a mut (dyn FnMut(Analysed) + Send),
    ) -> BoxFuture<'a, Result<()>> {
        let script = async move {
            for number in 1..=self.reports {
                on_report(report(number, work.multi_pv as usize));
                sleep(self.every).await;
            }
            match self.end {
                End::ThinksOn => std::future::pending().await,
                End::Finishes => Ok(()),
                End::Dies => Err(CoreError::new(
                    kchess_contracts::said::THE_ENGINE_STOPPED_ANSWERING,
                )),
            }
        };
        Box::pin(async move {
            tokio::select! {
                () = cancel.cancelled() => Err(self.timed_out()),
                ended = script => ended,
            }
        })
    }

    fn request_timeout(&self) -> Duration {
        LONG_AFTER
    }

    fn timed_out(&self) -> CoreError {
        CoreError::aborted(kchess_contracts::said::ENGINE_SEARCH_CANCELLED)
    }
}

fn report(number: usize, lines: usize) -> Analysed {
    let pv = AnalysedPv {
        depth: number as u32,
        cp: Some(31),
        mate: None,
        moves: vec!["e2e4".into()],
    };
    Analysed {
        time: 1,
        depth: number as u32,
        nodes: 9,
        pvs: vec![pv; number.min(lines)],
    }
}

type Timed = Arc<Mutex<Vec<(Instant, AnalysisUpdate)>>>;

struct Bench {
    analysis: Analysis,
    updates: Timed,
}

impl Bench {
    fn new() -> Bench {
        let host = support::host();
        let ctx = context(
            &host,
            scheduler(4, false),
            "search",
            &log_path("analysis-pace"),
        );
        Bench {
            analysis: Analysis::new(ctx),
            updates: Timed::default(),
        }
    }

    async fn start(&self, reports: usize, every: Duration, end: End) -> u64 {
        let updates = Arc::clone(&self.updates);
        let request = json!({ "fen": START, "lines": 5, "infinite": true });
        self.analysis
            .start_analysis_with_settings(
                check::<AnalysisRequest>(request).expect("a request"),
                async { Ok(Configured::default()) },
                Arc::new(move |update| {
                    updates
                        .lock()
                        .expect("updates")
                        .push((Instant::now(), update));
                }),
                Some(Remote {
                    host: Arc::new(ScriptedEngine {
                        reports,
                        every,
                        end,
                    }),
                    id: "scripted".into(),
                    client_secret: String::new(),
                    max_threads: 1,
                    max_hash: 16,
                }),
            )
            .await
            .expect("started")
    }

    fn seen(&self) -> Vec<(Instant, AnalysisUpdate)> {
        self.updates.lock().expect("updates").clone()
    }
}

const INSIDE_THE_WINDOW: Duration = Duration::from_millis(5);

#[tokio::test(start_paused = true)]
async fn a_burst_of_lines_then_silence_is_sent_whole_at_the_end_of_one_window() {
    let bench = Bench::new();
    bench.start(5, INSIDE_THE_WINDOW, End::ThinksOn).await;
    sleep(LONG_AFTER).await;
    let seen = bench.seen();
    let sizes: Vec<usize> = seen.iter().map(|(_, update)| update.lines.len()).collect();
    assert_eq!(
        sizes,
        [1, 5],
        "one update at once, one for all it held back"
    );
    let waited = seen[1].0 - seen[0].0;
    assert!(
        waited >= WINDOW && waited <= WINDOW + TIMER_STEP,
        "{waited:?}"
    );
    bench.analysis.stop_analysis(false);
}

#[tokio::test(start_paused = true)]
async fn an_engine_that_never_pauses_is_sent_once_a_window_with_its_newest_lines() {
    let bench = Bench::new();
    let every = Duration::from_millis(10);
    bench.start(300, every, End::ThinksOn).await;
    sleep(LONG_AFTER).await;
    let seen = bench.seen();
    for pair in seen.windows(2) {
        let gap = pair[1].0 - pair[0].0;
        assert!(gap >= WINDOW && gap <= WINDOW + every, "{gap:?}");
    }
    let last = &seen.last().expect("updates").1;
    assert_eq!((last.depth, last.lines.len(), last.done), (300.0, 5, false));
    bench.analysis.stop_analysis(false);
}

#[tokio::test(start_paused = true)]
async fn lines_held_back_when_the_analysis_stops_come_only_with_its_last_update() {
    let bench = Bench::new();
    bench.start(5, INSIDE_THE_WINDOW, End::ThinksOn).await;
    sleep(WINDOW / 2).await;
    bench.analysis.stop_analysis(false);
    let stopped = Instant::now();
    sleep(LONG_AFTER).await;
    let seen = bench.seen();
    assert_eq!(seen.len(), 2);
    let (at, last) = &seen[1];
    assert_eq!(last.reason, Some(Reason::Interrupted));
    assert_eq!(last.lines.len(), 5);
    assert!(*at - stopped <= TIMER_STEP);
    assert!(!bench.analysis.analysis_running());
}

#[tokio::test(start_paused = true)]
async fn a_search_that_ends_inside_a_window_ends_with_its_last_update() {
    for (end, reason) in [
        (End::Finishes, Reason::Completed),
        (End::Dies, Reason::Failed),
    ] {
        let bench = Bench::new();
        bench.start(5, INSIDE_THE_WINDOW, end).await;
        sleep(LONG_AFTER).await;
        let seen = bench.seen();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].1.reason, Some(reason));
        assert_eq!(seen[1].1.lines.len(), 5);
    }
}

#[tokio::test(start_paused = true)]
async fn a_newer_search_is_never_followed_by_lines_the_older_one_held_back() {
    let bench = Bench::new();
    let mut started = Vec::new();
    for turn in 0..20 {
        started.push(bench.start(5, INSIDE_THE_WINDOW, End::ThinksOn).await);
        sleep(Duration::from_millis(7 * turn)).await;
    }
    sleep(LONG_AFTER).await;
    bench.analysis.stop_analysis(false);
    bench.analysis.settled().await;
    let seen = bench.seen();
    assert!(seen.windows(2).all(|pair| pair[0].1.id <= pair[1].1.id));
    for id in started {
        let ends: Vec<bool> = seen
            .iter()
            .filter(|(_, update)| update.id == id)
            .map(|(_, update)| update.done)
            .collect();
        let live = ends.len() - 1;
        assert!(ends[live], "{id} ends with its last update");
        assert!(ends[..live].iter().all(|done| !done));
    }
}
