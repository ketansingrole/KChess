use std::sync::Arc;
use std::sync::atomic::Ordering;

use kchess_contracts::types::{JobKind, JobOwner, ReviewSource};
use tokio::task::AbortHandle;

use super::background::background_block;
use super::pump::{close_engine, host_log, host_of, send_status, show_no_progress};
use super::request::empty_review;
use super::scores::{has_score, settled, tablebase_evals};
use super::search::{open_engine, search};
use super::service::cancel_key;
use super::{
    FULL_DEPTH, FULL_MS, Job, Pause, QUICK_DEPTH, QUICK_MS, ReviewFailure, ReviewProgress,
    Reviewer, SAVE_EVERY, Shared, StoredReview,
};
use crate::host::Level;
use crate::jobs::Ticket;
use crate::tasks::lock;
use kchess_contracts::error::Result;

pub(super) async fn publish(s: &Shared, job: &Job, review: StoredReview) -> Result<()> {
    if job.discarded.load(Ordering::SeqCst) {
        return Ok(());
    }
    let Some(host) = host_of(s) else {
        return Ok(());
    };
    let current = || !job.discarded.load(Ordering::SeqCst) && host_of(s).is_some();
    let Some(update) = s.storage.write_review_if(review, &current).await? else {
        return Ok(());
    };
    if !current()
        || host.busy() == Some(Pause::Online)
        || (job.answered.is_cancelled() && update.review.source != ReviewSource::Lichess)
    {
        return Ok(());
    }
    host.update(update);
    Ok(())
}

pub(super) async fn should_yield(s: &Arc<Shared>, job: &Job) -> Result<bool> {
    let host = host_of(s);
    if job.cancelled.load(Ordering::SeqCst)
        || host
            .as_ref()
            .is_none_or(|host| host.busy() == Some(Pause::Online))
    {
        return Ok(true);
    }
    if lock(&s.state)
        .asked
        .iter()
        .any(|other| other.requested() > job.requested())
    {
        return Ok(true);
    }
    if !job.background.load(Ordering::SeqCst) {
        return Ok(false);
    }
    Ok(background_block(s).await?.is_some())
}

pub(super) struct Listing {
    ticket: Ticket,
    watcher: AbortHandle,
}

enum Ended {
    Yielded,
    Done(Result<()>),
}

pub(super) fn listed(s: &Arc<Shared>, job: &Arc<Job>) {
    let Some(jobs) = s.jobs.get() else {
        return;
    };
    let mut listing = lock(&job.listing);
    if listing.is_some() {
        return;
    }
    let ticket = jobs.admit(JobKind::Review, JobOwner::Profile);
    let stopped = ticket.when_cancelled();
    let shared = Arc::downgrade(s);
    let reviewed = Arc::downgrade(job);
    let watcher = crate::tasks::spawn(async move {
        stopped.await;
        if let (Some(shared), Some(job)) = (shared.upgrade(), reviewed.upgrade()) {
            cancel_key(&shared, &job.key);
        }
    })
    .abort_handle();
    *listing = Some(Listing { ticket, watcher });
}

fn started(job: &Job) -> bool {
    lock(&job.listing)
        .as_ref()
        .is_none_or(|listing| listing.ticket.start())
}

fn reported(job: &Job, done: usize, total: usize) {
    if let Some(listing) = lock(&job.listing).as_ref() {
        listing.ticket.progress(done as u64, Some(total as u64));
    }
}

fn settle(s: &Shared, job: &Arc<Job>, ended: Ended) {
    let requeued = lock(&s.state)
        .asked
        .iter()
        .any(|queued| Arc::ptr_eq(queued, job));
    let mut listing = lock(&job.listing);
    if requeued && !job.cancelled.load(Ordering::SeqCst) {
        if let Some(listing) = listing.as_ref() {
            listing.ticket.wait();
        }
        return;
    }
    let Some(Listing { ticket, watcher }) = listing.take() else {
        return;
    };
    watcher.abort();
    if job.cancelled.load(Ordering::SeqCst) {
        if let Some(jobs) = s.jobs.get() {
            jobs.cancel(ticket.id());
        }
        ticket.finish(&Err(crate::tasks::aborted()));
        return;
    }
    match ended {
        Ended::Yielded => drop(ticket),
        Ended::Done(result) => {
            ticket.finish(&result);
        }
    }
}

pub(super) async fn run(s: &Arc<Shared>, job: Arc<Job>) {
    if host_of(s).is_none() {
        return;
    }
    listed(s, &job);
    if !started(&job) {
        return;
    }
    let ended = review(s, &job).await;
    settle(s, &job, ended);
}

async fn review(s: &Arc<Shared>, job: &Arc<Job>) -> Ended {
    let job = Arc::clone(job);
    lock(&s.state).running = Some(Arc::clone(&job));
    let mut review = match s.storage.read_review(&job.key).await {
        Ok(Some(stored)) => stored,
        Ok(None) => empty_review(&job),
        Err(cause) => {
            host_log(
                s,
                Level::Warn,
                &format!("Review failed: {} {cause}", job.key),
            );
            let mut state = lock(&s.state);
            state.running = None;
            if !job.background.load(Ordering::SeqCst) {
                state.failed = Some(ReviewFailure {
                    key: job.key.clone(),
                    message: cause.said.clone(),
                });
                drop(state);
                send_status(s);
            }
            return Ended::Done(Err(cause));
        }
    };
    if review.source == ReviewSource::Lichess && review.complete {
        lock(&s.state).running = None;
        return Ended::Done(Ok(()));
    }
    let ended = match run_job(s, &job, &mut review).await {
        Ok(true) => Ended::Done(Ok(())),
        Ok(false) => Ended::Yielded,
        Err(cause) => {
            interrupted_or_failed(s, &job, &review, &cause).await;
            Ended::Done(Err(cause))
        }
    };
    lock(&s.state).running = None;
    ended
}

fn reviewer_of(job: &Job) -> Reviewer {
    Reviewer::of(job.variant.unwrap_or_default())
}

fn noted(s: &Shared, job: &Job, failure: Option<&kchess_contracts::CoreError>) {
    let mut state = lock(&s.state);
    match failure {
        None => {
            state.not_starting.remove(&reviewer_of(job));
        }
        Some(cause) if cause.aborted || job.cancelled.load(Ordering::SeqCst) => {}
        Some(_) => {
            state.not_starting.insert(reviewer_of(job));
        }
    }
}

async fn interrupted_or_failed(
    s: &Arc<Shared>,
    job: &Arc<Job>,
    review: &StoredReview,
    cause: &kchess_contracts::CoreError,
) {
    let search_aborted = lock(&s.state)
        .search
        .as_ref()
        .is_some_and(|(_, token)| token.is_cancelled())
        && s.engine.healthy();
    let interrupted = job.cancelled.load(Ordering::SeqCst) || cause.aborted || search_aborted;
    if interrupted {
        host_log(
            s,
            Level::Debug,
            &format!("Review interrupted: {} {cause}", job.key),
        );
        if review.evals.iter().any(Option::is_some)
            && let Err(saved) = publish(s, job, review.clone()).await
        {
            host_log(
                s,
                Level::Warn,
                &format!("Review save failed: {} {saved}", job.key),
            );
        }
        if !job.cancelled.load(Ordering::SeqCst)
            && !job.background.load(Ordering::SeqCst)
            && host_of(s).is_some()
        {
            lock(&s.state).ask_again(job);
        }
    } else {
        host_log(
            s,
            Level::Warn,
            &format!(
                "Review failed: {} {} {cause}",
                job.key,
                job.game_id.clone().unwrap_or_default()
            ),
        );
        {
            let mut state = lock(&s.state);
            if !state.not_starting.contains(&reviewer_of(job)) {
                state.skipped.insert(job.skipped_as().clone());
            }
        }
        if !job.background.load(Ordering::SeqCst) {
            lock(&s.state).failed = Some(ReviewFailure {
                key: job.key.clone(),
                message: if cause.message.is_empty() {
                    kchess_contracts::said::STOCKFISH_COULD_NOT_REVIEW_THIS_GAME
                } else {
                    cause.said.clone()
                },
            });
            send_status(s);
        }
        close_engine(s);
        if review.evals.iter().any(Option::is_some)
            && let Err(saved) = publish(s, job, review.clone()).await
        {
            host_log(
                s,
                Level::Warn,
                &format!("Review save failed: {} {saved}", job.key),
            );
        }
    }
}

pub(super) async fn run_job(
    s: &Arc<Shared>,
    job: &Arc<Job>,
    review: &mut StoredReview,
) -> Result<bool> {
    let mut asking = Box::pin(lichess_analysis(s, job));
    let mut answered = false;
    let ended = {
        let mut local = Box::pin(review_locally(s, job, review));
        loop {
            tokio::select! {
                biased;
                found = &mut asking, if !answered => {
                    answered = true;
                    if let Some(matched) = found {
                        job.answered.cancel();
                        let (published, _stopped) =
                            tokio::join!(publish(s, job, matched), &mut local);
                        lock(&s.state)
                            .asked
                            .retain(|queued| !Arc::ptr_eq(queued, job));
                        return published.map(|()| true);
                    }
                }
                ended = &mut local => break ended,
            }
        }
    };
    let worth_waiting = match &ended {
        Ok(finished) => *finished,
        Err(cause) => !cause.aborted && !job.cancelled.load(Ordering::SeqCst),
    };
    if !answered
        && worth_waiting
        && let Some(matched) = unless_wanted_elsewhere(s, job, asking).await?
    {
        return publish(s, job, matched).await.map(|()| true);
    }
    let cancelled = job.cancelled.load(Ordering::SeqCst);
    if matches!(ended, Ok(true)) && !review.complete && !cancelled {
        left_incomplete(s, job);
    }
    ended
}

async fn unless_wanted_elsewhere(
    s: &Arc<Shared>,
    job: &Job,
    mut asking: impl Future<Output = Option<StoredReview>> + Unpin,
) -> Result<Option<StoredReview>> {
    show_no_progress(s);
    loop {
        tokio::select! {
            biased;
            found = &mut asking => return Ok(found),
            () = s.changed.notified() => {
                if should_yield(s, job).await? {
                    return Ok(None);
                }
            }
        }
    }
}

async fn review_locally(
    s: &Arc<Shared>,
    job: &Arc<Job>,
    review: &mut StoredReview,
) -> Result<bool> {
    let total = job.positions.len();
    let previous_game = review.game_id.take();
    review.game_id = job.game_id.clone().or(previous_game);
    while review.evals.len() < total {
        review.evals.push(None);
    }
    let Some(host) = host_of(s) else {
        return Ok(false);
    };
    let settings = host.settings().await?;
    if job.cancelled.load(Ordering::SeqCst) || host_of(s).is_none() {
        return Ok(false);
    }
    if let Some(variant) = job.variant {
        review.variant = Some(variant.into());
    }
    let opened = open_engine(s, &settings.engine_path, job.variant, &job.cancelled).await;
    noted(s, job, opened.as_ref().err());
    let target = opened?;
    if review.engine.as_deref() != Some(target.key.as_str()) {
        review.engine = Some(target.key.clone());
        review.complete = false;
        review.evals = vec![None; total];
    }
    target.uci.write("ucinewgame")?;
    let judged = tablebase_evals(s, job).await;
    let passes: Vec<(u32, u64)> = if job.background.load(Ordering::SeqCst) {
        vec![(FULL_DEPTH, FULL_MS)]
    } else {
        vec![(QUICK_DEPTH, QUICK_MS), (FULL_DEPTH, FULL_MS)]
    };
    let mut unpublished = true;
    for (depth, ms) in passes {
        let mut since_save = 0usize;
        for index in 0..total {
            let known = review.evals[index].clone();
            if let Some(settled) = settled(job, &judged, index) {
                unpublished |= known.as_ref() != Some(&settled);
                review.evals[index] = Some(settled);
            } else if !has_score(known.as_ref())
                || known.as_ref().and_then(|known| known.depth).unwrap_or(0.0) < f64::from(depth)
            {
                if should_yield(s, job).await? {
                    publish(s, job, review.clone()).await?;
                    if !job.cancelled.load(Ordering::SeqCst)
                        && !job.background.load(Ordering::SeqCst)
                    {
                        lock(&s.state).ask_again(job);
                    }
                    return Ok(false);
                }
                let score = search(s, &target, job, index, depth, ms).await?;
                if has_score(Some(&score)) {
                    unpublished |= known.as_ref() != Some(&score);
                    review.evals[index] = Some(score);
                }
                since_save += 1;
            }
            lock(&s.state).progress = Some(ReviewProgress {
                key: job.key.clone(),
                game_id: job.game_id.clone(),
                done: index + 1,
                total,
                background: job.background.load(Ordering::SeqCst),
            });
            send_status(s);
            reported(job, index + 1, total);
            if unpublished && (depth == QUICK_DEPTH || since_save >= SAVE_EVERY) {
                publish(s, job, review.clone()).await?;
                unpublished = false;
                since_save = 0;
            }
        }
    }
    review.complete = review
        .evals
        .iter()
        .all(|eval| eval.as_ref().is_some_and(|eval| has_score(Some(eval))));
    publish(s, job, review.clone()).await?;
    Ok(true)
}

pub(super) async fn lichess_analysis(s: &Shared, job: &Job) -> Option<StoredReview> {
    if job.background.load(Ordering::SeqCst) || job.cancelled.load(Ordering::SeqCst) {
        return None;
    }
    let (Some(game), Some(account), Some(host)) =
        (job.game_id.as_ref(), job.account.as_ref(), host_of(s))
    else {
        return None;
    };
    if job.variant.is_some() || kchess_domain::chesscom::username_of(account).is_some() {
        return None;
    }
    let batch = lock(&s.state)
        .lookup
        .as_ref()
        .and_then(|lookup| lookup.asking_about(game));
    if let Some(ended) = batch {
        ended.cancelled().await;
        let saved = s.storage.read_review(&job.key).await.ok().flatten();
        return saved.filter(|review| review.complete && review.source == ReviewSource::Lichess);
    }
    let found = match host
        .fetch_lichess(account, std::slice::from_ref(game))
        .await
    {
        Ok(found) => found,
        Err(cause) => {
            host_log(
                s,
                Level::Debug,
                &format!("Lichess review fetch failed: {game} {cause}"),
            );
            Vec::new()
        }
    };
    found.into_iter().find(|found| found.key == job.key)
}

pub(super) fn left_incomplete(s: &Shared, job: &Job) {
    let mut state = lock(&s.state);
    state.skipped.insert(job.skipped_as().clone());
    if !job.background.load(Ordering::SeqCst) {
        state.failed = Some(ReviewFailure {
            key: job.key.clone(),
            message: kchess_contracts::said::THE_ENGINE_GAVE_NO_SCORE_FOR_SOME_POSITIONS,
        });
        drop(state);
        send_status(s);
    }
}
