use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use super::accounts::Lichess;
use super::adapters::{DbExplorerLogin, DbLichessStore, DbLookups, DbTokens};
use super::client::{LichessClient, TokenSource, http_client_builder};
use super::external_engine::EngineHost;
use super::lookups::{CloudCache, Endpoints, PositionLookups};
use super::online::OnlineSession;
use super::pictures::Pictures;
use super::policy::Policy;
use super::watch::Spectators;
use crate::capabilities::Capabilities;
use crate::host::Host;
use crate::store::Database;
use crate::usage::UsageBatch;

pub struct Services {
    lichess: Arc<Lichess>,
    online: OnlineSession,
    spectator: Spectators,
    lookups: PositionLookups,
    cloud: CloudCache,
    engine_host: EngineHost,
    pictures: Pictures,
    usage: Arc<UsageBatch>,
    lifetime: CancellationToken,
}

pub struct LiveGame {
    pub stops: Arc<dyn Fn() + Send + Sync>,
    pub busy: Arc<std::sync::atomic::AtomicBool>,
}

impl Services {
    pub async fn until_lichess_answers(&self) -> kchess_contracts::error::Result<()> {
        self.lichess.client().until_it_answers().await
    }

    pub fn new(
        host: Arc<dyn Host>,
        database: Arc<Database>,
        capabilities: Arc<Capabilities>,
        usage: Arc<UsageBatch>,
        lifetime: CancellationToken,
        test_origin: Option<String>,
        live: LiveGame,
    ) -> kchess_contracts::error::Result<Services> {
        let LiveGame {
            stops: game_stops,
            busy,
        } = live;
        let http =
            crate::net::Http::on_a_new_connection_after_a_move(http_client_builder, host.as_ref())
                .map_err(|cause| {
                    kchess_contracts::error::CoreError::caused_by(
                        kchess_contracts::said::COULD_NOT_START_A_CONNECTION,
                        cause,
                    )
                })?;
        let meter: Arc<dyn crate::usage::Meter> = usage.clone();
        let pictures_http =
            crate::net::Http::build(super::pictures::client_builder(), None, None, host.as_ref())
                .map_err(|cause| {
                kchess_contracts::error::CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_START_A_CONNECTION,
                    cause,
                )
            })?;
        let pictures = Pictures::new(
            Arc::clone(&host),
            meter.clone(),
            pictures_http,
            lifetime.clone(),
            test_origin.as_deref(),
        );
        let policy = Policy::new(
            Arc::clone(&host),
            meter.clone(),
            http.clone(),
            lifetime.clone(),
        );
        let engine_policy = Policy::new(Arc::clone(&host), meter, http.clone(), lifetime.clone());
        let (client, endpoints, engine_host) = match &test_origin {
            Some(base) => (
                LichessClient::with_base(base, Arc::clone(&policy)),
                Endpoints::at(base),
                LichessClient::with_base(&format!("{base}/engine"), engine_policy),
            ),
            None => (
                LichessClient::new(Arc::clone(&policy)),
                Endpoints::default(),
                LichessClient::with_base(crate::sources::LICHESS_ENGINE.url, engine_policy),
            ),
        };
        let tokens: Arc<dyn TokenSource> = Arc::new(DbTokens::new(
            Arc::clone(&database),
            Arc::clone(&capabilities),
        ));
        let store = Arc::new(DbLichessStore::new(Arc::clone(&database)));
        let lichess = Arc::new(Lichess::new(
            client,
            Arc::clone(&capabilities),
            store,
            Arc::clone(&tokens),
            Arc::clone(&host),
        ));
        let online = OnlineSession::new(Arc::clone(&lichess));
        let spectator = Spectators::new(Arc::clone(&lichess), host.clone());
        {
            let watch = spectator.clone();
            online.set_state_hook(Arc::new(move |live_game, blocked| {
                adopt_state(live_game, blocked, &busy, &*game_stops, &|| watch.stop());
            }));
        }
        let lookups = PositionLookups::new(
            Arc::clone(&host),
            http,
            endpoints,
            Arc::new(DbLookups::new(Arc::clone(&database))),
            Arc::new(crate::time::now_ms),
            lifetime.clone(),
            super::lookups::LOOKUP_TIMEOUT,
        )
        .with_login(DbExplorerLogin::new(Arc::clone(&database), tokens));
        Ok(Services {
            lichess,
            online,
            spectator,
            lookups,
            cloud: CloudCache::default(),
            engine_host: EngineHost::new(engine_host),
            pictures,
            usage,
            lifetime,
        })
    }

    pub fn lichess(&self) -> &Arc<Lichess> {
        &self.lichess
    }

    pub fn engine_host(&self) -> &EngineHost {
        &self.engine_host
    }

    pub fn online(&self) -> &OnlineSession {
        &self.online
    }

    pub fn spectator(&self) -> &Spectators {
        &self.spectator
    }

    pub fn lifetime(&self) -> CancellationToken {
        self.lifetime.clone()
    }

    pub fn abort(&self) {
        self.lifetime.cancel();
    }

    pub fn pictures(&self) -> &Pictures {
        &self.pictures
    }

    pub fn lookups(&self) -> &PositionLookups {
        &self.lookups
    }

    pub fn cloud(&self) -> &CloudCache {
        &self.cloud
    }

    pub fn reset(&self) {
        self.cloud.clear();
        self.lichess.reset();
    }

    pub fn forget_usage(&self, accounts: &[String]) {
        self.lichess.client().policy().forget_usage(accounts);
        self.usage.forget(accounts);
    }
}

fn adopt_state(
    live_game: bool,
    blocked: bool,
    busy: &std::sync::atomic::AtomicBool,
    stop_engines: &dyn Fn(),
    stop_watch: &dyn Fn(),
) {
    let was_blocked = busy.load(std::sync::atomic::Ordering::SeqCst);
    if live_game {
        stop_engines();
        stop_watch();
    } else if blocked && !was_blocked {
        stop_engines();
    }
    busy.store(blocked, std::sync::atomic::Ordering::SeqCst);
}
