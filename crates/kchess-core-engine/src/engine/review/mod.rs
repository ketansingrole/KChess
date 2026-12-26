mod background;
mod pump;
mod request;
mod run;
mod scores;
mod search;
mod service;
mod store;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use kchess_domain::replay::ReplayedPosition;
use kchess_domain::variant::Variant;
use tokio::sync::{Notify, watch};
use tokio::task::AbortHandle;
use tokio_util::sync::CancellationToken;

use super::EngineContext;
use super::slot::EngineSlot;
use crate::store::reviews::GameToReview;
use crate::tasks::lock;
use kchess_contracts::error::Result;

const QUICK_DEPTH: u32 = 10;
pub(crate) const FULL_DEPTH: u32 = 18;
const QUICK_MS: u64 = 400;
const FULL_MS: u64 = 5_000;
const SAVE_EVERY: usize = 6;
const RECHECK_MS: u64 = 30_000;
const IDLE: Duration = Duration::from_secs(60);
const RECENT_MS: i64 = 30 * 86_400_000;
const PV_LENGTH: usize = 10;

#[derive(Debug, Clone, PartialEq)]
pub struct ReviewSettings {
    pub review_auto: ReviewAuto,
    pub review_on_battery: bool,
    pub engine_path: String,
}

use kchess_contracts::types::ReviewAuto;
pub use kchess_contracts::types::{
    ReviewCurrent as ReviewProgress, ReviewEval, ReviewFailure, ReviewPause as Pause,
    ReviewRequest, ReviewRequestFields, ReviewStatus, ReviewUpdate, StoredReview,
};

pub use store::ReviewStore;

pub trait ReviewHost: Send + Sync + 'static {
    fn settings(&self) -> BoxFuture<'_, Result<ReviewSettings>>;
    fn accounts(&self) -> BoxFuture<'_, Result<Vec<String>>>;
    fn busy(&self) -> Option<Pause>;
    fn fetch_lichess(
        &self,
        account: &str,
        ids: &[String],
    ) -> BoxFuture<'_, Result<Vec<StoredReview>>>;
    fn update(&self, update: ReviewUpdate);
    fn status(&self, status: ReviewStatus);
}

struct Job {
    key: String,
    variant: Option<Variant>,
    fen: String,
    moves: Vec<String>,
    positions: Vec<ReplayedPosition>,
    prefixes: Vec<String>,
    game_id: Option<String>,
    account: Option<String>,
    background: AtomicBool,
    cancelled: AtomicBool,
    discarded: AtomicBool,
    answered: CancellationToken,
    scored: AtomicBool,
    requested: AtomicU64,
    listing: Mutex<Option<run::Listing>>,
}

impl Job {
    fn requested(&self) -> u64 {
        self.requested.load(Ordering::SeqCst)
    }

    fn skipped_as(&self) -> &String {
        self.game_id.as_ref().unwrap_or(&self.key)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Reviewer {
    Stockfish,
    FairyStockfish,
}

impl Reviewer {
    fn of(variant: Variant) -> Reviewer {
        if variant.fairy_name().is_some() {
            Reviewer::FairyStockfish
        } else {
            Reviewer::Stockfish
        }
    }
}

#[derive(Default)]
struct State {
    host: Option<Arc<dyn ReviewHost>>,
    asked: Vec<Arc<Job>>,
    pending: Vec<Arc<Job>>,
    review_epoch: u64,
    request_seq: u64,
    running: Option<Arc<Job>>,
    progress: Option<ReviewProgress>,
    paused: Option<Pause>,
    waiting_background: usize,
    failed: Option<ReviewFailure>,
    cancelled: Option<String>,
    skipped: HashSet<String>,
    not_starting: HashSet<Reviewer>,
    pumping: bool,
    recheck: Option<AbortHandle>,
    lookup: Option<background::Lookup>,
    search: Option<(u64, CancellationToken)>,
    search_ticket: u64,
}

impl State {
    fn ask_again(&mut self, job: &Arc<Job>) {
        let requested = job.requested();
        let older = |other: &Arc<Job>| other.requested() < requested;
        let at = self.asked.iter().position(older);
        self.asked
            .insert(at.unwrap_or(self.asked.len()), Arc::clone(job));
    }
}

struct Shared {
    ctx: EngineContext,
    tablebases: std::sync::OnceLock<crate::tablebase::Tablebases>,
    jobs: std::sync::OnceLock<crate::jobs::Jobs>,
    engine: Arc<EngineSlot>,
    storage: ReviewStore,
    state: Mutex<State>,
    idle_tx: watch::Sender<bool>,
    changed: Notify,
}

struct PendingReview {
    shared: Arc<Shared>,
    requested: u64,
}

impl Drop for PendingReview {
    fn drop(&mut self) {
        lock(&self.shared.state)
            .pending
            .retain(|job| job.requested() != self.requested);
    }
}

#[derive(Clone)]
pub struct Reviews {
    shared: Arc<Shared>,
}
