use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::time::now_ms;

mod exports;
mod performance;
mod sync;

use serde::Deserialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::client::{Auth, Lane, LichessClient, TokenSource};
use super::decode::{Loose, read};
use super::puzzle_draws::PuzzleDraws;
use super::reviews::review_from_lichess;
use crate::capabilities::Capabilities;
use crate::host::{Host, Level};
use crate::store::games::EXPORTED_GAME_CACHE;
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_contracts::types::{
    CachedProfile, Crosstable, CrosstableMatchup, FollowedRatings, FollowedUser, FollowingProblem,
    FollowingReport, LichessGame, LichessUser, PerfMark, PerfResult, PerfStats, PerfStreak,
    PerfType, RatingSeries, StoredReview, TournamentSummary, UsageKind,
};
use kchess_domain::color::Color;
use kchess_domain::named::Named;
use kchess_domain::perf::{Perf, Speed};
use kchess_domain::records::games::GameStatus;
use kchess_domain::result::GameResult;
use performance::{PerfResponse, lower_keys, perf_stats};

pub(crate) const MAX_GAMES: usize = 5000;
const PROFILE_TTL: Duration = Duration::from_secs(5 * 60);
const PROFILE_CACHE_MAX: usize = 100;
const PUBLIC_ARENAS_TTL: Duration = Duration::from_secs(10);
const PUBLIC_ARENAS: &str = "public";
const REVOKE_TIMEOUT: Duration = Duration::from_secs(5);
const RECENT_GAMES: usize = 10;
const RATED_GAMES: usize = 200;
const MAX_PGN_UTF16_UNITS: usize = 200_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRow {
    pub username: String,
    pub connected: bool,
    pub last_synced_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CachedValue {
    pub value: Value,
    pub fetched_at: i64,
}

#[doc(hidden)]
pub use kchess_contracts::types::Reply;

pub trait LichessStore: Send + Sync {
    fn accounts<'a>(&'a self) -> futures_util::future::BoxFuture<'a, CoreResult<Vec<AccountRow>>>;
    fn dismissed_friends<'a>(
        &'a self,
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Vec<String>>>;
    fn pending_game_ids<'a>(
        &'a self,
        account: &'a str,
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Vec<String>>>;
    fn save_games_page<'a>(
        &'a self,
        account: &'a str,
        games: &'a [LichessGame],
        reviews: &'a [StoredReview],
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>>;
    fn save_games_cursor<'a>(
        &'a self,
        account: &'a str,
        synced_at: i64,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>>;
    fn read_api_cache<'a>(
        &'a self,
        key: &'a str,
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Option<CachedValue>>>;
    fn write_api_cache<'a>(
        &'a self,
        key: &'a str,
        value: &'a Value,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>>;
    fn save_login<'a>(
        &'a self,
        username: &'a str,
        ciphertext: &'a str,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>>;
    fn save_reviews<'a>(
        &'a self,
        reviews: &'a [StoredReview],
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Vec<StoredReview>>>;
    fn save_synced_play_time<'a>(
        &'a self,
        account: &'a str,
        play_time: i64,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>>;
    fn receives_challenges<'a>(&'a self) -> futures_util::future::BoxFuture<'a, CoreResult<bool>>;
    fn mark_checked<'a>(
        &'a self,
        ids: &'a [String],
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>>;
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GameJson {
    pub id: String,
    pub created_at: i64,
    pub last_move_at: i64,
    #[serde(default)]
    pub rated: bool,
    #[serde(default)]
    pub speed: Named<Speed>,
    #[serde(default)]
    pub perf: Named<Perf>,
    pub status: Named<GameStatus>,
    #[serde(default)]
    pub winner: Option<String>,
    pub players: Players,
    #[serde(default)]
    pub opening: Option<Opening>,
    #[serde(default)]
    pub moves: Option<String>,
    #[serde(default)]
    pub pgn: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Players {
    pub white: Player,
    pub black: Player,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Player {
    #[serde(default)]
    pub user: Option<PlayerUser>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub ai_level: Option<u32>,
    #[serde(default)]
    pub rating: Option<i64>,
    #[serde(default)]
    pub rating_diff: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct PlayerUser {
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Opening {
    pub name: String,
}

fn player_name(player: &Player) -> String {
    if let Some(user) = &player.user {
        return user
            .name
            .clone()
            .or_else(|| player.name.clone())
            .unwrap_or_else(|| "Anonymous".to_string());
    }
    match player.ai_level {
        Some(level) => format!("Stockfish level {level}"),
        None => "Anonymous".to_string(),
    }
}

pub(crate) fn normalize_game(raw: &GameJson, account: &str) -> LichessGame {
    let white = player_name(&raw.players.white);
    let black = player_name(&raw.players.black);
    let color = if white.to_lowercase() == account.to_lowercase() {
        Color::White
    } else {
        Color::Black
    };
    let (player, opponent, opponent_name) = match color {
        Color::White => (&raw.players.white, &raw.players.black, black),
        Color::Black => (&raw.players.black, &raw.players.white, white),
    };
    LichessGame {
        id: raw.id.clone(),
        account: account.to_string(),
        created_at: raw.created_at,
        last_move_at: raw.last_move_at,
        rated: raw.rated,
        speed: raw.speed.clone(),
        perf: raw.perf.clone(),
        status: raw.status.clone(),
        winner: raw
            .winner
            .as_deref()
            .and_then(kchess_domain::color::from_name),
        color,
        opponent: opponent_name,
        opponent_rating: opponent.rating,
        player_rating: player.rating,
        rating_diff: player.rating_diff,
        opening: raw.opening.as_ref().map(|opening| opening.name.clone()),
        moves: raw.moves.clone().unwrap_or_default(),
        pgn: raw.pgn.clone(),
    }
}

pub(crate) fn path_segment(text: &str) -> String {
    if text == "." || text == ".." {
        return "%252E".repeat(text.len());
    }
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[derive(Default, Deserialize)]
struct FollowedRaw {
    #[serde(default)]
    username: Loose<String>,
    #[serde(default)]
    title: Loose<String>,
    #[serde(default)]
    perfs: Loose<HashMap<String, Loose<PerfRatingRaw>>>,
}

#[derive(Deserialize)]
struct PerfRatingRaw {
    #[serde(default)]
    rating: Loose<i64>,
}

fn decoded<T: serde::de::DeserializeOwned>(raw: &Value, what: &str) -> CoreResult<T> {
    T::deserialize(raw).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::lichess_sent_an_unreadable(what.to_string()),
            cause,
        )
    })
}

pub(super) fn profile_key(username: &str, kind: &str) -> String {
    format!("{}:{kind}", username.to_lowercase())
}

pub struct Lichess {
    client: LichessClient,
    capabilities: Arc<Capabilities>,
    store: Arc<dyn LichessStore>,
    tokens: Arc<dyn TokenSource>,
    host: Arc<dyn Host>,
    login_epoch: AtomicU64,
    account_epochs: Mutex<HashMap<String, u64>>,
    profiles: TtlCache<Value>,
    pending: crate::tasks::SingleFlight<CoreResult<Value>>,
    last_following: Mutex<HashMap<String, Value>>,
    last_following_epoch: AtomicU64,
    syncs: crate::tasks::SingleFlight<CoreResult<usize>>,
    drawn_puzzles: Mutex<HashMap<String, PuzzleDraws>>,
    public_arenas: TtlCache<Vec<TournamentSummary>>,
}

use crate::tasks::lock;
use kchess_core_base::cache::TtlCache;

impl Lichess {
    pub fn new(
        client: LichessClient,
        capabilities: Arc<Capabilities>,
        store: Arc<dyn LichessStore>,
        tokens: Arc<dyn TokenSource>,
        host: Arc<dyn Host>,
    ) -> Lichess {
        Lichess {
            client,
            capabilities,
            store,
            tokens,
            host,
            login_epoch: AtomicU64::new(0),
            account_epochs: Mutex::new(HashMap::new()),
            profiles: TtlCache::new(PROFILE_TTL, PROFILE_CACHE_MAX),
            pending: crate::tasks::SingleFlight::default(),
            last_following: Mutex::new(HashMap::new()),
            last_following_epoch: AtomicU64::new(0),
            syncs: crate::tasks::SingleFlight::default(),
            drawn_puzzles: Mutex::new(HashMap::new()),
            public_arenas: TtlCache::new(PUBLIC_ARENAS_TTL, 1),
        }
    }

    pub(crate) fn keep_public_arenas(&self, arenas: Vec<TournamentSummary>) {
        self.public_arenas.insert(PUBLIC_ARENAS.into(), arenas);
    }

    pub(crate) fn take_public_arenas(&self) -> Option<Vec<TournamentSummary>> {
        let arenas = self.public_arenas.get(PUBLIC_ARENAS);
        self.public_arenas.remove(PUBLIC_ARENAS);
        arenas
    }

    pub(crate) fn drawn_puzzles(&self) -> MutexGuard<'_, HashMap<String, PuzzleDraws>> {
        lock(&self.drawn_puzzles)
    }

    pub(crate) fn client(&self) -> &LichessClient {
        &self.client
    }

    pub(crate) fn capabilities(&self) -> &Arc<Capabilities> {
        &self.capabilities
    }

    pub(crate) fn store(&self) -> &Arc<dyn LichessStore> {
        &self.store
    }

    pub(crate) fn host(&self) -> &Arc<dyn Host> {
        &self.host
    }

    #[doc(hidden)]
    pub fn lifetime(&self) -> &CancellationToken {
        self.client.policy().lifetime()
    }

    #[doc(hidden)]
    pub fn login_epoch(&self) -> u64 {
        self.login_epoch.load(Ordering::SeqCst)
    }

    pub(crate) fn bump_login_epoch(&self) {
        self.login_epoch.fetch_add(1, Ordering::SeqCst);
    }

    pub fn account_epoch(&self, account: &str) -> u64 {
        lock(&self.account_epochs)
            .get(&account.to_lowercase())
            .copied()
            .unwrap_or(0)
    }

    pub fn invalidate_login(&self, accounts: &[String]) {
        self.bump_login_epoch();
        lock(&self.last_following).clear();
        self.cancel_account_syncs(accounts);
    }

    pub(crate) async fn stored_login(&self, account: &str) -> CoreResult<Option<String>> {
        self.tokens.token(account).await.inspect_err(|cause| {
            self.host.log(
                Level::Warn,
                "lichess",
                &format!("Stored login is unavailable: {account} {}", cause.message),
            );
        })
    }

    pub(crate) async fn optional_login(&self, account: &str, kind: UsageKind) -> Auth {
        let auth = self.client.counted(account, kind);
        if account.is_empty() {
            return auth;
        }
        match self.stored_login(account).await {
            Ok(Some(token)) => auth.with_token(token),
            _ => auth,
        }
    }

    pub async fn connected_accounts(&self) -> CoreResult<Vec<String>> {
        Ok(self
            .store
            .accounts()
            .await?
            .into_iter()
            .filter(|row| row.connected)
            .map(|row| row.username)
            .collect())
    }

    pub(crate) fn anonymous(&self, kind: UsageKind) -> Auth {
        self.client.anonymous(kind)
    }

    pub(crate) async fn signed_in(&self, account: &str, kind: UsageKind) -> CoreResult<Auth> {
        match self.stored_login(account).await {
            Ok(Some(token)) => Ok(self.client.counted(account, kind).with_token(token)),
            _ => Err(login_unavailable(account)),
        }
    }

    pub async fn revoke_logins(&self, accounts: Option<&[String]>) {
        let names: Vec<String> = match accounts {
            Some(names) => names.to_vec(),
            None => match self.connected_accounts().await {
                Ok(names) => names,
                Err(cause) => {
                    self.host.log(
                        Level::Warn,
                        "lichess",
                        &format!("Could not list logins to revoke: {}", cause.message),
                    );
                    return;
                }
            },
        };
        for name in names {
            let Ok(auth) = self.signed_in(&name, UsageKind::Profile).await else {
                continue;
            };
            let revoked = tokio::time::timeout(
                REVOKE_TIMEOUT,
                self.client
                    .delete("/api/token", &auth)
                    .lane(Lane::Interactive)
                    .send(),
            )
            .await;
            let failure = match revoked {
                Ok(Ok(())) => continue,
                Ok(Err(cause)) => cause.message,
                Err(_) => "timed out".to_string(),
            };
            self.host.log(
                Level::Warn,
                "lichess",
                &format!("Could not revoke the Lichess login: {name} {failure}"),
            );
        }
    }

    pub fn cancel_account_syncs(&self, accounts: &[String]) {
        for name in accounts {
            let key = name.to_lowercase();
            {
                let mut epochs = lock(&self.account_epochs);
                let next = epochs.get(&key).copied().unwrap_or(0) + 1;
                epochs.insert(key.clone(), next);
            }
            self.forget_profile(name);
            self.syncs.forget(&key);
        }
    }

    #[doc(hidden)]
    pub fn reset(&self) {
        self.login_epoch.fetch_add(1, Ordering::SeqCst);
        let running = self.syncs.running();
        self.cancel_account_syncs(&running);
        self.profiles.clear();
        lock(&self.last_following).clear();
    }

    pub fn forget_profile(&self, username: &str) {
        self.profiles.remove(&profile_key(username, "profile"));
        self.profiles.remove(&profile_key(username, "rating"));
    }

    pub(crate) async fn as_owner<T, F, Fut>(
        &self,
        account: &str,
        kind: UsageKind,
        call: F,
    ) -> CoreResult<T>
    where
        F: Fn(Auth) -> Fut,
        Fut: Future<Output = CoreResult<T>>,
    {
        let (result, _) = self.as_owner_downgraded(account, kind, call).await?;
        Ok(result)
    }

    pub(crate) async fn as_owner_downgraded<T, F, Fut>(
        &self,
        account: &str,
        kind: UsageKind,
        call: F,
    ) -> CoreResult<(T, bool)>
    where
        F: Fn(Auth) -> Fut,
        Fut: Future<Output = CoreResult<T>>,
    {
        let anonymous = self.client.counted(account, kind);
        self.owner_or_anonymous(account, anonymous, call).await
    }

    async fn owner_or_anonymous<T, F, Fut>(
        &self,
        owner: &str,
        anonymous: Auth,
        call: F,
    ) -> CoreResult<(T, bool)>
    where
        F: Fn(Auth) -> Fut,
        Fut: Future<Output = CoreResult<T>>,
    {
        let Ok(Some(token)) = self.stored_login(owner).await else {
            return Ok((call(anonymous).await?, true));
        };
        match call(anonymous.clone().with_token(token)).await {
            Err(error) if error.kind == Some(ErrorKind::Login) => {
                self.host.log(
                    Level::Warn,
                    "lichess",
                    &format!("Lichess refused the login for {owner}; synced public games only."),
                );
                Ok((call(anonymous).await?, true))
            }
            answer => answer.map(|value| (value, false)),
        }
    }

    pub(crate) async fn as_any_account<T, F, Fut>(
        &self,
        account: Option<&str>,
        kind: UsageKind,
        call: F,
    ) -> CoreResult<T>
    where
        F: Fn(Auth) -> Fut,
        Fut: Future<Output = CoreResult<T>>,
    {
        let anonymous = self.client.counted(account.unwrap_or(""), kind);
        let connected = match self.connected_accounts().await {
            Ok(names) => names,
            Err(cause) => {
                self.host.log(
                    Level::Debug,
                    "lichess",
                    &format!("Stored accounts are unavailable: {}", cause.message),
                );
                Vec::new()
            }
        };
        let owner = account
            .and_then(|wanted| {
                connected
                    .iter()
                    .find(|name| name.eq_ignore_ascii_case(wanted))
                    .cloned()
            })
            .or_else(|| connected.first().cloned());
        match owner {
            Some(owner) => Ok(self.owner_or_anonymous(&owner, anonymous, call).await?.0),
            None => call(anonymous).await,
        }
    }

    pub(crate) async fn as_account<T, F, Fut>(
        &self,
        account: &str,
        kind: UsageKind,
        work: F,
    ) -> CoreResult<Reply<T>>
    where
        F: FnOnce(Auth) -> Fut,
        Fut: Future<Output = CoreResult<T>>,
    {
        let Ok(auth) = self.signed_in(account, kind).await else {
            return Ok(Reply::NeedsReconnect);
        };
        match work(auth).await {
            Ok(value) => Ok(Reply::Done(value)),
            Err(error) if error.kind == Some(ErrorKind::Login) => Ok(Reply::NeedsReconnect),
            Err(error) => Err(error),
        }
    }

    pub(super) async fn cached_fetch<F, Fut>(
        &self,
        key: &str,
        account: &str,
        load: F,
    ) -> CoreResult<Value>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = CoreResult<Value>>,
    {
        if let Some(value) = self.memory_value(key) {
            return Ok(value);
        }
        let epoch = self.account_epoch(account);
        self.pending
            .run(
                &format!("{epoch}:{key}"),
                self.fetch_and_cache(key, account, epoch, load),
            )
            .await
    }

    async fn fetch_and_cache<F, Fut>(
        &self,
        key: &str,
        account: &str,
        epoch: u64,
        load: F,
    ) -> CoreResult<Value>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = CoreResult<Value>>,
    {
        match load().await {
            Ok(value) => {
                let current = || self.account_epoch(account) == epoch;
                if !current() {
                    return Err(CoreError::new(
                        kchess_contracts::said::ACCOUNT_WAS_LOGGED_OUT,
                    ));
                }
                if let Err(cause) = self.store.write_api_cache(key, &value, &current).await {
                    self.host.log(
                        Level::Warn,
                        "lichess-cache",
                        &format!("Profile cache write failed: {key} {}", cause.message),
                    );
                }
                if !current() {
                    return Err(CoreError::new(
                        kchess_contracts::said::ACCOUNT_WAS_LOGGED_OUT,
                    ));
                }
                self.remember(key, &value);
                Ok(value)
            }
            Err(failure) if failure.kind == Some(ErrorKind::NotFound) => Err(failure),
            Err(failure) => {
                let stale = match self.store.read_api_cache(key).await {
                    Ok(stale) => stale,
                    Err(cause) => {
                        self.host.log(
                            Level::Debug,
                            "lichess",
                            &format!("API cache read failed: {key} {}", cause.message),
                        );
                        None
                    }
                };
                if self.account_epoch(account) != epoch {
                    return Err(CoreError::new(
                        kchess_contracts::said::ACCOUNT_WAS_LOGGED_OUT,
                    ));
                }
                match stale {
                    Some(stale) => {
                        self.host.log(
                            Level::Debug,
                            "lichess-cache",
                            &format!(
                                "Serving stale cache: {key} fetchedAt={} ({})",
                                stale.fetched_at, failure.message
                            ),
                        );
                        Ok(stale.value)
                    }
                    None => Err(failure),
                }
            }
        }
    }

    fn memory_value(&self, key: &str) -> Option<Value> {
        self.profiles.get(key)
    }

    fn remember(&self, key: &str, value: &Value) {
        self.profiles.insert(key.to_string(), value.clone());
    }

    pub async fn cached_profile(&self, username: &str) -> CoreResult<CachedProfile> {
        let profile = self
            .read_cache_or_log(&profile_key(username, "profile"), username)
            .await;
        let rating = self
            .read_cache_or_log(&profile_key(username, "rating"), username)
            .await;
        Ok(CachedProfile {
            profile_fetched_at: profile.as_ref().map(|hit| hit.fetched_at),
            profile: profile.and_then(|hit| decoded(&hit.value, "profile").ok()),
            rating_history: rating.and_then(|hit| decoded(&hit.value, "rating history").ok()),
        })
    }

    async fn read_cache_or_log(&self, key: &str, username: &str) -> Option<CachedValue> {
        match self.store.read_api_cache(key).await {
            Ok(hit) => hit,
            Err(cause) => {
                self.host.log(
                    Level::Debug,
                    "lichess",
                    &format!("Cached profile read failed: {username} {}", cause.message),
                );
                None
            }
        }
    }

    pub async fn followed_users(&self) -> CoreResult<FollowingReport> {
        let epoch = self.login_epoch();
        let rows = self.store.accounts().await?;
        let dismissed = self.store.dismissed_friends().await?;
        let added: Vec<String> = rows.iter().map(|row| row.username.to_lowercase()).collect();
        if epoch != self.login_epoch() {
            return Err(CoreError::new(
                kchess_contracts::said::LOGIN_WAS_CANCELLED_BY_LOGOUT,
            ));
        }
        let mut by_name: BTreeMap<String, FollowedUser> = BTreeMap::new();
        let mut following: HashMap<String, Value> = HashMap::new();
        let mut problems = Vec::new();
        for row in rows.iter().filter(|row| row.connected) {
            let Ok(auth) = self.signed_in(&row.username, UsageKind::Profile).await else {
                problems.push(FollowingProblem {
                    account: row.username.clone(),
                    message: kchess_contracts::said::ITS_LICHESS_LOGIN_IS_UNAVAILABLE,
                    needs_reconnect: true,
                });
                continue;
            };
            let outcome = self
                .client
                .get("/api/rel/following", &auth)
                .records("player", usize::MAX, Some::<Value>)
                .await;
            match outcome {
                Ok(users) => {
                    for user in users {
                        let raw: FollowedRaw = read(&user).unwrap_or_default();
                        let name = raw.username.0.unwrap_or_default();
                        let key = name.to_lowercase();
                        let rating = |perf: &str| {
                            let perfs = raw.perfs.0.as_ref()?;
                            perfs.get(perf)?.0.as_ref()?.rating.0
                        };
                        let entry = by_name.entry(key.clone()).or_insert_with(|| FollowedUser {
                            username: name.clone(),
                            title: raw.title.0.clone(),
                            ratings: FollowedRatings {
                                bullet: rating("bullet"),
                                blitz: rating("blitz"),
                                rapid: rating("rapid"),
                                classical: rating("classical"),
                            },
                            followed_by: Vec::new(),
                            already_added: added.contains(&key),
                            dismissed: dismissed.contains(&key),
                        });
                        entry.followed_by.push(row.username.clone());
                        following.insert(key, user);
                    }
                }
                Err(failure) => {
                    let denied = failure.kind == Some(ErrorKind::Login);
                    self.host.log(
                        Level::Warn,
                        "lichess",
                        &format!(
                            "Could not load followed users: {} {}",
                            row.username, failure.message
                        ),
                    );
                    problems.push(FollowingProblem {
                        account: row.username.clone(),
                        message: if denied {
                            kchess_contracts::said::LICHESS_NEEDS_PERMISSION_TO_READ_FOLLOWS
                        } else {
                            failure.said
                        },
                        needs_reconnect: denied,
                    });
                }
            }
        }
        if epoch != self.login_epoch() {
            return Err(CoreError::new(
                kchess_contracts::said::LOGIN_WAS_CANCELLED_BY_LOGOUT,
            ));
        }
        {
            let mut last = lock(&self.last_following);
            last.clear();
            last.extend(following);
            self.last_following_epoch.store(epoch, Ordering::SeqCst);
        }
        let mut users: Vec<FollowedUser> = by_name.into_values().collect();
        users.sort_by_key(|a| a.username.to_lowercase());
        users.truncate(1000);
        Ok(FollowingReport { users, problems })
    }

    pub async fn prime_profiles(&self, usernames: &[String]) -> CoreResult<()> {
        let snapshot_epoch = self.last_following_epoch.load(Ordering::SeqCst);
        let current = || self.login_epoch() == snapshot_epoch;
        if self.login_epoch() != snapshot_epoch {
            return Ok(());
        }
        let last = lock(&self.last_following).clone();
        for name in usernames {
            let Some(user) = last.get(&name.to_lowercase()) else {
                continue;
            };
            let key = profile_key(name, "profile");
            if let Err(cause) = self.store.write_api_cache(&key, user, &current).await {
                self.host.log(
                    Level::Debug,
                    "lichess",
                    &format!("Profile prime write failed: {name} {}", cause.message),
                );
            }
        }
        Ok(())
    }

    pub async fn profile(&self, username: &str) -> CoreResult<LichessUser> {
        let key = profile_key(username, "profile");
        let raw = self
            .cached_fetch(&key, username, || async {
                let auth = self.client.counted(username, UsageKind::Profile);
                self.client
                    .get(&format!("/api/user/{}", path_segment(username)), &auth)
                    .read_json::<Value>()
                    .await
                    .map_err(|failure| no_such_user(username, failure))
            })
            .await?;
        decoded(&raw, "profile")
    }

    pub async fn player_perf(&self, username: &str, perf: PerfType) -> CoreResult<PerfStats> {
        let path = format!(
            "/api/user/{}/perf/{}",
            path_segment(username),
            path_segment(perf.as_str())
        );
        let raw: PerfResponse = self
            .client
            .get(&path, &self.anonymous(UsageKind::Profile))
            .read_json()
            .await
            .map_err(|failure| no_such_user(username, failure))?;
        Ok(perf_stats(perf, raw))
    }

    pub async fn send_message(
        &self,
        account: &str,
        username: &str,
        text: &str,
    ) -> CoreResult<Reply<()>> {
        self.as_account(account, UsageKind::Profile, |auth| async move {
            self.client
                .post(&format!("/inbox/{}", path_segment(username)), &auth)
                .form(&[("text", text)])
                .read_json::<Value>()
                .await
                .map(|_| ())
        })
        .await
    }

    pub async fn crosstable(&self, a: &str, b: &str) -> CoreResult<Crosstable> {
        let raw: CrosstableRaw = self
            .client
            .get(
                &format!("/api/crosstable/{}/{}", path_segment(a), path_segment(b)),
                &self.anonymous(UsageKind::Profile),
            )
            .query(&[("matchup", "true")])
            .read_json()
            .await?;
        Ok(Crosstable {
            users: lower_keys(raw.users),
            nb_games: raw.nb_games,
            matchup: raw.matchup.map(|matchup| CrosstableMatchup {
                users: lower_keys(matchup.users),
                nb_games: matchup.nb_games,
            }),
        })
    }

    pub async fn rating_history(&self, username: &str) -> CoreResult<Vec<RatingSeries>> {
        let key = profile_key(username, "rating");
        let raw = self
            .cached_fetch(&key, username, || async {
                let path = format!("/api/user/{}/rating-history", path_segment(username));
                self.as_any_account(Some(username), UsageKind::Profile, |auth| {
                    let path = &path;
                    async move { self.client.get(path, &auth).read_json::<Value>().await }
                })
                .await
                .map_err(|failure| no_such_user(username, failure))
            })
            .await?;
        decoded(&raw, "rating history")
    }
}

pub(crate) fn read_game(value: &Value) -> CoreResult<GameJson> {
    GameJson::deserialize(value).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_GAME_RECORD,
            cause,
        )
    })
}

pub(crate) fn no_such_user(username: &str, error: CoreError) -> CoreError {
    if error.kind == Some(ErrorKind::NotFound) {
        CoreError::new(kchess_contracts::said::no_such_lichess_user(
            username.to_string(),
        ))
        .with_kind(ErrorKind::NotFound)
    } else {
        error
    }
}

pub(crate) fn login_unavailable(account: &str) -> CoreError {
    CoreError::new(
        kchess_contracts::said::s_lichess_login_is_unavailable_reconnect_it(account.to_string()),
    )
    .with_kind(ErrorKind::Login)
}

#[derive(Debug, Deserialize)]
struct CrosstableRaw {
    #[serde(default)]
    users: BTreeMap<String, f64>,
    #[serde(default, rename = "nbGames")]
    nb_games: i64,
    #[serde(default)]
    matchup: Option<CrosstableMatchupRaw>,
}

#[derive(Debug, Deserialize)]
struct CrosstableMatchupRaw {
    #[serde(default)]
    users: BTreeMap<String, f64>,
    #[serde(default, rename = "nbGames")]
    nb_games: i64,
}

fn finished_pgn(pgn: &str) -> bool {
    pgn.lines()
        .take_while(|line| line.starts_with('['))
        .find_map(|line| line.strip_prefix("[Result \"")?.strip_suffix("\"]"))
        .and_then(GameResult::from_key)
        .is_some_and(GameResult::is_decided)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_segments_are_encoded() {
        assert_eq!(path_segment("Magnus_C-1"), "Magnus_C-1");
        assert_eq!(path_segment("a/b c"), "a%2Fb%20c");
        for dots in [".", ".."] {
            let url = reqwest::Url::parse(&format!(
                "https://lichess.org/api/broadcast/{}/x",
                path_segment(dots)
            ))
            .unwrap();
            assert!(url.path().starts_with("/api/broadcast/%252E"), "{url}");
        }
    }

    #[test]
    fn a_game_is_seen_from_its_account() {
        let raw: GameJson = serde_json::from_str(
            r#"{"id":"abcdefgh","createdAt":1,"lastMoveAt":2,"rated":true,"speed":"blitz",
                "perf":"blitz","status":"mate","winner":"black",
                "players":{"white":{"user":{"name":"Bob"},"rating":1400},
                           "black":{"user":{"name":"Alice"},"rating":1500,"ratingDiff":-8}},
                "opening":{"name":"Sicilian"},"moves":"e4 c5"}"#,
        )
        .unwrap();
        let game = normalize_game(&raw, "alice");
        assert_eq!(game.color, Color::Black);
        assert_eq!(game.opponent, "Bob");
        assert_eq!(game.opponent_rating, Some(1400));
        assert_eq!(game.player_rating, Some(1500));
        assert_eq!(game.rating_diff, Some(-8));
        assert_eq!(game.opening.as_deref(), Some("Sicilian"));
    }
}
