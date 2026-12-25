use kchess_contracts::{CoreEvent, HostAsk, HostReply, HostRequest};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use kchess_contracts::error::Result as CoreResult;
use kchess_contracts::types::{LichessGame, StoredReview};
use kchess_core_base::capabilities::Capabilities;
use kchess_core_base::connectivity::Connectivity;
use kchess_core_base::host::{Host, Level};
use kchess_core_lichess::lichess::accounts::{AccountRow, CachedValue, LichessStore};
use kchess_core_lichess::lichess::client::TokenSource;
use serde_json::Value;

pub use kchess_testkit::loopback::{Fixture, REQUEST_WAIT, Reply, Request, Step, serve};
pub use kchess_testkit::sized_head;

pub fn ndjson(lines: &[Value]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

pub type BrowserFn = Box<dyn Fn(String) + Send + Sync>;

#[derive(Default)]
pub struct Recording {
    pub logs: Mutex<Vec<(Level, String, String)>>,
    pub events: Mutex<Vec<(String, Value)>>,
    pub usage: Mutex<Vec<Value>>,
    pub capabilities: Mutex<Option<Arc<Capabilities>>>,
    pub answers: Mutex<HashMap<String, Value>>,
    pub opened: Mutex<Vec<String>>,
    pub browser: Mutex<Option<BrowserFn>>,
    pub connectivity: Mutex<Option<Arc<Connectivity>>>,
}

impl Recording {
    pub fn logged(&self) -> String {
        self.logs
            .lock()
            .unwrap()
            .iter()
            .map(|(_, scope, message)| format!("[{scope}] {message}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn usage_events(&self) -> Vec<Value> {
        self.usage.lock().unwrap().clone()
    }
}

impl kchess_core_store::usage::Meter for Recording {
    fn count(
        &self,
        account: &str,
        kind: kchess_contracts::types::UsageKind,
        requests: u64,
        bytes: u64,
    ) {
        self.usage.lock().unwrap().push(serde_json::json!({
            "account": account,
            "category": kind,
            "requests": requests,
            "bytes": bytes,
        }));
    }
}

impl Host for Recording {
    fn connectivity(&self) -> Option<Arc<Connectivity>> {
        self.connectivity.lock().unwrap().clone()
    }

    fn log(&self, level: Level, scope: &str, message: &str) {
        self.logs
            .lock()
            .unwrap()
            .push((level, scope.to_string(), message.to_string()));
    }

    fn emit(&self, event: CoreEvent) {
        let (event, payload) = (event.name(), event.into_payload().unwrap());
        self.events
            .lock()
            .unwrap()
            .push((event.to_string(), payload.clone()));
        if event != "host:request" {
            return;
        }
        let Ok(ask) = serde_json::from_value::<HostAsk>(payload) else {
            return;
        };
        let capabilities = self.capabilities.lock().unwrap().clone();
        let answer = match ask.request {
            HostRequest::OpenExternal(url) => {
                self.opened.lock().unwrap().push(url.clone());
                if let Some(browser) = self.browser.lock().unwrap().as_ref() {
                    browser(url);
                }
                HostReply::done()
            }
            HostRequest::SecretsEncrypt(plain) => {
                HostReply::Value(Value::from(format!("enc:{plain}")))
            }
            request => match self.answers.lock().unwrap().get(request.kind()) {
                Some(value) => HostReply::Value(value.clone()),
                None => HostReply::Error(format!("No answer for {}.", request.kind())),
            },
        };
        if let Some(capabilities) = capabilities {
            tokio::spawn(async move {
                capabilities.reply(ask.id, answer);
            });
        }
    }
}

pub fn default_answers() -> HashMap<String, Value> {
    let mut answers = HashMap::new();
    answers.insert("secrets.available".to_string(), Value::Bool(true));
    answers.insert("focus".to_string(), Value::Null);
    answers
}

pub fn capabilities_for(host: &Arc<Recording>) -> Arc<Capabilities> {
    let capabilities = Arc::new(Capabilities::new(Arc::clone(host) as Arc<dyn Host>));
    *host.capabilities.lock().unwrap() = Some(Arc::clone(&capabilities));
    capabilities
}

pub fn no_challenges() -> Reply {
    Reply::Json(200, r#"{"in":[],"out":[]}"#.into())
}

pub fn http_client() -> reqwest::Client {
    kchess_core_lichess::lichess::client::http_client_builder()
        .no_proxy()
        .build()
        .expect("http client")
}

#[derive(Default)]
pub struct MemoryStore {
    pub cache_write_gate: Mutex<
        Option<(
            tokio::sync::oneshot::Sender<()>,
            tokio::sync::oneshot::Receiver<()>,
        )>,
    >,
    pub accounts: Mutex<Vec<AccountRow>>,
    pub games: Mutex<Vec<LichessGame>>,
    pub cursors: Mutex<HashMap<String, i64>>,
    pub pending: Mutex<HashMap<String, Vec<String>>>,
    pub cache: Mutex<HashMap<String, CachedValue>>,
    pub logins: Mutex<Vec<(String, String)>>,
    pub dismissed: Mutex<Vec<String>>,
    pub reviews: Mutex<Vec<StoredReview>>,
    pub checked: Mutex<Vec<String>>,
}

impl MemoryStore {
    pub fn with_accounts(rows: &[(&str, bool)]) -> Arc<MemoryStore> {
        let store = MemoryStore::default();
        *store.accounts.lock().unwrap() = rows
            .iter()
            .map(|(name, connected)| AccountRow {
                username: name.to_string(),
                connected: *connected,
                last_synced_at: None,
            })
            .collect();
        Arc::new(store)
    }
}

impl LichessStore for MemoryStore {
    fn accounts<'a>(&'a self) -> futures_util::future::BoxFuture<'a, CoreResult<Vec<AccountRow>>> {
        Box::pin(async move { Ok(self.accounts.lock().unwrap().clone()) })
    }

    fn dismissed_friends<'a>(
        &'a self,
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Vec<String>>> {
        Box::pin(async move { Ok(self.dismissed.lock().unwrap().clone()) })
    }

    fn pending_game_ids<'a>(
        &'a self,
        account: &'a str,
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Vec<String>>> {
        Box::pin(async move {
            Ok(self
                .pending
                .lock()
                .unwrap()
                .get(&account.to_lowercase())
                .cloned()
                .unwrap_or_default())
        })
    }

    fn save_games_page<'a>(
        &'a self,
        account: &'a str,
        games: &'a [LichessGame],
        reviews: &'a [StoredReview],
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            if !current() {
                return Err(kchess_contracts::error::CoreError::new(
                    kchess_contracts::said::Said::data("Sync was cancelled."),
                ));
            }
            let mut stored = self.games.lock().unwrap();
            for game in games {
                if !stored
                    .iter()
                    .any(|known| known.id == game.id && known.account == account)
                {
                    stored.push(game.clone());
                }
            }
            self.reviews.lock().unwrap().extend(reviews.iter().cloned());
            Ok(())
        })
    }

    fn save_reviews<'a>(
        &'a self,
        reviews: &'a [StoredReview],
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Vec<StoredReview>>> {
        Box::pin(async move {
            if !current() {
                return Err(kchess_contracts::error::CoreError::new(
                    kchess_contracts::said::Said::data("Sync was cancelled."),
                ));
            }
            self.reviews.lock().unwrap().extend(reviews.iter().cloned());
            Ok(reviews.to_vec())
        })
    }

    fn save_synced_play_time<'a>(
        &'a self,
        _account: &'a str,
        _play_time: i64,
        _current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>> {
        Box::pin(async { Ok(()) })
    }

    fn receives_challenges<'a>(&'a self) -> futures_util::future::BoxFuture<'a, CoreResult<bool>> {
        Box::pin(async { Ok(true) })
    }

    fn mark_checked<'a>(
        &'a self,
        ids: &'a [String],
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            if !current() {
                return Err(kchess_contracts::error::CoreError::aborted(
                    kchess_contracts::said::Said::data("Sync was cancelled."),
                ));
            }
            self.checked.lock().unwrap().extend(ids.iter().cloned());
            Ok(())
        })
    }

    fn save_games_cursor<'a>(
        &'a self,
        account: &'a str,
        synced_at: i64,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            if !current() {
                return Err(kchess_contracts::error::CoreError::new(
                    kchess_contracts::said::Said::data("Sync was cancelled."),
                ));
            }
            self.cursors
                .lock()
                .unwrap()
                .insert(account.to_lowercase(), synced_at);
            if let Some(row) = self
                .accounts
                .lock()
                .unwrap()
                .iter_mut()
                .find(|row| row.username.eq_ignore_ascii_case(account))
            {
                row.last_synced_at = Some(synced_at);
            }
            Ok(())
        })
    }

    fn read_api_cache<'a>(
        &'a self,
        key: &'a str,
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Option<CachedValue>>> {
        Box::pin(async move { Ok(self.cache.lock().unwrap().get(key).cloned()) })
    }

    fn write_api_cache<'a>(
        &'a self,
        key: &'a str,
        value: &'a Value,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            let gate = self.cache_write_gate.lock().unwrap().take();
            if let Some((started, release)) = gate {
                let _ = started.send(());
                release.await.expect("release cache write");
            }

            if !current() {
                return Ok(());
            }
            self.cache.lock().unwrap().insert(
                key.to_string(),
                CachedValue {
                    value: value.clone(),
                    fetched_at: 1,
                },
            );
            Ok(())
        })
    }

    fn save_login<'a>(
        &'a self,
        username: &'a str,
        ciphertext: &'a str,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            if !current() {
                return Err(kchess_contracts::error::CoreError::aborted(
                    kchess_contracts::said::Said::data("Login was cancelled by logout."),
                ));
            }
            self.logins
                .lock()
                .unwrap()
                .push((username.to_string(), ciphertext.to_string()));
            let mut accounts = self.accounts.lock().unwrap();
            accounts.retain(|row| !row.username.eq_ignore_ascii_case(username));
            accounts.push(AccountRow {
                username: username.to_string(),
                connected: true,
                last_synced_at: None,
            });
            Ok(())
        })
    }
}

#[derive(Default)]
pub struct MemoryTokens {
    pub tokens: Mutex<HashMap<String, String>>,
}

impl MemoryTokens {
    pub fn with(tokens: &[(&str, &str)]) -> Arc<MemoryTokens> {
        let source = MemoryTokens::default();
        for (name, token) in tokens {
            source
                .tokens
                .lock()
                .unwrap()
                .insert(name.to_lowercase(), token.to_string());
        }
        Arc::new(source)
    }
}

impl TokenSource for MemoryTokens {
    fn token<'a>(&'a self, account: &'a str) -> BoxFuture<'a, CoreResult<Option<String>>> {
        Box::pin(async move {
            Ok(self
                .tokens
                .lock()
                .unwrap()
                .get(&account.to_lowercase())
                .cloned())
        })
    }
}

pub fn game_json(id: &str, created_at: i64, white: &str, black: &str) -> Value {
    serde_json::json!({
        "id": id,
        "createdAt": created_at,
        "lastMoveAt": created_at + 1000,
        "rated": true,
        "speed": "blitz",
        "perf": "blitz",
        "status": "mate",
        "winner": "white",
        "players": {
            "white": { "user": { "name": white }, "rating": 1500, "ratingDiff": 8 },
            "black": { "user": { "name": black }, "rating": 1400, "ratingDiff": -8 }
        },
        "opening": { "name": "Sicilian" },
        "moves": "e4 c5"
    })
}

pub fn lichess_service(
    base: &str,
    host: &Arc<Recording>,
    store: Arc<dyn LichessStore>,
    tokens: Arc<dyn TokenSource>,
) -> Arc<kchess_core_lichess::lichess::accounts::Lichess> {
    lichess_service_with_idle(
        base,
        host,
        store,
        tokens,
        kchess_core_lichess::lichess::stream::IDLE,
    )
}

pub fn lichess_service_with_idle(
    base: &str,
    host: &Arc<Recording>,
    store: Arc<dyn LichessStore>,
    tokens: Arc<dyn TokenSource>,
    idle: Duration,
) -> Arc<kchess_core_lichess::lichess::accounts::Lichess> {
    use kchess_core_lichess::lichess::client::LichessClient;
    use kchess_core_lichess::lichess::policy::Policy;
    let policy = Policy::with_timeout(
        Arc::clone(host) as Arc<dyn Host>,
        Arc::clone(host) as Arc<dyn kchess_core_store::usage::Meter>,
        http_client(),
        tokio_util::sync::CancellationToken::new(),
        Duration::from_secs(5),
    );
    let client = LichessClient::with_base(base, policy).with_stream_idle(idle);
    Arc::new(kchess_core_lichess::lichess::accounts::Lichess::new(
        client,
        capabilities_for(host),
        store,
        tokens,
        Arc::clone(host) as Arc<dyn Host>,
    ))
}

pub fn form_fields(body: &str) -> Vec<(String, String)> {
    reqwest::Url::parse(&format!("http://fixture/?{body}"))
        .map(|url| {
            url.query_pairs()
                .map(|(key, value)| (key.into_owned(), value.into_owned()))
                .collect()
        })
        .unwrap_or_default()
}

pub fn form_field(body: &str, name: &str) -> Option<String> {
    form_fields(body)
        .into_iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}
