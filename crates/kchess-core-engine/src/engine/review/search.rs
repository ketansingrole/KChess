use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_domain::training::uci_info::parse_info;
use kchess_domain::variant::Variant;
use tokio_util::sync::CancellationToken;

use super::pump::host_of;
use super::{Job, PV_LENGTH, Pause, ReviewEval, Shared};
use crate::engine::job;
use crate::engine::scheduler::Priority;
use crate::engine::slot::OpenEngine;
use crate::engine::uci::search_cancelled;
use crate::tasks::{aborted as signal_aborted, lock};
use kchess_contracts::error::Result;

pub(super) async fn open_engine(
    s: &Arc<Shared>,
    configured: &str,
    variant: Option<Variant>,
    cancelled: &AtomicBool,
) -> Result<OpenEngine> {
    s.engine.keep();
    let located = s.engine.locate(configured, variant.is_some()).await?;
    let engine = s
        .engine
        .open(&located, || cancelled.load(Ordering::SeqCst))?;
    engine.uci.ready().await?;
    Ok(engine)
}

pub(super) async fn search(
    s: &Arc<Shared>,
    target: &OpenEngine,
    job: &Arc<Job>,
    index: usize,
    depth: u32,
    ms: u64,
) -> Result<ReviewEval> {
    let token = job.answered.child_token();
    let ticket = {
        let mut state = lock(&s.state);
        state.search_ticket += 1;
        let ticket = state.search_ticket;
        state.search = Some((ticket, token.clone()));
        ticket
    };
    let outcome = search_once(s, target, job, index, depth, ms, &token).await;
    {
        let mut state = lock(&s.state);
        if state
            .search
            .as_ref()
            .is_some_and(|(current, _)| *current == ticket)
        {
            state.search = None;
        }
    }
    match outcome {
        Err(_) if token.is_cancelled() => Err(search_cancelled()),
        other => other,
    }
}

pub(super) async fn search_once(
    s: &Arc<Shared>,
    target: &OpenEngine,
    job: &Arc<Job>,
    index: usize,
    depth: u32,
    ms: u64,
    token: &CancellationToken,
) -> Result<ReviewEval> {
    let score = Arc::new(Mutex::new(ReviewEval::default()));
    s.ctx
        .lease(Priority::Review, token, async {
            let host = host_of(s);
            if job.cancelled.load(Ordering::SeqCst)
                || host
                    .as_ref()
                    .is_none_or(|host| host.busy() == Some(Pause::Online))
            {
                return Err(search_cancelled());
            }
            let threads = if job.background.load(Ordering::SeqCst) {
                1
            } else {
                s.ctx.scheduler.search_threads()
            };
            let threads_text = threads.to_string();
            let rules = job::rules_option(job.variant.and_then(Variant::fairy_name));
            target
                .uci
                .ensure_options(&[("Threads", threads_text.as_str()), ("Hash", "64"), rules])
                .await?;
            if token.is_cancelled() {
                return Err(signal_aborted());
            }
            target
                .uci
                .write(&format!("position fen {}{}", job.fen, job.prefixes[index]))?;
            let white = job.positions[index].turn == "white";
            let sink = Arc::clone(&score);
            target
                .uci
                .search(
                    &format!("go depth {depth} movetime {ms}"),
                    move |line: &str| {
                        let Some(parsed) = parse_info(line, white) else {
                            return;
                        };
                        if parsed.line.rank != 1.0 {
                            return;
                        }
                        let line = parsed.line;
                        let mut best = lock(&sink);
                        *best = ReviewEval {
                            cp: if line.mate.is_some() { None } else { line.cp },
                            mate: line.mate,
                            best: line.pv.first().cloned(),
                            pv: Some(line.pv.iter().take(PV_LENGTH).cloned().collect()),
                            depth: Some(line.depth),
                            tablebase: false,
                        };
                    },
                    Some(Duration::from_millis(ms + 10_000)),
                    Some(token),
                )
                .await?;
            let result = lock(&score).clone();
            Ok(result)
        })
        .await
}
