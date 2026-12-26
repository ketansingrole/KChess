use kchess_contracts::CoreEvent;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use futures_util::future::BoxFuture;

use tokio_util::sync::CancellationToken;

use super::analysis::Analysis;
use super::managed::{EngineGuard, EngineHandoff};
use super::review::{
    Pause, ReviewHost, ReviewSettings, ReviewStatus, ReviewUpdate, Reviews, StoredReview,
};
use super::scheduler::Power;
use super::search::Search;
use super::uci::EngineHub;
use crate::capabilities::Capabilities;
use crate::host::Host;
use crate::store::{Database, chesscom, games};
use kchess_contracts::error::Result;

const REFRESH_EVERY: Duration = Duration::from_secs(15);

const COMPUTER_GAME_GOES_ON_MS: i64 = 60_000;

pub(crate) type PowerReader = Arc<dyn Fn() -> bool + Send + Sync>;

pub struct Battery {
    value: AtomicBool,
    refreshing: AtomicBool,
    stopped: CancellationToken,
    read: PowerReader,
}

impl Battery {
    pub fn new() -> Arc<Battery> {
        Battery::reading(Arc::new(crate::power::on_battery))
    }

    pub(crate) fn reading(read: PowerReader) -> Arc<Battery> {
        Arc::new(Battery {
            value: AtomicBool::new(false),
            refreshing: AtomicBool::new(false),
            stopped: CancellationToken::new(),
            read,
        })
    }

    pub(crate) fn value(&self) -> bool {
        self.value.load(Ordering::SeqCst)
    }

    pub fn refresh(self: &Arc<Self>) {
        if self.stopped.is_cancelled() || self.refreshing.swap(true, Ordering::SeqCst) {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            self.refreshing.store(false, Ordering::SeqCst);
            return;
        };
        let battery = Arc::clone(self);
        runtime.spawn_blocking(move || {
            battery.value.store((battery.read)(), Ordering::SeqCst);
            battery.refreshing.store(false, Ordering::SeqCst);
        });
    }

    pub fn start_refreshing(self: &Arc<Self>) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let weak: Weak<Battery> = Arc::downgrade(self);
        let stopped = self.stopped.clone();
        crate::tasks::spawn_on(&runtime, async move {
            loop {
                tokio::select! {
                    () = stopped.cancelled() => return,
                    () = tokio::time::sleep(REFRESH_EVERY) => {}
                }
                let Some(battery) = weak.upgrade() else {
                    return;
                };
                battery.refresh();
            }
        });
    }

    pub fn close(&self) {
        self.stopped.cancel();
    }
}

impl Drop for Battery {
    fn drop(&mut self) {
        self.stopped.cancel();
    }
}

impl Power for Arc<Battery> {
    fn on_battery(&self) -> bool {
        self.value()
    }

    fn refresh(&self) {
        Battery::refresh(self);
    }
}

pub type FetchLichess =
    Arc<dyn Fn(String, Vec<String>) -> BoxFuture<'static, Result<Vec<StoredReview>>> + Send + Sync>;

pub struct ReviewBridge {
    pub database: Arc<Database>,
    pub host: Arc<dyn Host>,
    pub capabilities: Arc<Capabilities>,
    pub fetch_lichess: FetchLichess,
    pub search: Search,
    pub analysis: Analysis,
    pub online: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl ReviewHost for ReviewBridge {
    fn settings(&self) -> BoxFuture<'_, Result<ReviewSettings>> {
        Box::pin(async move {
            let settings = self
                .database
                .read_async(|ctx| games::get_settings(ctx.db))
                .await?
                .into_inner()
                .core;
            Ok(ReviewSettings {
                review_auto: settings.review_auto,
                review_on_battery: settings.review_on_battery,
                engine_path: settings.engine_path,
            })
        })
    }

    fn accounts(&self) -> BoxFuture<'_, Result<Vec<String>>> {
        Box::pin(async move {
            let data = self
                .database
                .read_async(|ctx| games::load_app_data(ctx.db))
                .await?;
            let mut own: Vec<String> = data
                .accounts
                .iter()
                .filter(|account| account.connected)
                .map(|account| account.username.clone())
                .collect();
            if own.is_empty() {
                own.extend(
                    data.accounts
                        .into_iter()
                        .take(1)
                        .map(|account| account.username),
                );
            }
            let chesscom = self
                .database
                .read_async(|ctx| chesscom::accounts(ctx.db))
                .await?;
            own.extend(
                chesscom
                    .iter()
                    .map(|row| kchess_domain::chesscom::account_of(&row.username)),
            );
            Ok(own)
        })
    }

    fn busy(&self) -> Option<Pause> {
        if (self.online)() {
            Some(Pause::Online)
        } else if self.analysis.analysis_running()
            || self.search.computer_playing(COMPUTER_GAME_GOES_ON_MS)
        {
            Some(Pause::Engine)
        } else {
            None
        }
    }

    fn fetch_lichess(
        &self,
        account: &str,
        ids: &[String],
    ) -> BoxFuture<'_, Result<Vec<StoredReview>>> {
        (self.fetch_lichess)(account.to_string(), ids.to_vec())
    }

    fn update(&self, update: ReviewUpdate) {
        self.emit(CoreEvent::ReviewUpdate(Box::new(update)));
    }

    fn status(&self, status: ReviewStatus) {
        self.emit(CoreEvent::ReviewStatus(status));
    }
}

impl ReviewBridge {
    fn emit(&self, event: CoreEvent) {
        self.host.emit(event);
    }
}

pub const SETTLE_DEADLINE: Duration = super::uci::EXIT_DEADLINE;

pub struct EngineOwners {
    pub hub: Arc<EngineHub>,
    pub search: Search,
    pub analysis: Analysis,
    pub reviews: Reviews,
}

impl EngineHandoff for EngineOwners {
    fn suspend(&self) -> Pin<Box<dyn Future<Output = Result<EngineGuard>> + Send + '_>> {
        Box::pin(async move {
            let hold = self
                .hub
                .suspend(|| super::stop_engines(&self.search, &self.analysis, &self.reviews, true))
                .await?;
            let _ = tokio::time::timeout(SETTLE_DEADLINE, self.analysis.settled()).await;
            Ok(Box::new(hold) as EngineGuard)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use tokio::time::Instant;

    #[tokio::test(start_paused = true)]
    async fn the_battery_is_read_again_every_refresh_interval_until_closed() {
        let (read, mut reads) = tokio::sync::mpsc::unbounded_channel();
        let battery = Battery::reading(Arc::new(move || {
            read.send(Instant::now()).ok();
            true
        }));
        let started = Instant::now();
        battery.start_refreshing();

        let first = reads.recv().await.unwrap();
        assert_eq!(first - started, REFRESH_EVERY);
        let second = reads.recv().await.unwrap();
        assert_eq!(second - first, REFRESH_EVERY);

        battery.close();
        let after_close = tokio::time::timeout(REFRESH_EVERY * 2, reads.recv()).await;
        assert!(after_close.is_err(), "no read once closed");
    }
}
