use kchess_contracts::types::AlertOwner;
use kchess_contracts::{CoreEvent, HostReply};
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Poll;
use tokio::sync::Mutex as AsyncMutex;
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::capabilities::Capabilities;
use crate::connection::{APP, ClientInfo, Connections};
use crate::engine::EngineContext;
use crate::engine::analysis::Analysis;
use crate::engine::bridge::{Battery, EngineOwners, ReviewBridge};
use crate::engine::managed::{
    EngineHandoff, FolderUse, ManagedLocation, Target, default_dir, delete_managed_engine,
    install_managed_engine,
};
use crate::engine::review::Reviews;
use crate::engine::scheduler::Scheduler;
use crate::engine::search::Search;
use crate::engine::status::EngineLocations;
use crate::engine::uci::EngineHub;
use crate::facade::GatedHost;
use crate::gamedb::GameDbService;
use crate::host::{Config, Host, Level};
use crate::lichess::services::{LiveGame, Services};
use crate::profile_lock::ProfileClaim;
use crate::puzzles::PuzzleService;
use crate::secrets::Credentials;
use crate::store::Database;
use crate::usage::UsageBatch;
use crate::voice::recognizer::VoiceRecognizer;
use kchess_contracts::error::{CoreError, Result};

#[derive(Clone, Copy)]
pub(crate) enum Mutation {
    Install,
    Delete,
}

pub struct Core {
    pub(crate) host: Arc<dyn Host>,
    pub(crate) puzzles: PuzzleService,
    pub(crate) gamedb: GameDbService,
    pub(crate) capabilities: Arc<Capabilities>,
    pub(crate) database: Arc<Database>,
    pub(crate) battery: Arc<Battery>,
    battery_started: AtomicBool,
    pub(crate) broadcast_alerts: crate::lichess::watch::alerts::AlertWatch,
    pub(crate) following_alerts: crate::lichess::watch::following::FollowingWatch,
    pub(crate) ctx: EngineContext,
    pub(crate) search: Search,
    pub(crate) analysis: Analysis,
    pub(crate) reviews: Reviews,
    engine_folder: EngineFolder,
    pub(crate) provider: crate::engine::provider::Provider,
    pub(crate) provider_edits: Arc<AsyncMutex<()>>,
    pub(crate) ai: Arc<crate::ai::Ai>,
    pub(crate) services: Services,
    pub(crate) chesscom: crate::chesscom::Chesscom,
    pub(crate) voice: Arc<VoiceRecognizer>,
    pub(crate) voice_owner: Arc<AsyncMutex<Option<u64>>>,
    pub(crate) voice_model: crate::voice::VoiceModelCache,
    pub(crate) tablebases: crate::tablebase::Tablebases,
    pub(crate) human_model: crate::human_model::HumanModel,
    pub(crate) usage: Arc<UsageBatch>,
    pub(crate) downloads: crate::downloads::Downloads,
    installs: Mutex<HashMap<u64, CancellationToken>>,
    pub(crate) jobs: crate::jobs::Jobs,
    pub(crate) admission: crate::admission::Admission,
    pub(crate) memberships: Arc<crate::facade::tournaments::MembershipChanges>,
    busy: Arc<AtomicBool>,
    pub(crate) closed: Arc<AtomicBool>,
    pub(crate) tracker: TaskTracker,
    pub(crate) scope: crate::tasks::Scope,
    pub(crate) migrated: OnceCell<()>,
    pub(crate) migrating: Arc<tokio::sync::Mutex<()>>,
    turns: AsyncMutex<()>,
    pub(crate) closing: OnceCell<()>,
    pub(crate) before_release: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
    pub(crate) requests: AtomicU64,
    pub(crate) claim: ProfileClaim,
    pub(crate) data_dir: PathBuf,
    pub(crate) connections: Arc<Connections>,
    alert_owner: AtomicU64,
    alert_reports: Mutex<()>,
    pub(crate) settings_writes: AsyncMutex<()>,
}

const NO_ALERT_OWNER: u64 = u64::MAX;

fn json<T: serde::Serialize>(value: T) -> Result<Value> {
    serde_json::to_value(value)
        .map_err(|e| CoreError::caused_by(kchess_contracts::said::COULD_NOT_SEND_THE_ANSWER, e))
}

#[derive(Default)]
pub(crate) struct LocationOverride {
    dir: Option<PathBuf>,
    release_url: Option<String>,
}

async fn caught_as<T>(
    connection: u64,
    method: &str,
    call: impl Future<Output = Result<T>>,
) -> Result<T> {
    crate::tasks::caught(crate::connection::scope(connection, call))
        .await
        .unwrap_or_else(|_| {
            Err(CoreError::new(
                kchess_contracts::said::kchess_could_not_finish(method.to_string()),
            ))
        })
}

fn engine_locations(config: &Config) -> EngineLocations {
    EngineLocations {
        managed_dir: default_dir(&config.data_dir, config.managed_engine_dir.as_deref()),
        target: Target::current(),
        bundled: config.bundled_engine_path.clone().unwrap_or_default(),
        variant: config.variant_engine_path.clone().unwrap_or_default(),
    }
}

struct EngineFolder {
    owners: Arc<dyn EngineHandoff>,
    _in_use: FolderUse,
}

struct Engines {
    battery: Arc<Battery>,
    ctx: EngineContext,
    search: Search,
    analysis: Analysis,
    reviews: Reviews,
    provider: crate::engine::provider::Provider,
}

impl Engines {
    fn folder_use(&self) -> EngineFolder {
        let owners: Arc<dyn EngineHandoff> = Arc::new(EngineOwners {
            hub: Arc::clone(&self.ctx.hub),
            search: self.search.clone(),
            analysis: self.analysis.clone(),
            reviews: self.reviews.clone(),
        });
        let in_use = FolderUse::new(&self.ctx.locations.managed_dir, &owners);
        EngineFolder {
            owners,
            _in_use: in_use,
        }
    }

    fn start(host: &Arc<dyn Host>, config: &Config, database: &Arc<Database>) -> Engines {
        let battery = Battery::new();
        let scheduler = Arc::new(Scheduler::new(Arc::clone(&battery)));
        let hub = Arc::new(EngineHub::new(Arc::clone(host)));
        let ctx = EngineContext::new(Arc::clone(host), hub, scheduler, engine_locations(config));
        Engines {
            battery,
            search: Search::new(ctx.clone()),
            analysis: Analysis::new(ctx.clone()),
            reviews: Reviews::new(ctx.clone(), Arc::clone(database)),
            provider: crate::engine::provider::Provider::new(ctx.clone()),
            ctx,
        }
    }

    fn game_stops(&self) -> Arc<dyn Fn() + Send + Sync> {
        let (search, analysis, reviews) = (
            self.search.clone(),
            self.analysis.clone(),
            self.reviews.clone(),
        );
        let provider = self.provider.clone();
        Arc::new(move || {
            crate::engine::stop_engines(&search, &analysis, &reviews, false);
            provider.interrupt();
        })
    }
}

fn capabilities(
    config: &Config,
    testing: bool,
    host: &Arc<dyn Host>,
    connections: &Arc<Connections>,
) -> Arc<Capabilities> {
    let credentials = config
        .system_credentials
        .then(|| Arc::new(Credentials::for_profile(&config.data_dir, testing)));
    Arc::new(
        Capabilities::with_credentials(Arc::clone(host), credentials)
            .with_connections(Arc::clone(connections)),
    )
}

fn chesscom(
    database: &Arc<Database>,
    host: &Arc<dyn Host>,
    origin: Option<String>,
) -> Result<crate::chesscom::Chesscom> {
    crate::chesscom::Chesscom::new(
        Arc::clone(database),
        Arc::clone(host),
        origin,
        CancellationToken::new(),
    )
}

fn ai(host: &Arc<dyn Host>, origin: Option<String>) -> Result<Arc<crate::ai::Ai>> {
    let route = crate::net::Route::from(host.as_ref());
    crate::ai::Ai::with_route(origin, CancellationToken::new(), route).map(Arc::new)
}

fn publish_jobs(jobs: &crate::jobs::Jobs, host: &Arc<dyn Host>) {
    let host = Arc::downgrade(host);
    jobs.publish_to(move |revised| {
        if let Some(host) = host.upgrade() {
            host.emit(CoreEvent::JobsRevised(revised.clone()));
        }
    });
}

fn tablebases(
    host: &Arc<dyn Host>,
    usage: &Arc<UsageBatch>,
    config: &Config,
    downloads: &crate::downloads::Downloads,
    reviews: &Reviews,
) -> Result<crate::tablebase::Tablebases> {
    let tablebases = crate::tablebase::Tablebases::new(
        Arc::clone(host),
        usage.clone(),
        crate::tablebase::folder(&config.data_dir),
        downloads.tablebases.clone(),
        crate::tablebase::parse_files(crate::tablebase::FILES)?,
    );
    reviews.use_tablebases(tablebases.clone());
    Ok(tablebases)
}

fn human_model(
    host: &Arc<dyn Host>,
    usage: &Arc<UsageBatch>,
    config: &Config,
    downloads: &crate::downloads::Downloads,
    search: &Search,
) -> crate::human_model::HumanModel {
    let model = crate::human_model::HumanModel::new(
        Arc::clone(host),
        usage.clone(),
        crate::human_model::folder(&config.data_dir),
        crate::human_model::ModelFile::shipped(downloads.human_model.clone()),
    );
    search.use_human_model(model.clone());
    model
}

fn voice_services(
    host: &Arc<dyn Host>,
    usage: &Arc<UsageBatch>,
    config: &Config,
    test_model: Option<&crate::host::TestVoiceModel>,
) -> (Arc<VoiceRecognizer>, crate::voice::VoiceModelCache) {
    let voice = Arc::new(VoiceRecognizer::new(
        Arc::clone(host),
        config.voice_helper_path.clone(),
        crate::voice::model_dir(&config.data_dir),
    ));
    let (voice_archive, voice_model) = crate::voice::active_model(test_model);
    let voice_model = crate::voice::VoiceModelCache::new(
        Arc::clone(host),
        usage.clone(),
        crate::voice::cache_dir(&config.data_dir),
        voice_archive,
        voice_model,
    );
    (voice, voice_model)
}

fn gated(
    host: Arc<dyn Host>,
    closed: &Arc<AtomicBool>,
    testing: bool,
) -> (Arc<dyn Host>, crate::jobs::Jobs) {
    let jobs = crate::jobs::Jobs::default();
    let connectivity = if testing {
        crate::connectivity::Connectivity::pinned_online()
    } else {
        crate::connectivity::Connectivity::new()
    };
    let host: Arc<dyn Host> = Arc::new(GatedHost::new(
        host,
        Arc::clone(closed),
        connectivity,
        jobs.clone(),
    ));
    publish_jobs(&jobs, &host);
    (host, jobs)
}

impl Core {
    pub fn open(config: Config, host: Arc<dyn Host>) -> Result<Core> {
        let scope = crate::tasks::Scope::default();
        scope.clone().enter(|| Core::opened(config, host, scope))
    }

    fn opened(config: Config, host: Arc<dyn Host>, scope: crate::tasks::Scope) -> Result<Core> {
        let claim = ProfileClaim::claim(&config.data_dir)?;
        erase_if_asked(&claim, &*host, true);
        let test = config.test_switches().cloned().unwrap_or_default();
        let testing = config.test_switches().is_some();
        let connections = Arc::new(Connections::new());
        let closed = Arc::new(AtomicBool::new(false));
        let (host, jobs) = gated(host, &closed, testing);
        crate::panics::report_to(&host);
        let database = Arc::new(Database::new(config.clone(), Arc::clone(&host)));
        let capabilities = capabilities(&config, testing, &host, &connections);
        let engines = Engines::start(&host, &config, &database);
        let busy = Arc::new(AtomicBool::new(false));
        let game_stops = engines.game_stops();
        let engine_folder = engines.folder_use();
        let Engines {
            battery,
            ctx,
            search,
            analysis,
            reviews,
            provider,
        } = engines;
        let usage = UsageBatch::new(
            Arc::clone(&database),
            Arc::clone(&host),
            config.data_dir.clone(),
        );
        let downloads = crate::downloads::Downloads::new(test.lichess_origin.as_deref());
        let tablebases = tablebases(&host, &usage, &config, &downloads, &reviews)?;
        let human_model = human_model(&host, &usage, &config, &downloads, &search);
        reviews.use_jobs(jobs.clone());
        let services = Services::new(
            Arc::clone(&host),
            Arc::clone(&database),
            Arc::clone(&capabilities),
            Arc::clone(&usage),
            CancellationToken::new(),
            test.lichess_origin,
            LiveGame {
                stops: game_stops,
                busy: Arc::clone(&busy),
            },
        )?;
        let (voice, voice_model) =
            voice_services(&host, &usage, &config, test.voice_model.as_ref());
        let chesscom = chesscom(&database, &host, test.chesscom_origin)?;
        let ai = ai(&host, test.openai_origin)?;
        Ok(Core {
            data_dir: config.data_dir.clone(),
            connections,
            alert_owner: AtomicU64::new(APP),
            alert_reports: Mutex::new(()),
            settings_writes: AsyncMutex::new(()),
            gamedb: GameDbService::new(&config, Arc::clone(&host)),
            puzzles: PuzzleService::new(config, Arc::clone(&host), usage.clone()),
            voice,
            voice_owner: Arc::new(AsyncMutex::new(None)),
            voice_model,
            tablebases,
            human_model,
            jobs,
            admission: crate::admission::Admission::new(crate::admission::Budgets::for_cores(
                kchess_host::env::cores(),
            )),
            host,
            capabilities,
            database,
            battery,
            battery_started: AtomicBool::new(false),
            broadcast_alerts: Default::default(),
            following_alerts: Default::default(),
            ctx,
            search,
            analysis,
            reviews,
            engine_folder,
            provider,
            provider_edits: Arc::new(AsyncMutex::new(())),
            ai,
            chesscom,
            services,
            usage,
            downloads,
            installs: Mutex::new(HashMap::new()),
            memberships: Arc::default(),
            busy,
            closed,
            tracker: TaskTracker::new(),
            scope,
            migrated: OnceCell::new(),
            migrating: Arc::new(tokio::sync::Mutex::new(())),
            turns: AsyncMutex::new(()),
            closing: OnceCell::new(),
            before_release: Mutex::new(Vec::new()),
            requests: AtomicU64::new(0),
            claim,
        })
    }

    pub(crate) fn data_dir(&self) -> PathBuf {
        self.data_dir.clone()
    }

    #[doc(hidden)]
    pub async fn call(&self, method: &str, args: Vec<Value>) -> Result<Value> {
        self.call_as(APP, method, args).await
    }

    pub async fn call_as(&self, connection: u64, method: &str, args: Vec<Value>) -> Result<Value> {
        let recorded = crate::record::on().then(|| args.clone());
        let call = caught_as(connection, method, self.call_unscoped(method, args));
        let answer = self.scope.run(call).await;
        if let (Some(args), Ok(answered)) = (&recorded, &answer) {
            crate::record::answered(method, args, answered);
        }
        answer
    }

    pub fn connect(&self, info: ClientInfo) -> u64 {
        let id = self.connections.connect(info);
        self.report_alert_owner();
        id
    }

    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn embedded_by(&self, info: ClientInfo) {
        self.connections.set_app(info);
        self.report_alert_owner();
    }

    pub fn serve_connections(&self) {
        self.connections.without_app();
        self.report_alert_owner();
    }

    pub fn disconnect(&self, connection: u64) {
        self.end_connection(connection);
        self.connections.disconnect(connection);
        self.report_alert_owner();
    }

    pub fn suspend_connection(&self, connection: u64) {
        self.end_connection(connection);
    }

    pub fn focus(&self, connection: u64, focused: bool) {
        self.connections.focus(connection, focused);
        self.report_alert_owner();
    }

    fn report_alert_owner(&self) {
        let _reporting = crate::tasks::lock(&self.alert_reports);
        let owner = self.connections.alert_owner();
        let encoded = owner.unwrap_or(NO_ALERT_OWNER);
        if self.alert_owner.swap(encoded, Ordering::SeqCst) != encoded {
            self.host
                .emit(CoreEvent::AlertsOwner(AlertOwner { connection: owner }));
        }
    }

    pub fn with_alert_owner<T>(&self, join: impl FnOnce(CoreEvent) -> T) -> T {
        let _reporting = crate::tasks::lock(&self.alert_reports);
        join(CoreEvent::AlertsOwner(AlertOwner {
            connection: self.connections.alert_owner(),
        }))
    }

    pub fn connections(&self) -> &Connections {
        &self.connections
    }

    fn end_connection(&self, connection: u64) {
        self.search.stop_connection(connection);
        self.analysis.forget(connection);
        self.services.spectator().forget(connection);
        self.release_voice(connection);
        self.jobs
            .release(kchess_contracts::types::JobOwner::Connection { id: connection });
    }

    #[doc(hidden)]
    pub fn host_reply(&self, id: u64, reply: HostReply) -> Result<()> {
        self.refuse_closed()?;
        self.start();
        self.capabilities.reply(id, reply);
        Ok(())
    }

    async fn call_unscoped(&self, method: &str, args: Vec<Value>) -> Result<Value> {
        if method == kchess_contracts::host::REPLY_METHOD {
            let id = args
                .first()
                .and_then(Value::as_u64)
                .ok_or_else(|| CoreError::new(kchess_contracts::said::INVALID_ID))?;
            let reply = serde_json::from_value(args.get(1).cloned().unwrap_or_default())
                .map_err(|_| CoreError::new(kchess_contracts::said::INVALID_HOST_REPLY))?;
            return self.host_reply(id, reply).map(|()| Value::Null);
        }
        self.in_turn(Box::pin(kchess_contracts::core_api::dispatch(
            self, method, args,
        )))
        .await
    }

    async fn in_turn<T>(&self, mut call: Pin<Box<impl Future<Output = Result<T>>>>) -> Result<T> {
        let _in_flight = self.tracker.token();
        self.refuse_closed()?;
        let turn = self.turns.lock().await;
        self.ensure_migrated().await?;
        if !self.closed.load(Ordering::SeqCst) {
            self.start();
        }
        let first = std::future::poll_fn(|cx| Poll::Ready(call.as_mut().poll(cx))).await;
        drop(turn);
        match first {
            Poll::Ready(answer) => answer,
            Poll::Pending => call.await,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn analysis_running_for_tests(&self) -> bool {
        self.analysis.analysis_running()
    }

    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub async fn own_games_settled_for_tests(&self) -> crate::gamedb::own::Report {
        self.gamedb.settle_own().await
    }

    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn database_for_tests(&self) -> &Arc<Database> {
        &self.database
    }

    fn refuse_closed(&self) -> Result<()> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(CoreError::new(crate::facade::CLOSED));
        }
        Ok(())
    }

    fn start(&self) {
        if !self.battery_started.swap(true, Ordering::SeqCst) {
            self.battery.refresh();
            self.battery.start_refreshing();
            self.reviews.setup_reviews(Arc::new(self.review_bridge()));
            self.resume_serving();
            self.sync_arenas_later();
            self.gamedb.keep_own(Arc::clone(&self.database));
            self.broadcast_alerts.start(
                &self.tracker,
                crate::lichess::watch::alerts::Watching {
                    database: Arc::clone(&self.database),
                    lichess: Arc::clone(self.services.lichess()),
                    host: Arc::clone(&self.host),
                    lifetime: self.services.lifetime(),
                },
            );
            self.following_alerts.start(
                &self.tracker,
                crate::lichess::watch::following::Watching {
                    database: Arc::clone(&self.database),
                    online: self.services.online().clone(),
                    host: Arc::clone(&self.host),
                    lifetime: self.services.lifetime(),
                },
            );
        }
    }

    fn review_bridge(&self) -> ReviewBridge {
        ReviewBridge {
            database: Arc::clone(&self.database),
            host: Arc::clone(&self.host),
            capabilities: Arc::clone(&self.capabilities),
            fetch_lichess: {
                let lichess = Arc::clone(self.services.lichess());
                Arc::new(move |account: String, ids: Vec<String>| {
                    let lichess = Arc::clone(&lichess);
                    Box::pin(async move {
                        crate::lichess::reviews::fetch_lichess_reviews(&lichess, &account, &ids)
                            .await
                    })
                })
            },
            search: self.search.clone(),
            analysis: self.analysis.clone(),
            online: self.engines_blocked(),
        }
    }

    pub(crate) fn engines_blocked(&self) -> Arc<dyn Fn() -> bool + Send + Sync> {
        let busy = Arc::clone(&self.busy);
        let session = self.services.online().clone();
        Arc::new(move || busy.load(Ordering::SeqCst) || session.assistance_blocked())
    }

    fn managed_dir(&self, overridden: &LocationOverride) -> PathBuf {
        overridden
            .dir
            .clone()
            .unwrap_or_else(|| self.ctx.locations.managed_dir.clone())
    }

    pub(crate) async fn managed_request(
        &self,
        id: u64,
        mutation: Mutation,
        overridden: &LocationOverride,
    ) -> Result<Value> {
        let cancel = CancellationToken::new();
        crate::tasks::lock(&self.installs).insert(id, cancel.clone());
        let _forget = crate::tasks::on_drop(|| {
            crate::tasks::lock(&self.installs).remove(&id);
        });
        let mut location = ManagedLocation::new(self.managed_dir(overridden));
        if let Some(url) = &overridden.release_url {
            location.release_url = url.clone();
        }
        location.handoff = Some(Arc::clone(&self.engine_folder.owners));
        location.cancel = cancel;
        location.meter = self.usage.clone();
        location.keep_alive = Some(self.tracker.token());
        match mutation {
            Mutation::Install => install_managed_engine(self.host.as_ref(), &location)
                .await
                .and_then(json),
            Mutation::Delete => delete_managed_engine(self.host.as_ref(), &location)
                .await
                .map(|()| Value::Null),
        }
    }

    pub fn capabilities(&self) -> Arc<Capabilities> {
        Arc::clone(&self.capabilities)
    }

    pub(crate) fn cancel_installs(&self) {
        for cancel in crate::tasks::lock(&self.installs).values() {
            cancel.cancel();
        }
    }
}

pub(crate) fn erase_if_asked(claim: &ProfileClaim, host: &dyn Host, last_try: bool) {
    log_erased(claim.erase_if_asked(last_try), host);
}

pub(crate) fn erase_keeping_the_mark(claim: &ProfileClaim, host: &dyn Host) {
    log_erased(claim.erase_keeping_the_mark(), host);
}

fn log_erased(erased: crate::profile_lock::Erased, host: &dyn Host) {
    use crate::profile_lock::Erased;
    match erased {
        Erased::NotAsked => {}
        Erased::All => host.log(Level::Info, "privacy", "Deleted all of KChess's data"),
        Erased::AllBut(left) => host.log(
            Level::Warn,
            "privacy",
            &format!("Deleted KChess's data but {}", left.join(", ")),
        ),
    }
}

#[cfg(test)]
mod panic_tests {
    use super::*;

    #[tokio::test]
    async fn a_method_that_panics_is_answered_with_an_error() {
        let answer: Result<()> = caught_as(7, "a call", async { panic!("a defect") }).await;
        assert_eq!(
            answer.unwrap_err().said,
            kchess_contracts::said::kchess_could_not_finish("a call".to_string())
        );
    }
}
