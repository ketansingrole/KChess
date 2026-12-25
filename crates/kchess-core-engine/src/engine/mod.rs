use std::sync::Arc;
use std::time::Duration;

use tokio::process::Command;
use tokio::task::AbortHandle;

use crate::host::Host;
use kchess_contracts::error::Result;
use scheduler::{Priority, Scheduler};
use status::{EngineLocations, EngineStatus, engine_command};
use uci::{EngineHub, UciController};

pub mod analysis;
pub mod bridge;
pub(crate) mod job;
pub mod managed;
pub mod provider;
pub mod review;
pub mod scheduler;
pub mod search;
pub(crate) mod slot;
pub mod status;
pub mod uci;

pub(crate) type CommandFactory = Arc<dyn Fn(&EngineStatus) -> Command + Send + Sync>;

#[derive(Clone)]
pub struct EngineContext {
    pub host: Arc<dyn Host>,
    pub hub: Arc<EngineHub>,
    pub scheduler: Arc<Scheduler>,
    pub locations: Arc<EngineLocations>,
    pub command: CommandFactory,
}

impl EngineContext {
    pub fn new(
        host: Arc<dyn Host>,
        hub: Arc<EngineHub>,
        scheduler: Arc<Scheduler>,
        locations: EngineLocations,
    ) -> EngineContext {
        let locations = Arc::new(locations);
        let for_factory = Arc::clone(&locations);
        EngineContext {
            host,
            hub,
            scheduler,
            locations,
            command: Arc::new(move |status| engine_command(&for_factory, status)),
        }
    }

    pub(crate) async fn lease<T>(
        &self,
        priority: Priority,
        token: &tokio_util::sync::CancellationToken,
        work: impl std::future::Future<Output = Result<T>>,
    ) -> Result<T> {
        self.scheduler.with_lease(priority, token, work).await
    }

    pub(crate) fn spawn(&self, status: &EngineStatus) -> Result<UciController> {
        self.hub.assert_available()?;
        UciController::start(&self.hub, (self.command)(status), uci::DEFAULT_DEADLINE)
    }
}

pub fn stop_engines(
    search: &search::Search,
    analysis: &analysis::Analysis,
    reviews: &review::Reviews,
    close: bool,
) {
    search.stop_engine(close);
    analysis.stop_analysis(close);
    reviews.restart_review_engine();
    if close {
        reviews.retry_skipped_reviews();
    }
}

pub(crate) fn after(ms: u64, action: impl FnOnce() + Send + 'static) -> Option<AbortHandle> {
    let runtime = tokio::runtime::Handle::try_current().ok()?;
    let task = crate::tasks::spawn_on(&runtime, async move {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        action();
    });
    Some(task.abort_handle())
}

pub(crate) fn replace_timer(slot: &mut Option<AbortHandle>, next: Option<AbortHandle>) {
    if let Some(old) = slot.take() {
        old.abort();
    }
    *slot = next;
}

pub(crate) fn clear_timer(slot: &mut Option<AbortHandle>) {
    replace_timer(slot, None);
}

pub(crate) fn random_unit() -> f64 {
    let mut bytes = [0u8; 8];
    let filled = getrandom::fill(&mut bytes).is_ok();
    let bits = if filled {
        u64::from_le_bytes(bytes)
    } else {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos()),
        )
        .unwrap_or(0)
    };
    (bits >> 11) as f64 / (1u64 << 53) as f64
}
