use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use kchess_contracts::types::ReviewSource;
use kchess_domain::replay::replay_positions_in;
use kchess_domain::variant::Variant;
use tokio::sync::{Notify, watch};

use super::pump::{close_engine_locked, kick, review_status_of, schedule_recheck, send_status};
use super::request::{account_in, empty_review, fairy_key, job_for, review_key};
use super::run::listed;
use super::{
    EngineSlot, IDLE, PendingReview, ReviewHost, ReviewRequest, ReviewStatus, ReviewStore, Reviews,
    Shared, State, StoredReview,
};
use crate::engine::{EngineContext, clear_timer};
use crate::host::Level;
use crate::store::Database;
use crate::tasks::lock;
use kchess_contracts::error::Result;

impl Reviews {
    pub fn new(ctx: EngineContext, database: Arc<Database>) -> Reviews {
        let storage = ReviewStore::new(database);
        let (idle_tx, _) = watch::channel(true);
        Reviews {
            shared: Arc::new(Shared {
                engine: EngineSlot::new(ctx.clone(), IDLE),
                tablebases: std::sync::OnceLock::new(),
                jobs: std::sync::OnceLock::new(),
                ctx,
                storage,
                state: Mutex::new(State::default()),
                idle_tx,
                changed: Notify::new(),
            }),
        }
    }

    pub fn use_tablebases(&self, tablebases: crate::tablebase::Tablebases) {
        if self.shared.tablebases.set(tablebases).is_err() {
            self.shared
                .ctx
                .host
                .log(Level::Warn, "review", "The tablebases were set twice.");
        }
    }

    pub fn use_jobs(&self, jobs: crate::jobs::Jobs) {
        if self.shared.jobs.set(jobs).is_err() {
            self.shared
                .ctx
                .host
                .log(Level::Warn, "review", "The jobs list was set twice.");
        }
    }

    pub fn setup_reviews(&self, host: Arc<dyn ReviewHost>) {
        lock(&self.shared.state).host = Some(host);
        schedule_recheck(&self.shared, 10_000);
    }

    pub fn review_status(&self) -> ReviewStatus {
        review_status_of(&self.shared)
    }

    pub async fn get_review(
        &self,
        fen: &str,
        moves: &[String],
        variant: Option<Variant>,
    ) -> Result<Option<StoredReview>> {
        let variant = fairy_key(variant);
        let positions = replay_positions_in(variant, fen, moves);
        if positions.is_empty() {
            return Ok(None);
        }
        let upto = (positions.len() - 1).min(moves.len());
        let key = review_key(&positions[0].fen, &moves[..upto], variant);
        self.shared.storage.read_review(&key).await
    }

    pub async fn request_review(&self, request: ReviewRequest) -> Result<Option<StoredReview>> {
        let s = &self.shared;
        let (requested, epoch) = {
            let mut state = lock(&s.state);
            state.request_seq += 1;
            (state.request_seq, state.review_epoch)
        };
        let Some(job) = job_for(&request, false, requested)? else {
            return Ok(None);
        };
        let job = Arc::new(job);
        lock(&s.state).pending.push(Arc::clone(&job));
        let _pending = PendingReview {
            shared: Arc::clone(s),
            requested,
        };
        let current =
            || !job.cancelled.load(Ordering::SeqCst) && lock(&s.state).review_epoch == epoch;
        if let Some(account) = &job.account
            && !s.storage.has_account(account).await?
        {
            return Ok(None);
        }
        let cached = s.storage.read_review(&job.key).await?;
        if !current() {
            return Ok(None);
        }
        let stored = match &job.game_id {
            Some(game) => {
                let mut base = cached.unwrap_or_else(|| empty_review(&job));
                base.game_id = Some(game.clone());
                match s.storage.write_review_if(base, &current).await? {
                    Some(update) => Some(update.review),
                    None => return Ok(None),
                }
            }
            None => cached,
        };
        if let Some(review) = &stored
            && review.complete
            && review.source == ReviewSource::Lichess
        {
            return Ok(Some(review.clone()));
        }
        let key = job.key.clone();
        {
            let mut state = lock(&s.state);
            if state.review_epoch != epoch || job.cancelled.load(Ordering::SeqCst) {
                return Ok(stored);
            }
            if let Some(running) = state
                .running
                .clone()
                .filter(|running| running.key == key && !running.cancelled.load(Ordering::SeqCst))
            {
                running.requested.store(requested, Ordering::SeqCst);
                running.background.store(false, Ordering::SeqCst);
                return Ok(stored);
            }
            if let Some(queued) = state.asked.iter().position(|other| other.key == key) {
                state.asked.remove(queued);
            }
            listed(s, &job);
            state.asked.insert(0, Arc::clone(&job));
            state.skipped.remove(job.skipped_as());
            if state.cancelled.as_ref() == Some(&key) {
                state.cancelled = None;
            }
            if state
                .failed
                .as_ref()
                .is_some_and(|failed| failed.key == key)
            {
                state.failed = None;
            }
        }
        s.changed.notify_one();
        send_status(s);
        kick(s);
        Ok(stored)
    }

    pub fn cancel_review(&self, key: &str) {
        cancel_key(&self.shared, key);
    }

    pub fn discard_account_reviews(&self, accounts: &[String]) {
        let names: HashSet<String> = accounts
            .iter()
            .map(|account| account.to_lowercase())
            .collect();
        {
            let mut state = lock(&self.shared.state);
            state.review_epoch += 1;
            state.lookup = None;
            for job in state.pending.iter().filter(|job| account_in(job, &names)) {
                job.cancelled.store(true, Ordering::SeqCst);
                job.discarded.store(true, Ordering::SeqCst);
            }
            state.asked.retain(|job| !account_in(job, &names));
            if let Some(running) = state.running.clone()
                && account_in(&running, &names)
            {
                running.cancelled.store(true, Ordering::SeqCst);
                running.discarded.store(true, Ordering::SeqCst);
                if let Some((_, token)) = &state.search {
                    token.cancel();
                }
            }
        }
        self.shared.changed.notify_one();
        send_status(&self.shared);
    }

    pub fn reviews_changed(&self) {
        kick(&self.shared);
    }

    #[doc(hidden)]
    pub fn restart_review_engine(&self) {
        let stopped = {
            let mut state = lock(&self.shared.state);
            let stopped = state
                .running
                .clone()
                .filter(|running| !running.scored.load(Ordering::SeqCst))
                .inspect(|running| running.cancelled.store(true, Ordering::SeqCst));
            close_engine_locked(&self.shared, &state);
            let asked = stopped.filter(|job| !job.background.load(Ordering::SeqCst));
            if let Some(job) = &asked {
                state.cancelled = Some(job.key.clone());
            }
            asked.is_some()
        };
        self.shared.changed.notify_one();
        if stopped {
            send_status(&self.shared);
        }
    }

    #[doc(hidden)]
    pub fn retry_skipped_reviews(&self) {
        let mut state = lock(&self.shared.state);
        state.skipped.clear();
        state.not_starting.clear();
    }

    pub async fn stop_reviews(&self) {
        let s = &self.shared;
        {
            let mut state = lock(&s.state);
            state.review_epoch += 1;
            state.lookup = None;
            state.asked.clear();
            for job in &state.pending {
                job.cancelled.store(true, Ordering::SeqCst);
            }
            if let Some(running) = &state.running {
                running.cancelled.store(true, Ordering::SeqCst);
            }
            clear_timer(&mut state.recheck);
            close_engine_locked(s, &state);
            state.host = None;
        }
        s.changed.notify_one();
        let mut idle = s.idle_tx.subscribe();
        let _ = idle.wait_for(|idle| *idle).await;
        s.engine.close();
        let mut state = lock(&s.state);
        state.skipped.clear();
        state.progress = None;
        state.paused = None;
        state.failed = None;
        state.waiting_background = 0;
    }
}

pub(super) fn cancel_key(s: &Shared, key: &str) {
    {
        let mut state = lock(&s.state);
        let mut stopped = false;
        for job in state.pending.iter().filter(|job| job.key == key) {
            job.cancelled.store(true, Ordering::SeqCst);
            stopped = true;
        }
        let asked = state.asked.len();
        state.asked.retain(|job| job.key != key);
        stopped |= state.asked.len() != asked;
        if let Some(running) = state.running.clone()
            && running.key == key
        {
            running.cancelled.store(true, Ordering::SeqCst);
            stopped = true;
            if let Some((_, token)) = &state.search {
                token.cancel();
            }
        }
        if stopped {
            state.cancelled = Some(key.to_string());
        }
    }
    s.changed.notify_one();
    send_status(s);
}
