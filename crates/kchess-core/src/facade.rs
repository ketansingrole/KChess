use kchess_contracts::CoreEvent;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use kchess_contracts::core_api::{Assist, CoreApi};
use kchess_contracts::types::{
    AppData, Assistance, CoreSettingsFields, ProfileArea, ProfileChange, Settings,
};
use std::sync::Arc;

use crate::core::Core;
use crate::host::{Host, Level};
use crate::store::{self, import};
use crate::tasks::lock;
use kchess_contracts::error::{CoreError, Result};

mod accounts;
mod ai;
mod chesscom;
mod engine;
mod gamedb;
mod games;
mod library;
mod lichess_engines;
mod online;
mod puzzles;
mod settings;
mod social;
mod spectate;
mod studies;
mod system;
mod teams;
pub(crate) mod tournaments;
mod voice;

pub(crate) const CLOSED: kchess_contracts::said::Said =
    kchess_contracts::said::THE_KCHESS_CORE_IS_CLOSED;

pub(crate) struct GatedHost {
    inner: Arc<dyn Host>,
    closed: Arc<AtomicBool>,
    connectivity: Arc<crate::connectivity::Connectivity>,
    jobs: crate::jobs::Jobs,
}

impl GatedHost {
    pub(crate) fn new(
        inner: Arc<dyn Host>,
        closed: Arc<AtomicBool>,
        connectivity: Arc<crate::connectivity::Connectivity>,
        jobs: crate::jobs::Jobs,
    ) -> GatedHost {
        GatedHost {
            inner,
            closed,
            connectivity,
            jobs,
        }
    }
}

impl Host for GatedHost {
    fn log(&self, level: Level, scope: &str, message: &str) {
        self.inner.log(level, scope, message);
    }

    fn emit(&self, event: CoreEvent) {
        if let Some(detail) = kchess_contracts::types::JobDetail::of(&event) {
            self.jobs.describe(&detail);
        }
        if matches!(event, CoreEvent::HostRequest(_)) || !self.closed.load(Ordering::SeqCst) {
            self.inner.emit(event);
        }
    }

    fn emit_to(&self, connection: u64, event: CoreEvent) {
        if matches!(event, CoreEvent::HostRequest(_)) || !self.closed.load(Ordering::SeqCst) {
            self.inner.emit_to(connection, event);
        }
    }
    fn transport(&self) -> Option<Arc<dyn crate::net::Transport>> {
        self.inner.transport()
    }

    fn connectivity(&self) -> Option<Arc<crate::connectivity::Connectivity>> {
        Some(Arc::clone(&self.connectivity))
    }
}

impl CoreApi for Core {
    fn assistance(&self) -> Assistance {
        self.services.online().assistance()
    }

    fn refused_arguments(&self, method: &str, cause: &str) {
        self.host.log(
            Level::Warn,
            "core",
            &format!("Invalid method arguments: {method} {cause}"),
        );
    }

    fn failed(&self, method: &str, cause: &CoreError) {
        if cause.detail.is_some() {
            self.host
                .log(Level::Warn, "core", &format!("{method} failed: {cause:#}"));
        }
    }

    fn changed(&self, areas: &'static [ProfileArea]) {
        if areas
            .iter()
            .any(|area| matches!(area, ProfileArea::LichessGames | ProfileArea::Accounts))
        {
            self.reviews.reviews_changed();
        }
        if areas.contains(&ProfileArea::Accounts) {
            let online = self.services.online().clone();
            let host = Arc::clone(&self.host);
            let Ok(runtime) = tokio::runtime::Handle::try_current() else {
                return;
            };
            crate::tasks::spawn_on(&runtime, async move {
                if let Err(cause) = online.watch_accounts().await {
                    host.log(
                        Level::Warn,
                        "online",
                        &format!("The accounts to watch could not be read: {}", cause.message),
                    );
                }
            });
        }
        if areas.contains(&ProfileArea::Tournaments) {
            self.sync_arenas_later();
        }
        self.host.emit(CoreEvent::ProfileChanged(ProfileChange {
            areas: areas.to_vec(),
            origin: crate::connection::current_or_app(),
        }));
    }
}

impl Core {
    pub(crate) async fn ensure_migrated(&self) -> Result<()> {
        let migration = Migration {
            capabilities: Arc::clone(&self.capabilities),
            database: Arc::clone(&self.database),
            running: Arc::clone(&self.migrating),
        };
        self.migrated
            .get_or_try_init(|| async {
                self.tracker
                    .spawn(migration.run())
                    .await
                    .unwrap_or_else(|_| {
                        Err(CoreError::new(
                            kchess_contracts::said::THE_PROFILE_IMPORT_STOPPED,
                        ))
                    })
            })
            .await
            .map(|_| ())
    }

    pub(crate) async fn get_settings(&self) -> Result<Settings> {
        self.database
            .read_async(|ctx| store::games::get_settings(ctx.db))
            .await
    }

    pub(crate) async fn app_data(&self) -> Result<AppData> {
        self.database
            .read_async(|ctx| store::games::load_app_data(ctx.db))
            .await
    }

    pub(crate) async fn connected_accounts(&self, username: Option<&str>) -> Result<Vec<String>> {
        let accounts = self.services.lichess().connected_accounts().await?;
        Ok(accounts
            .into_iter()
            .filter(|name| {
                username.is_none_or(|wanted| name.to_lowercase() == wanted.to_lowercase())
            })
            .collect())
    }

    pub(crate) async fn end_sessions(&self, username: Option<&str>) -> Result<Vec<String>> {
        let accounts = self.connected_accounts(username).await?;
        self.services
            .online()
            .logout(username.is_some().then_some(accounts.as_slice()));
        self.end_account_work(&accounts, true).await?;
        Ok(accounts)
    }

    pub(crate) async fn end_account_work(
        &self,
        accounts: &[String],
        signed_out: bool,
    ) -> Result<()> {
        let lichess = self.services.lichess();
        if signed_out {
            lichess.invalidate_login(accounts);
        } else {
            lichess.cancel_account_syncs(accounts);
        }
        self.reviews.discard_account_reviews(accounts);
        self.usage.flush().await;
        self.services.forget_usage(accounts);
        for name in accounts {
            self.services.online().challenges().forget(name);
        }
        self.forget_tournaments_of(accounts.to_vec()).await
    }

    pub(crate) async fn sign_out(&self, username: Option<String>) -> Result<AppData> {
        self.end_sessions(username.as_deref()).await?;
        self.services
            .lichess()
            .revoke_logins(username.as_ref().map(std::slice::from_ref))
            .await;
        self.logout_accounts(username.as_deref()).await
    }

    pub(crate) async fn forget_tournaments_of(&self, accounts: Vec<String>) -> Result<()> {
        self.database
            .write_async(move |ctx| {
                store::library::forget_tournaments_of(ctx.host, ctx.db, &accounts)
            })
            .await?;
        self.sync_arenas().await
    }

    pub(crate) async fn persist_settings(&self, settings: Settings) -> Result<Settings> {
        let previous = self.get_settings().await?;
        let engines =
            |core: &CoreSettingsFields| [core.engine_path.clone(), core.second_engine_path.clone()];
        let known = engines(&previous.core);
        let untrusted = engines(&settings.core).iter().any(|path| {
            !path.is_empty()
                && !known.contains(path)
                && !self.search.is_trusted_engine_path(&PathBuf::from(path))
        });
        if untrusted {
            return Err(CoreError::new(
                kchess_contracts::said::CHOOSE_THE_STOCKFISH_EXECUTABLE_WITH_THE_FILE,
            ));
        }
        let saved = self
            .database
            .write_async(move |ctx| store::games::save_settings(ctx.db, &settings))
            .await?;
        if previous.core.engine_path != saved.core.engine_path {
            crate::engine::stop_engines(&self.search, &self.analysis, &self.reviews, true);
            self.provider.restart_engine();
        } else if previous.core.second_engine_path != saved.core.second_engine_path {
            self.analysis.stop_analysis(true);
        }
        self.host.emit(CoreEvent::SettingsSaved(saved.core()));
        self.reviews.reviews_changed();
        Ok(saved)
    }

    pub(crate) fn assistance_allowed(&self, gate: Assist) -> Result<()> {
        match self.services.online().assistance() {
            Assistance::Allowed => Ok(()),
            why => Err(gate.refused(why)),
        }
    }

    pub(crate) async fn is_connected(&self, name: &str) -> Result<bool> {
        Ok(!self.connected_accounts(Some(name)).await?.is_empty())
    }

    pub(crate) async fn logout_accounts(&self, username: Option<&str>) -> Result<AppData> {
        let username = username.map(str::to_string);
        self.database
            .write_async(move |ctx| store::games::logout_accounts(ctx.db, username.as_deref()))
            .await
    }

    pub(crate) fn next_request(&self) -> u64 {
        self.requests.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn before_release(&self, cleanup: impl FnOnce() + Send + 'static) {
        lock(&self.before_release).push(Box::new(cleanup));
    }

    pub async fn close(&self) {
        self.closing.get_or_init(|| self.shutdown()).await;
    }

    async fn shutdown(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.ai.lifetime().cancel();
        self.ai.close_renewals();
        self.ai.renewals.wait().await;
        self.services.spectator().stop();
        self.services.online().close();
        self.analysis.stop_analysis(true);
        {
            let _editing = self.provider_edits.lock().await;
            self.provider.stop();
        }
        self.search.reset_engine();
        self.reviews.stop_reviews().await;
        self.voice.stop().await;
        self.voice_model.shutdown().await;
        self.tablebases.shutdown().await;
        self.human_model.shutdown().await;
        self.usage.flush().await;
        self.capabilities.close();
        self.battery.close();
        self.cancel_installs();
        self.puzzles.cancel();
        self.gamedb.stop();
        self.services.abort();
        self.chesscom.abort();
        self.tracker.close();
        if let Err(cause) = self.ctx.hub.close_engines().await {
            self.host.log(
                Level::Warn,
                "core",
                &format!("Engine shutdown failed: {}", cause.message),
            );
        }
        let _ = tokio::time::timeout(
            crate::engine::bridge::SETTLE_DEADLINE,
            self.analysis.settled(),
        )
        .await;
        self.tracker.wait().await;
        self.services.reset();
        self.puzzles.close().await;
        self.gamedb.close().await;
        self.scope.close().await;
        self.usage.close();
        self.database.close_async().await;
        let before_release = std::mem::take(&mut *lock(&self.before_release));
        for cleanup in before_release {
            cleanup();
        }
        crate::core::erase_if_asked(&self.claim, &*self.host, false);
        self.claim.release();
    }
}

struct Migration {
    capabilities: Arc<crate::capabilities::Capabilities>,
    database: Arc<crate::store::Database>,
    running: Arc<tokio::sync::Mutex<()>>,
}

impl Migration {
    async fn run(self) -> Result<()> {
        let _running = self.running.lock().await;
        self.database.write_async(import::migrate).await?;
        self.retry_deferred().await
    }

    async fn retry_deferred(&self) -> Result<()> {
        import::seal_legacy_logins(&self.database, self.capabilities.as_ref()).await
    }
}
