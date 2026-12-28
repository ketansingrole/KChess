use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use kchess_contracts::types::UsageKind;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

#[doc(hidden)]
pub use super::policy::Lane;
use super::policy::{Admitted, Policy, Usage};
use super::stream::{Followed, LineOptions, read_chunks, read_lines};
use kchess_contracts::error::{CoreError, ErrorKind, Result};

pub const BASE_URL: &str = crate::sources::LICHESS.url;

pub fn http_client_builder() -> reqwest::ClientBuilder {
    kchess_host::http::client()
        .user_agent(kchess_contracts::USER_AGENT)
        .connect_timeout(super::policy::REQUEST_TIMEOUT)
}

#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct TextLimit<'a> {
    pub utf16_units: usize,
    pub message: &'a kchess_contracts::said::Said,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[doc(hidden)]
pub struct LichessError {
    pub status: u16,
    pub endpoint: String,
    pub detail: String,
}

impl LichessError {
    pub(crate) fn kind(&self) -> ErrorKind {
        match self.status {
            401 => ErrorKind::Login,
            403 if self.mentions_login() => ErrorKind::Login,
            400 | 403 | 409 | 422 => ErrorKind::Refused,
            404 | 410 => ErrorKind::NotFound,
            429 => ErrorKind::RateLimited,
            _ => ErrorKind::Unavailable,
        }
    }

    #[doc(hidden)]
    pub fn message(&self) -> kchess_contracts::said::Said {
        use kchess_contracts::said::{self, Said};
        let reason = self.reason().map(Said::data);
        match self.kind() {
            ErrorKind::Login => match self.missing_feature_scopes().as_slice() {
                [] => said::LICHESS_NO_LONGER_ACCEPTS_THIS_ACCOUNTS_LOGIN,
                missing => said::lichess_has_not_yet_allowed_kchess_to(said::listed(
                    missing.iter().map(|scope| scope.lets_kchess.clone()),
                )),
            },
            ErrorKind::Refused => reason.unwrap_or(said::LICHESS_REFUSED_THIS),
            ErrorKind::NotFound => reason
                .filter(|reason| {
                    !reason
                        .english()
                        .trim_end_matches('.')
                        .eq_ignore_ascii_case("not found")
                })
                .unwrap_or(said::LICHESS_HAS_NO_SUCH_THING),
            ErrorKind::RateLimited => said::LICHESS_ASKED_KCHESS_TO_SLOW_DOWN_TRY,
            _ => said::LICHESS_ISNT_WORKING_RIGHT_NOW_TRY_AGAIN,
        }
    }

    pub(crate) fn technical(&self) -> String {
        if self.detail.is_empty() {
            format!("Lichess {} from {}", self.status, self.endpoint)
        } else {
            format!(
                "Lichess {} from {}: {}",
                self.status, self.endpoint, self.detail
            )
        }
    }

    fn reason(&self) -> Option<String> {
        let parsed: Option<Value> = serde_json::from_str(&self.detail).ok();
        let text = match &parsed {
            Some(Value::Object(fields)) => fields
                .get("error")
                .or_else(|| fields.get("message"))
                .and_then(Value::as_str)?
                .to_string(),
            Some(Value::String(text)) => text.clone(),
            Some(_) => return None,
            None => self.detail.clone(),
        };
        let text = text.trim();
        let plain =
            !text.is_empty() && text.chars().count() <= 160 && !text.contains(['{', '<', '[']);
        plain.then(|| {
            let mut chars = text.chars();
            let mut sentence: String = chars
                .next()
                .into_iter()
                .flat_map(char::to_uppercase)
                .collect();
            sentence.push_str(chars.as_str());
            if !sentence.ends_with(['.', '!', '?']) {
                sentence.push('.');
            }
            sentence
        })
    }

    pub(crate) fn missing_feature_scopes(&self) -> Vec<super::oauth::scopes::FeatureScope> {
        if self.status != 403 {
            return Vec::new();
        }
        super::oauth::scopes::feature_scopes_named_in(&self.detail)
    }

    fn mentions_login(&self) -> bool {
        let detail = self.detail.to_ascii_lowercase();
        ["scope", "token", "oauth", "permission"]
            .iter()
            .any(|word| detail.contains(word))
    }
}

impl From<LichessError> for CoreError {
    fn from(error: LichessError) -> CoreError {
        CoreError::new(error.message()).with_kind(error.kind())
    }
}

pub(crate) fn lichess_error(status: u16, body: Option<Value>, endpoint: &str) -> LichessError {
    LichessError {
        status,
        endpoint: endpoint.to_string(),
        detail: kchess_readers::lichess::error_detail(Some(f64::from(status)), body.as_ref()),
    }
}

#[doc(hidden)]
pub fn urlencoded<K: AsRef<str>, V: AsRef<str>>(pairs: &[(K, V)]) -> String {
    let Ok(mut url) = reqwest::Url::parse("http://localhost/") else {
        return String::new();
    };
    url.query_pairs_mut().extend_pairs(
        pairs
            .iter()
            .map(|(key, value)| (key.as_ref(), value.as_ref())),
    );
    url.query().unwrap_or("").to_string()
}

pub trait TokenSource: Send + Sync {
    fn token<'a>(&'a self, account: &'a str) -> BoxFuture<'a, Result<Option<String>>>;
}

#[derive(Clone, PartialEq, Eq)]
#[doc(hidden)]
pub struct Auth {
    usage: Usage,
    token: Option<String>,
}

impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Auth")
            .field("usage", &self.usage)
            .field("signed_in", &self.token.is_some())
            .finish()
    }
}

impl Auth {
    #[must_use]
    pub(crate) fn signed(&self) -> bool {
        self.token.is_some()
    }

    #[doc(hidden)]
    pub fn with_token(mut self, token: impl Into<String>) -> Auth {
        self.token = Some(token.into());
        self
    }
}

#[derive(Debug, Default)]
enum Body {
    #[default]
    Empty,
    Form(String),
    Text(String),
    Json(Vec<u8>),
    TextStream(reqwest::Body),
}

#[must_use]
pub struct Request<'c> {
    client: &'c LichessClient,
    method: reqwest::Method,
    path: String,
    query: Vec<(String, String)>,
    body: Body,
    accept: Option<&'static str>,
    auth: Auth,
    lane: Lane,
    cancel: CancellationToken,
    max_bytes: Option<(usize, kchess_contracts::said::Said)>,
    heartbeats: bool,
    keep_alive: Option<Duration>,
}

impl<'c> Request<'c> {
    pub(crate) fn query<K: AsRef<str>, V: AsRef<str>>(mut self, pairs: &[(K, V)]) -> Self {
        self.query.extend(
            pairs
                .iter()
                .map(|(key, value)| (key.as_ref().to_string(), value.as_ref().to_string())),
        );
        self
    }

    #[doc(hidden)]
    pub fn form<K: AsRef<str>, V: AsRef<str>>(mut self, pairs: &[(K, V)]) -> Self {
        self.body = Body::Form(urlencoded(pairs));
        self.accept.get_or_insert("application/json");
        self
    }

    #[doc(hidden)]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.body = Body::Text(text.into());
        self
    }

    pub(crate) fn text_stream(mut self, body: reqwest::Body) -> Self {
        self.body = Body::TextStream(body);
        self
    }

    pub(crate) fn json(mut self, body: &Value) -> Self {
        self.body = Body::Json(serde_json::to_vec(body).unwrap_or_default());
        self.accept.get_or_insert("application/json");
        self
    }

    #[doc(hidden)]
    pub fn accept(mut self, accept: &'static str) -> Self {
        self.accept = Some(accept);
        self
    }

    #[doc(hidden)]
    pub fn lane(mut self, lane: Lane) -> Self {
        self.lane = lane;
        self
    }

    #[doc(hidden)]
    pub fn cancel(mut self, cancel: &CancellationToken) -> Self {
        self.cancel = cancel.clone();
        self
    }

    pub(crate) fn heartbeats(mut self) -> Self {
        self.heartbeats = true;
        self
    }

    #[doc(hidden)]
    pub fn kept_alive(mut self, every: Duration) -> Self {
        self.keep_alive = Some(every);
        self
    }

    pub(crate) fn max_bytes(mut self, bytes: usize, message: kchess_contracts::said::Said) -> Self {
        self.max_bytes = Some((bytes, message));
        self
    }

    fn endpoint(&self) -> String {
        format!("{} {}", self.method, self.path)
    }

    fn url(&self) -> Result<reqwest::Url> {
        let mut url = self.client.url(&self.path)?;
        if !self.query.is_empty() {
            url.query_pairs_mut().extend_pairs(
                self.query
                    .iter()
                    .map(|(key, value)| (key.as_str(), value.as_str())),
            );
        }
        Ok(url)
    }

    async fn admit(&mut self) -> Result<Admitted> {
        let policy = &self.client.policy;
        let mut builder = policy.http().request(self.method.clone(), self.url()?);
        if let Some(accept) = self.accept {
            builder = builder.header(reqwest::header::ACCEPT, accept);
        }
        if let Some(token) = &self.auth.token {
            builder = builder.bearer_auth(token);
        }
        builder = match std::mem::take(&mut self.body) {
            Body::Empty => builder,
            Body::Form(text) => builder
                .header(
                    reqwest::header::CONTENT_TYPE,
                    "application/x-www-form-urlencoded",
                )
                .body(text),
            Body::Text(text) => builder
                .header(reqwest::header::CONTENT_TYPE, "text/plain")
                .body(text),
            Body::Json(bytes) => builder
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(bytes),
            Body::TextStream(body) => builder
                .header(reqwest::header::CONTENT_TYPE, "text/plain")
                .body(body),
        };
        let request = builder.build().map_err(|cause| {
            CoreError::caused_by(kchess_contracts::said::INVALID_LICHESS_REQUEST, cause)
        })?;
        policy
            .send(request, self.lane, &self.auth.usage, &self.cancel)
            .await
    }

    fn failed(&self, error: LichessError) -> CoreError {
        self.client.policy.log_warning(&error.technical());
        if error.kind() == ErrorKind::Login {
            self.client
                .policy
                .wanted_scopes()
                .want(&error.missing_feature_scopes());
        }
        error.into()
    }

    async fn refused(&self, response: reqwest::Response) -> CoreError {
        let status = response.status().as_u16();
        match self.body_text(response, None, false).await {
            Ok(text) => self.failed(lichess_error(status, body_value(&text), &self.endpoint())),
            Err(error) => error,
        }
    }

    async fn body_text(
        &self,
        response: reqwest::Response,
        limit: Option<TextLimit<'_>>,
        streamed: bool,
    ) -> Result<String> {
        let max = self.max_bytes.clone().unwrap_or((MAX_BODY, LARGE_BODY));
        if streamed {
            return read_body(response, &self.cancel, max, limit).await;
        }
        let silence = self.client.policy.timeout();
        let silent = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let body = until_silent(response, silence, Arc::clone(&silent));
        let read = read_stream_body(body, &self.cancel, max, limit);
        let answer = tokio::time::timeout(BODY_CEILING.max(silence), read).await;
        match answer {
            Ok(Err(_)) if silent.load(std::sync::atomic::Ordering::SeqCst) => {
                Err(super::policy::timed_out())
            }
            Ok(answer) => answer,
            Err(_) => Err(super::policy::timed_out()),
        }
    }

    #[doc(hidden)]
    pub async fn read_text(self, limit: Option<TextLimit<'_>>) -> Result<String> {
        self.text_with(limit, None).await.map(|(text, _)| text)
    }

    pub(crate) async fn read_text_and_header(
        self,
        limit: Option<TextLimit<'_>>,
        name: &str,
    ) -> Result<(String, Option<String>)> {
        self.text_with(limit, Some(name)).await
    }

    async fn text_with(
        mut self,
        limit: Option<TextLimit<'_>>,
        header: Option<&str>,
    ) -> Result<(String, Option<String>)> {
        let Admitted { response, hold } = self.admit().await?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            drop(hold);
            return Err(self.refused(response).await);
        }
        let asked = self.client.url(&self.path)?;
        let page = response.url().path() != asked.path()
            && response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.starts_with("text/html"));
        if page {
            drop(hold);
            return Err(self.failed(LichessError {
                status,
                endpoint: self.endpoint(),
                detail: "unexpected page response".to_string(),
            }));
        }
        let streamed = self.lane.streamed()
            || response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.contains("ndjson"));
        let header = header.and_then(|name| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        });
        let text = self.body_text(response, limit, streamed).await;
        hold.release(connection_broke(&text));
        Ok((text?, header))
    }

    #[doc(hidden)]
    pub async fn read_json<T: DeserializeOwned>(self) -> Result<T> {
        let path = self.path.clone();
        let endpoint = self.endpoint();
        let text = self.read_text(None).await?;
        if text.trim().is_empty() {
            return Err(LichessError {
                status: 200,
                endpoint,
                detail: "empty response".to_string(),
            }
            .into());
        }
        serde_json::from_str(&text).map_err(|cause| {
            CoreError::wrap(
                kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_RESPONSE,
                format_args!("{path}: {cause}"),
            )
        })
    }

    pub(crate) async fn read_header(mut self, name: &str) -> Result<Option<String>> {
        let Admitted { response, hold } = self.admit().await?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            drop(hold);
            return Err(self.refused(response).await);
        }
        let value = response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        drop(hold);
        Ok(value)
    }

    pub(crate) async fn send(self) -> Result<()> {
        self.read_text(None).await.map(|_| ())
    }

    #[doc(hidden)]
    pub async fn lines<F>(self, on_open: impl FnOnce(), on_line: F) -> Result<()>
    where
        F: FnMut(&str) -> Result<()>,
    {
        self.follow(on_open, on_line).await?.ended()
    }

    pub(crate) async fn follow<F>(mut self, on_open: impl FnOnce(), on_line: F) -> Result<Followed>
    where
        F: FnMut(&str) -> Result<()>,
    {
        self.accept = Some("application/x-ndjson");
        let Admitted { response, hold } = self.admit().await?;
        if !response.status().is_success() {
            drop(hold);
            return Err(self.refused(response).await);
        }
        on_open();
        let body = self
            .client
            .policy
            .metered(response.bytes_stream(), &self.auth.usage);
        let idle = self.keep_alive.map_or(self.client.stream_idle, |every| {
            self.client
                .stream_idle
                .min(super::stream::stalled_after(every))
        });
        let options = LineOptions {
            idle,
            heartbeats: self.heartbeats,
            ..LineOptions::default()
        };
        let outcome = read_lines(Box::pin(body), &self.cancel, &options, on_line).await;
        hold.release(connection_broke(&outcome) || matches!(outcome, Ok(Followed::Stalled)));
        outcome
    }

    pub(crate) async fn records<T, U>(
        self,
        what: &str,
        max: usize,
        keep: impl FnMut(T) -> Option<U>,
    ) -> Result<Vec<U>>
    where
        T: DeserializeOwned,
    {
        let mut kept = Vec::new();
        self.records_into(&mut kept, what, max, keep).await?;
        Ok(kept)
    }

    pub(crate) async fn records_until_dropped<T>(
        self,
        what: &str,
    ) -> Result<(Vec<T>, Option<CoreError>)>
    where
        T: DeserializeOwned,
    {
        let mut kept = Vec::new();
        match self.records_into(&mut kept, what, usize::MAX, Some).await {
            Ok(()) => Ok((kept, None)),
            Err(cause) if matches!(cause.kind, Some(ErrorKind::Offline | ErrorKind::TimedOut)) => {
                Ok((kept, Some(cause)))
            }
            Err(cause) => Err(cause),
        }
    }

    async fn records_into<T, U>(
        self,
        kept: &mut Vec<U>,
        what: &str,
        max: usize,
        mut keep: impl FnMut(T) -> Option<U>,
    ) -> Result<()>
    where
        T: DeserializeOwned,
    {
        self.lines(
            || {},
            |line| {
                let record = serde_json::from_str::<T>(line).map_err(|cause| {
                    CoreError::caused_by(
                        kchess_contracts::said::lichess_sent_an_unreadable_record(what.to_string()),
                        cause,
                    )
                })?;
                if kept.len() < max
                    && let Some(item) = keep(record)
                {
                    kept.push(item);
                }
                Ok(())
            },
        )
        .await
    }

    pub(crate) async fn chunks<F>(self, on_chunk: F) -> Result<()>
    where
        F: FnMut(&str) -> Result<()>,
    {
        self.opened_chunks(|| {}, on_chunk).await
    }

    pub(crate) async fn opened_chunks<F>(
        mut self,
        on_open: impl FnOnce(),
        on_chunk: F,
    ) -> Result<()>
    where
        F: FnMut(&str) -> Result<()>,
    {
        let Admitted { response, hold } = self.admit().await?;
        if !response.status().is_success() {
            drop(hold);
            return Err(self.refused(response).await);
        }
        on_open();
        let body = self
            .client
            .policy
            .metered(response.bytes_stream(), &self.auth.usage);
        let idle = hold.is_export().then_some(self.client.stream_idle);
        let outcome = read_chunks(Box::pin(body), &self.cancel, idle, on_chunk).await;
        hold.release(connection_broke(&outcome));
        outcome
    }
}

#[derive(Clone)]
pub struct LichessClient {
    base: String,
    policy: Arc<Policy>,
    stream_idle: Duration,
}

impl LichessClient {
    pub(crate) fn new(policy: Arc<Policy>) -> LichessClient {
        LichessClient::with_base(BASE_URL, policy)
    }

    pub fn with_base(base: &str, policy: Arc<Policy>) -> LichessClient {
        LichessClient {
            base: base.trim_end_matches('/').to_string(),
            policy,
            stream_idle: super::stream::IDLE,
        }
    }

    pub(crate) fn policy(&self) -> &Arc<Policy> {
        &self.policy
    }

    pub(crate) fn base(&self) -> &str {
        &self.base
    }

    #[doc(hidden)]
    pub fn anonymous(&self, kind: UsageKind) -> Auth {
        self.counted("", kind)
    }

    #[doc(hidden)]
    pub fn counted(&self, account: &str, kind: UsageKind) -> Auth {
        Auth {
            usage: self.policy.usage(account, kind),
            token: None,
        }
    }

    #[doc(hidden)]
    pub async fn until_it_answers(&self) -> Result<()> {
        self.policy.until_an_answer(self.url(ASKED_OF)?).await
    }

    fn url(&self, path: &str) -> Result<reqwest::Url> {
        reqwest::Url::parse(&format!("{}{path}", self.base)).map_err(|cause| {
            CoreError::caused_by(kchess_contracts::said::INVALID_LICHESS_URL, cause)
        })
    }

    pub(crate) fn request(&self, method: reqwest::Method, path: &str, auth: &Auth) -> Request<'_> {
        Request {
            client: self,
            method,
            path: path.to_string(),
            query: Vec::new(),
            body: Body::Empty,
            accept: None,
            auth: auth.clone(),
            lane: Lane::Background,
            cancel: self.policy.lifetime().clone(),
            max_bytes: None,
            heartbeats: false,
            keep_alive: None,
        }
    }

    #[doc(hidden)]
    pub fn get(&self, path: &str, auth: &Auth) -> Request<'_> {
        self.request(reqwest::Method::GET, path, auth)
    }

    #[doc(hidden)]
    pub fn post(&self, path: &str, auth: &Auth) -> Request<'_> {
        self.request(reqwest::Method::POST, path, auth)
    }

    pub(crate) fn delete(&self, path: &str, auth: &Auth) -> Request<'_> {
        self.request(reqwest::Method::DELETE, path, auth)
    }
}

const ASKED_OF: &str = "/robots.txt";

fn connection_broke<T>(read: &Result<T>) -> bool {
    let kind = read.as_ref().err().and_then(|cause| cause.kind);
    matches!(kind, Some(ErrorKind::Offline | ErrorKind::TimedOut))
}

fn body_value(text: &str) -> Option<Value> {
    if text.is_empty() {
        return None;
    }
    Some(serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_string())))
}

const MAX_BODY: usize = 64 * 1024 * 1024;
const LARGE_BODY: kchess_contracts::said::Said =
    kchess_contracts::said::LICHESS_SENT_AN_UNEXPECTEDLY_LARGE_RESPONSE;

pub(crate) async fn read_body(
    response: reqwest::Response,
    cancel: &CancellationToken,
    max: (usize, kchess_contracts::said::Said),
    limit: Option<TextLimit<'_>>,
) -> Result<String> {
    let length = response.content_length();
    let body =
        futures_util::TryStreamExt::map_err(response.bytes_stream(), |cause| cause.to_string());
    read_stream_body((length, body), cancel, max, limit).await
}

const BODY_CEILING: Duration = Duration::from_secs(5 * 60);

type Measured<S> = (Option<u64>, S);

fn until_silent(
    response: reqwest::Response,
    silence: Duration,
    silent: Arc<std::sync::atomic::AtomicBool>,
) -> Measured<impl futures_util::Stream<Item = std::result::Result<impl AsRef<[u8]>, String>> + Send>
{
    use futures_util::StreamExt as _;
    let length = response.content_length();
    let chunks = futures_util::stream::unfold(Some(response.bytes_stream()), move |body| {
        let silent = Arc::clone(&silent);
        async move {
            let mut body = body?;
            match tokio::time::timeout(silence, body.next()).await {
                Err(_) => {
                    silent.store(true, std::sync::atomic::Ordering::SeqCst);
                    Some((Err("silent".to_string()), None))
                }
                Ok(None) => None,
                Ok(Some(chunk)) => Some((chunk.map_err(|cause| cause.to_string()), Some(body))),
            }
        }
    });
    (length, chunks)
}

async fn read_stream_body<B: AsRef<[u8]>>(
    (length, body): Measured<impl futures_util::Stream<Item = std::result::Result<B, String>>>,
    cancel: &CancellationToken,
    (max, too_large): (usize, kchess_contracts::said::Said),
    limit: Option<TextLimit<'_>>,
) -> Result<String> {
    if length.is_some_and(|length| length > max as u64) {
        return Err(CoreError::new(too_large.clone()));
    }
    let mut text = String::new();
    let mut units = 0usize;
    read_chunks(Box::pin(body), cancel, None, |chunk: &str| {
        if text.len() + chunk.len() > max {
            return Err(CoreError::new(too_large.clone()));
        }
        if let Some(limit) = limit {
            units = units.saturating_add(chunk.encode_utf16().count());
            if units > limit.utf16_units {
                return Err(CoreError::new(limit.message.clone()));
            }
        }
        text.push_str(chunk);
        Ok(())
    })
    .await?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use futures_util::StreamExt;

    use super::*;
    use crate::test_host::TestHost;
    use crate::usage::Unmetered;

    struct Exports {
        served: Mutex<u32>,
    }

    impl kchess_core_base::net::Transport for Exports {
        fn execute(&self, request: reqwest::Request) -> kchess_core_base::net::Answer {
            let first = {
                let mut served = self.served.lock().unwrap();
                *served += 1;
                *served == 1
            };
            let game = futures_util::stream::iter([Ok("[Event \"A\"]\n".into())]);
            let answered = if first {
                kchess_core_base::net::answer(
                    request.url().clone(),
                    200,
                    &[],
                    game.chain(futures_util::stream::pending()),
                )
            } else {
                kchess_core_base::net::answer(request.url().clone(), 200, &[], game)
            };
            Box::pin(async move { answered })
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_export_whose_body_stalls_ends_and_passes_the_export_lane_on() {
        let transport = Arc::new(Exports {
            served: Mutex::new(0),
        });
        let http = crate::net::Http::build(
            http_client_builder(),
            None,
            None,
            Some(Arc::clone(&transport) as Arc<dyn kchess_core_base::net::Transport>),
        )
        .unwrap();
        let policy = Policy::with_timeout(
            TestHost::quiet(),
            Arc::new(Unmetered),
            http,
            CancellationToken::new(),
            Duration::from_secs(5),
        );
        let client = LichessClient::with_base("http://lichess.test", policy);
        let auth = client.anonymous(UsageKind::Games);
        let export = |path: &'static str| {
            let (client, auth) = (client.clone(), auth.clone());
            async move {
                client
                    .get(path, &auth)
                    .lane(Lane::Export)
                    .chunks(|_| Ok(()))
                    .await
            }
        };
        let began = tokio::time::Instant::now();
        let stalled = tokio::spawn(export("/api/games/user/alice"));
        while *transport.served.lock().unwrap() == 0 {
            tokio::task::yield_now().await;
        }
        tokio::time::timeout(
            super::super::stream::IDLE * 2,
            export("/api/games/user/bob"),
        )
        .await
        .expect("the stalled export passes the lane on")
        .unwrap();
        assert_eq!(began.elapsed(), super::super::stream::IDLE);
        let stalled = stalled.await.unwrap().unwrap_err();
        assert_eq!(stalled.kind, Some(ErrorKind::TimedOut));
    }

    struct FallsSilent;

    impl kchess_core_base::net::Transport for FallsSilent {
        fn execute(&self, request: reqwest::Request) -> kchess_core_base::net::Answer {
            let opened = futures_util::stream::iter([Ok("\n".into())]);
            let answered = kchess_core_base::net::answer(
                request.url().clone(),
                200,
                &[],
                opened.chain(futures_util::stream::pending()),
            );
            Box::pin(async move { answered })
        }
    }

    async fn silent_for(keep_alive: Option<Duration>) -> Duration {
        let http = crate::net::Http::build(
            http_client_builder(),
            None,
            None,
            Some(Arc::new(FallsSilent) as Arc<dyn kchess_core_base::net::Transport>),
        )
        .unwrap();
        let policy = Policy::new(
            TestHost::quiet(),
            Arc::new(Unmetered),
            http,
            CancellationToken::new(),
        );
        let client = LichessClient::with_base("http://lichess.test", policy);
        let auth = client.anonymous(UsageKind::Other);
        let mut request = client
            .get("/api/stream/event", &auth)
            .lane(Lane::Live)
            .heartbeats();
        if let Some(every) = keep_alive {
            request = request.kept_alive(every);
        }
        let began = tokio::time::Instant::now();
        let stalled = request.lines(|| {}, |_| Ok(())).await.unwrap_err();
        assert!(stalled.message.contains("stalled"), "{}", stalled.message);
        began.elapsed()
    }

    #[tokio::test(start_paused = true)]
    async fn a_stream_lichess_keeps_alive_is_given_up_after_three_missed_keep_alives() {
        use super::super::stream::{EVENTS_KEEP_ALIVE, IDLE, SEEK_KEEP_ALIVE};
        assert_eq!(
            silent_for(Some(EVENTS_KEEP_ALIVE)).await,
            Duration::from_secs(22)
        );
        assert_eq!(
            silent_for(Some(SEEK_KEEP_ALIVE)).await,
            Duration::from_secs(31)
        );
        assert_eq!(silent_for(None).await, IDLE);
    }
}
