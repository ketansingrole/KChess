use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

use futures_util::{Stream, TryStreamExt};
use kchess_contracts::types::UsageKind;
use reqwest::header::HeaderMap;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::host::{Host, Level};
use crate::usage::{Meter, Unmetered};
use kchess_contracts::error::{CoreError, ErrorKind, Result};

mod returns;

pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const ORDINARY_AT_ONCE: usize = 1;
const ACTIONS_BESIDE: usize = 1;
const LOOKUPS_AT_ONCE: usize = 1;
const MAX_PICTURES: usize = 8;
const MAX_WAITING: usize = 500;
const DEFAULT_COOLDOWN: Duration = Duration::from_secs(60);
const MAX_COOLDOWN: Duration = Duration::from_secs(300);
const RESENDS: [Duration; 2] = [Duration::from_millis(200), Duration::from_secs(1)];
const MIN_COOLDOWN: Duration = Duration::from_secs(1);
const BROKEN_DOWNLOAD_STILL_COUNTED: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub enum Lane {
    Interactive,
    Asked,
    Background,
    Export,
    List,
    Feed,
    Live,
    Provide,
}

impl Lane {
    fn interactive(self) -> bool {
        self == Lane::Interactive
    }

    fn priority(self) -> u8 {
        match self {
            Lane::Interactive => ACTION,
            Lane::Asked => ASKED,
            _ => READ,
        }
    }

    pub(crate) fn streamed(self) -> bool {
        matches!(
            self,
            Lane::Export | Lane::List | Lane::Feed | Lane::Live | Lane::Provide
        )
    }

    fn keeps_its_place_while_read(self) -> bool {
        matches!(
            self,
            Lane::Interactive | Lane::Asked | Lane::Background | Lane::Feed
        )
    }

    fn takes_a_place(self) -> bool {
        !matches!(self, Lane::Live | Lane::Provide)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub struct Usage {
    pub account: String,
    pub kind: UsageKind,
    pub epoch: u64,
}

struct Slot {
    policy: Arc<Policy>,
    id: u64,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut lanes = lock(&self.policy.lanes);
        if let Some(ordinary) = lanes.running.remove(&self.id) {
            lanes.active -= 1;
            lanes.ordinary_active -= usize::from(ordinary);
        } else if let Some(at) = lanes.waiting.iter().position(|waiter| waiter.id == self.id) {
            lanes.waiting.remove(at);
        }
        pump(&mut lanes);
    }
}

struct Waiter {
    id: u64,
    priority: u8,
    start: oneshot::Sender<()>,
}

#[derive(Default)]
struct Lanes {
    max_ordinary: usize,
    max_actions: usize,
    active: usize,
    ordinary_active: usize,
    running: HashMap<u64, bool>,
    waiting: Vec<Waiter>,
    next: u64,
    bulk_active: bool,
    bulk_waiting: VecDeque<(u64, oneshot::Sender<()>)>,
}

fn pump(lanes: &mut Lanes) {
    lanes.waiting.sort_by_key(|a| std::cmp::Reverse(a.priority));
    let mut next = 0;
    while next < lanes.waiting.len() {
        let ordinary = lanes.waiting[next].priority < ACTION;
        let free = if ordinary {
            lanes.ordinary_active < lanes.max_ordinary
        } else {
            lanes.active - lanes.ordinary_active < lanes.max_actions
        };
        if !free {
            next += 1;
            continue;
        }
        let waiter = lanes.waiting.remove(next);
        lanes.active += 1;
        lanes.ordinary_active += usize::from(ordinary);
        lanes.running.insert(waiter.id, ordinary);
        if waiter.start.send(()).is_err() {
            lanes.running.remove(&waiter.id);
            lanes.active -= 1;
            lanes.ordinary_active -= usize::from(ordinary);
        }
    }
}

const READ: u8 = 1;
const ASKED: u8 = 2;
const ACTION: u8 = 3;

struct BulkWait<'a> {
    policy: &'a Arc<Policy>,
    id: u64,
    armed: bool,
}

impl Drop for BulkWait<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let mut lanes = lock(&self.policy.lanes);
        if let Some(at) = lanes
            .bulk_waiting
            .iter()
            .position(|(waiter, _)| *waiter == self.id)
        {
            lanes.bulk_waiting.remove(at);
        } else {
            drop(lanes);
            self.policy.release_bulk();
        }
    }
}

pub struct BulkHold {
    policy: Arc<Policy>,
}

impl Drop for BulkHold {
    fn drop(&mut self) {
        self.policy.release_bulk();
    }
}

#[derive(Debug)]
pub struct Admitted {
    pub response: reqwest::Response,
    pub hold: Hold,
}

#[derive(Default)]
pub struct Hold {
    export: Option<BulkHold>,
    place: Option<Slot>,
}

impl Hold {
    pub(crate) fn is_export(&self) -> bool {
        self.export.is_some()
    }

    pub(crate) fn release(self, connection_broke: bool) {
        let policy = self
            .export
            .as_ref()
            .map(|hold| &hold.policy)
            .or(self.place.as_ref().map(|slot| &slot.policy));
        if connection_broke && let Some(policy) = policy {
            policy.connection_broke();
        }
    }
}

impl std::fmt::Debug for Hold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hold")
            .field("export", &self.export.is_some())
            .field("place", &self.place.is_some())
            .finish()
    }
}

pub struct Policy {
    host: Arc<dyn Host>,
    meter: Arc<dyn Meter>,
    http: crate::net::Http,
    lifetime: CancellationToken,
    timeout: Duration,
    lanes: Mutex<Lanes>,
    cooldown_until: Mutex<Option<i64>>,
    interactive_cooldown_until: Mutex<Option<i64>>,
    broken_download_counted_until: Mutex<Option<i64>>,
    lookups: bool,
    answers: tokio::sync::watch::Sender<u64>,
    kept_waiting: tokio::sync::Notify,
    now: Clock,
    epochs: Mutex<HashMap<String, u64>>,
    wanted_scopes: super::oauth::scopes::WantedScopes,
}

pub(crate) type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

fn monotonic_clock() -> Clock {
    let start = Instant::now();
    Arc::new(move || millis(start.elapsed()))
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

use crate::tasks::lock;

pub(crate) fn timed_out() -> CoreError {
    CoreError::new(kchess_contracts::said::LICHESS_DID_NOT_ANSWER_IN_TIME_TRY_AGAIN)
        .with_kind(ErrorKind::TimedOut)
}

use crate::tasks::aborted;

pub(crate) fn cooldown_for(headers: &HeaderMap) -> Duration {
    crate::net::retry_after(headers).map_or(DEFAULT_COOLDOWN, |wait| {
        wait.clamp(MIN_COOLDOWN, MAX_COOLDOWN)
    })
}

impl Policy {
    pub(crate) fn log_warning(&self, message: &str) {
        self.host.log(Level::Warn, "lichess", message);
    }

    pub fn new(
        host: Arc<dyn Host>,
        meter: Arc<dyn Meter>,
        http: impl Into<crate::net::Http>,
        lifetime: CancellationToken,
    ) -> Arc<Policy> {
        Policy::with_timeout(host, meter, http, lifetime, REQUEST_TIMEOUT)
    }

    pub fn with_timeout(
        host: Arc<dyn Host>,
        meter: Arc<dyn Meter>,
        http: impl Into<crate::net::Http>,
        lifetime: CancellationToken,
        timeout: Duration,
    ) -> Arc<Policy> {
        Policy::build(
            host,
            meter,
            http.into(),
            lifetime,
            timeout,
            false,
            (ORDINARY_AT_ONCE, ACTIONS_BESIDE),
        )
    }

    pub(crate) fn for_pictures(
        host: Arc<dyn Host>,
        meter: Arc<dyn Meter>,
        http: crate::net::Http,
        lifetime: CancellationToken,
    ) -> Arc<Policy> {
        Policy::build(
            host,
            meter,
            http,
            lifetime,
            REQUEST_TIMEOUT,
            false,
            (MAX_PICTURES, 0),
        )
    }

    pub(crate) fn for_lookups(
        host: Arc<dyn Host>,
        http: impl Into<crate::net::Http>,
        lifetime: CancellationToken,
        timeout: Duration,
    ) -> Arc<Policy> {
        Policy::build(
            host,
            Arc::new(Unmetered),
            http.into(),
            lifetime,
            timeout,
            true,
            (LOOKUPS_AT_ONCE, 0),
        )
    }

    fn build(
        host: Arc<dyn Host>,
        meter: Arc<dyn Meter>,
        http: crate::net::Http,
        lifetime: CancellationToken,
        timeout: Duration,
        lookups: bool,
        (max_ordinary, max_actions): (usize, usize),
    ) -> Arc<Policy> {
        Arc::new(Policy {
            host,
            meter,
            http,
            lifetime,
            timeout,
            lanes: Mutex::new(Lanes {
                max_ordinary,
                max_actions,
                ..Lanes::default()
            }),
            cooldown_until: Mutex::new(None),
            interactive_cooldown_until: Mutex::new(None),
            broken_download_counted_until: Mutex::new(None),
            lookups,
            answers: tokio::sync::watch::Sender::new(0),
            kept_waiting: tokio::sync::Notify::new(),
            now: monotonic_clock(),
            epochs: Mutex::default(),
            wanted_scopes: Default::default(),
        })
    }

    pub(crate) fn wanted_scopes(&self) -> &super::oauth::scopes::WantedScopes {
        &self.wanted_scopes
    }

    pub(crate) fn timeout(&self) -> Duration {
        self.timeout
    }

    pub(crate) fn http(&self) -> &crate::net::Http {
        &self.http
    }

    pub(crate) fn lifetime(&self) -> &CancellationToken {
        &self.lifetime
    }

    pub(crate) fn epoch(&self, account: &str) -> u64 {
        lock(&self.epochs)
            .get(&account.to_lowercase())
            .copied()
            .unwrap_or(0)
    }

    pub fn usage(&self, account: &str, kind: UsageKind) -> Usage {
        let account = account.to_lowercase();
        Usage {
            epoch: self.epoch(&account),
            account,
            kind,
        }
    }

    fn record(&self, usage: &Usage, requests: u64, bytes: u64) {
        if self.lookups || self.lifetime.is_cancelled() || (requests == 0 && bytes == 0) {
            return;
        }
        if usage.epoch != self.epoch(&usage.account) {
            return;
        }
        self.meter
            .count(&usage.account, usage.kind, requests, bytes);
    }

    #[doc(hidden)]
    pub fn forget_usage(&self, accounts: &[String]) {
        let mut epochs = lock(&self.epochs);
        for name in accounts {
            *epochs.entry(name.to_lowercase()).or_insert(0) += 1;
        }
    }

    pub(crate) fn metered<S, B, E>(
        self: &Arc<Self>,
        body: S,
        usage: &Usage,
    ) -> impl Stream<Item = std::result::Result<B, E>>
    where
        S: Stream<Item = std::result::Result<B, E>>,
        B: AsRef<[u8]>,
    {
        let policy = Arc::clone(self);
        let usage = usage.clone();
        body.inspect_ok(move |chunk| policy.record(&usage, 0, chunk.as_ref().len() as u64))
    }

    #[doc(hidden)]
    pub async fn send(
        self: &Arc<Self>,
        request: reqwest::Request,
        lane: Lane,
        usage: &Usage,
        cancel: &CancellationToken,
    ) -> Result<Admitted> {
        if cancel.is_cancelled() {
            return Err(aborted());
        }
        let hold = match lane {
            Lane::Export => Some(self.acquire_bulk(cancel).await?),
            Lane::List => self.free_bulk(cancel).await?,
            _ => None,
        };
        let beside_an_export = lane == Lane::List && hold.is_none();
        let (response, place) = self.admitted(request, lane, cancel).await?;
        self.record(usage, 1, 0);
        let hold = Hold {
            export: hold.filter(|_| response.status().is_success()),
            place: place.filter(|_| lane.keeps_its_place_while_read() || beside_an_export),
        };
        Ok(Admitted { response, hold })
    }

    async fn admitted(
        self: &Arc<Self>,
        mut request: reqwest::Request,
        lane: Lane,
        cancel: &CancellationToken,
    ) -> Result<(reqwest::Response, Option<Slot>)> {
        let interactive = lane.interactive();
        if self.lookups
            && let Some(left) = self.cooldown_left(interactive)
        {
            return Err(rate_limited(left));
        }
        let path = request.url().path().to_string();
        let slot = if lane.takes_a_place() {
            Some(self.admit(lane, cancel).await?)
        } else {
            self.cooled_down(interactive, cancel).await?;
            None
        };
        if lane == Lane::Live {
            request.headers_mut().insert(
                reqwest::header::ACCEPT_ENCODING,
                reqwest::header::HeaderValue::from_static("identity"),
            );
        }
        let deadline = if lane == Lane::Provide {
            Duration::MAX
        } else {
            self.timeout
        };
        let response = self.answered(request, lane, deadline, cancel).await?;
        if response.status().as_u16() == 429 {
            let cooldown = cooldown_for(response.headers());
            let until = if interactive {
                &self.interactive_cooldown_until
            } else {
                &self.cooldown_until
            };
            *lock(until) = Some((self.now)().saturating_add(millis(cooldown)));
            if self.lookups {
                return Err(rate_limited(cooldown));
            }
            let retry = crate::net::retry_after(response.headers())
                .map_or("none".to_string(), |wait| wait.as_secs_f64().to_string());
            let path: String = path.chars().take(80).collect();
            self.host.log(
                Level::Warn,
                "request-policy",
                &format!(
                    "Lichess rate limited: {path} retryAfter={retry} cooldownMs={}",
                    cooldown.as_millis()
                ),
            );
        }
        Ok((response, slot))
    }

    async fn answered(
        &self,
        request: reqwest::Request,
        lane: Lane,
        deadline: Duration,
        cancel: &CancellationToken,
    ) -> Result<reqwest::Response> {
        let resendable = lane != Lane::Provide
            && matches!(
                *request.method(),
                reqwest::Method::GET | reqwest::Method::HEAD
            );
        let attempts = async {
            let mut request = request;
            let mut waits = RESENDS.iter();
            loop {
                let again = resendable.then(|| request.try_clone()).flatten();
                let cause = match self.http.execute(request).await {
                    Ok(response) => {
                        self.heard(&response);
                        return Ok(response);
                    }
                    Err(cause) => cause,
                };
                if lane.takes_a_place() {
                    self.connection_broke();
                }
                let never_answered = cause.never_answered();
                self.host.log(
                    Level::Warn,
                    "request-policy",
                    &format!(
                        "Lichess request failed: {}",
                        with_sources(&cause.without_query())
                    ),
                );
                let wait = waits.next().filter(|_| never_answered);
                let (Some(wait), Some(again)) = (wait, again) else {
                    return Err(CoreError::new(
                        kchess_contracts::said::COULD_NOT_REACH_LICHESS_CHECK_YOUR_CONNECTION,
                    )
                    .with_kind(ErrorKind::Offline));
                };
                tokio::time::sleep(*wait).await;
                request = again;
            }
        };
        tokio::select! {
            () = cancel.cancelled() => Err(aborted()),
            () = tokio::time::sleep(deadline) => {
                if lane.takes_a_place() {
                    self.connection_broke();
                }
                Err(timed_out())
            }
            answer = attempts => answer,
        }
    }

    fn cooldown_left(&self, interactive: bool) -> Option<Duration> {
        let mut until = *lock(&self.interactive_cooldown_until);
        if !interactive {
            until = until.max(*lock(&self.cooldown_until));
        }
        let left = until? - (self.now)();
        (left > 0).then(|| Duration::from_millis(left.unsigned_abs()))
    }

    async fn admit(self: &Arc<Self>, lane: Lane, cancel: &CancellationToken) -> Result<Slot> {
        let interactive = lane.interactive();
        loop {
            self.cooled_down(interactive, cancel).await?;
            let slot = self.acquire_slot(lane.priority(), cancel).await?;
            if self.cooldown_left(interactive).is_none() {
                return Ok(slot);
            }
        }
    }

    async fn cooled_down(&self, interactive: bool, cancel: &CancellationToken) -> Result<()> {
        if let Some(left) = self.cooldown_left(interactive) {
            tokio::select! {
                () = tokio::time::sleep(left) => {}
                () = cancel.cancelled() => return Err(aborted()),
            }
        }
        Ok(())
    }

    async fn acquire_slot(
        self: &Arc<Self>,
        priority: u8,
        cancel: &CancellationToken,
    ) -> Result<Slot> {
        let (id, receive) = {
            let mut lanes = lock(&self.lanes);
            if cancel.is_cancelled() {
                return Err(aborted());
            }
            if lanes.waiting.len() >= MAX_WAITING {
                return Err(CoreError::new(
                    kchess_contracts::said::TOO_MANY_LICHESS_REQUESTS_ARE_PENDING_RETRY,
                )
                .with_kind(ErrorKind::RateLimited));
            }
            lanes.next += 1;
            let id = lanes.next;
            let (start, receive) = oneshot::channel();
            lanes.waiting.push(Waiter {
                id,
                priority,
                start,
            });
            pump(&mut lanes);
            if !lanes.waiting.is_empty() {
                self.kept_waiting.notify_waiters();
            }
            (id, receive)
        };
        let slot = Slot {
            policy: Arc::clone(self),
            id,
        };
        tokio::select! {
            biased;
            answer = receive => match answer {
                Ok(()) => Ok(slot),
                Err(_) => Err(aborted()),
            },
            _ = cancel.cancelled() => Err(aborted()),
        }
    }

    async fn acquire_bulk(self: &Arc<Self>, cancel: &CancellationToken) -> Result<BulkHold> {
        let (id, receive) = {
            let mut lanes = lock(&self.lanes);
            if cancel.is_cancelled() {
                return Err(aborted());
            }
            if !lanes.bulk_active {
                lanes.bulk_active = true;
                return Ok(self.hold());
            }
            lanes.next += 1;
            let id = lanes.next;
            let (start, receive) = oneshot::channel();
            lanes.bulk_waiting.push_back((id, start));
            (id, receive)
        };
        let mut waiting = BulkWait {
            policy: self,
            id,
            armed: true,
        };
        let answer = tokio::select! {
            biased;
            answer = receive => answer,
            _ = cancel.cancelled() => return Err(aborted()),
        };
        waiting.armed = false;
        match answer {
            Ok(()) => Ok(self.hold()),
            Err(_) => Err(aborted()),
        }
    }

    async fn free_bulk(self: &Arc<Self>, cancel: &CancellationToken) -> Result<Option<BulkHold>> {
        loop {
            let left = self.broken_download_left();
            match tokio::time::timeout(left, self.acquire_bulk(cancel)).await {
                Ok(hold) => return hold.map(Some),
                Err(_) if left.is_zero() => return Ok(None),
                Err(_) => {}
            }
        }
    }

    fn broken_download_left(&self) -> Duration {
        let until = *lock(&self.broken_download_counted_until);
        let left = until.map_or(0, |until| (until - (self.now)()).max(0));
        Duration::from_millis(left.unsigned_abs())
    }

    fn connection_broke(&self) {
        let until = (self.now)().saturating_add(millis(BROKEN_DOWNLOAD_STILL_COUNTED));
        *lock(&self.broken_download_counted_until) = Some(until);
    }

    fn hold(self: &Arc<Self>) -> BulkHold {
        BulkHold {
            policy: Arc::clone(self),
        }
    }

    fn release_bulk(&self) {
        let mut lanes = lock(&self.lanes);
        while let Some((_, start)) = lanes.bulk_waiting.pop_front() {
            if start.send(()).is_ok() {
                return;
            }
        }
        lanes.bulk_active = false;
    }
}

fn rate_limited(left: Duration) -> CoreError {
    let seconds = left.as_millis().div_ceil(1000).max(1);
    let unit = if seconds == 1 { "second" } else { "seconds" };
    CoreError::new(kchess_contracts::said::too_many_lookups_try_again_in(
        seconds.to_string(),
        unit.to_string(),
    ))
    .with_kind(ErrorKind::RateLimited)
}

fn with_sources(cause: &dyn std::error::Error) -> String {
    let mut text = cause.to_string();
    let mut source = cause.source();
    while let Some(next) = source {
        text.push_str(": ");
        text.push_str(&next.to_string());
        source = next.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;
    use std::sync::atomic::Ordering;

    use crate::test_host::TestHost;

    struct Breaks {
        broken: std::sync::atomic::AtomicUsize,
        dead: std::sync::atomic::AtomicUsize,
        seen: Mutex<Vec<reqwest::Method>>,
    }

    impl crate::net::Transport for Breaks {
        fn execute(&self, request: reqwest::Request) -> crate::net::Answer {
            lock(&self.seen).push(request.method().clone());
            let broken = self
                .broken
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                    left.checked_sub(1)
                })
                .is_ok();
            let dead = self
                .dead
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                    left.checked_sub(1)
                })
                .is_ok();
            let url = request.url().clone();
            Box::pin(async move {
                if dead {
                    std::future::pending::<()>().await;
                }
                if broken {
                    return Err(crate::net::NetError::Transport {
                        timeout: false,
                        message: "connection reset by peer".into(),
                    });
                }
                crate::net::answer(url, 200, &[], futures_util::stream::empty())
            })
        }
    }

    async fn sent_over(broken: usize, method: reqwest::Method) -> (bool, Vec<reqwest::Method>) {
        sent_over_dead(0, broken, method).await
    }

    fn breaking(dead: usize, broken: usize) -> (Arc<Policy>, Arc<Breaks>) {
        let transport = Arc::new(Breaks {
            broken: broken.into(),
            dead: dead.into(),
            seen: Mutex::default(),
        });
        let http = crate::net::Http::build(
            kchess_host::http::client(),
            None,
            None,
            Some(Arc::clone(&transport) as Arc<dyn crate::net::Transport>),
        )
        .unwrap();
        let policy = Policy::new(
            Arc::new(TestHost::default()),
            Arc::new(Unmetered),
            http,
            CancellationToken::new(),
        );
        (policy, transport)
    }

    async fn sent_over_dead(
        dead: usize,
        broken: usize,
        method: reqwest::Method,
    ) -> (bool, Vec<reqwest::Method>) {
        let (policy, transport) = breaking(dead, broken);
        let request = policy
            .http()
            .request(method, "http://lichess.test/api/account")
            .build()
            .unwrap();
        let usage = policy.usage("alice", UsageKind::Other);
        let answered = policy
            .send(request, Lane::Background, &usage, &CancellationToken::new())
            .await
            .is_ok();
        let seen = lock(&transport.seen).clone();
        (answered, seen)
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_is_sent_again_when_its_connection_breaks() {
        assert_eq!(
            sent_over(2, reqwest::Method::GET).await,
            (true, vec![reqwest::Method::GET; 3])
        );
        assert_eq!(
            sent_over(3, reqwest::Method::GET).await,
            (false, vec![reqwest::Method::GET; 3])
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_lichess_is_slow_to_answer_is_never_sent_beside_itself() {
        let begun = Instant::now();
        assert_eq!(
            sent_over_dead(1, 0, reqwest::Method::GET).await,
            (false, vec![reqwest::Method::GET])
        );
        assert_eq!(begun.elapsed(), REQUEST_TIMEOUT);
    }

    #[tokio::test(start_paused = true)]
    async fn a_stream_lichess_has_not_answered_yet_holds_up_nothing() {
        let (policy, transport) = breaking(1, 0);
        let usage = policy.usage("alice", UsageKind::Other);
        let ends = CancellationToken::new();
        let stream = policy
            .http()
            .get("http://lichess.test/api/stream/event")
            .build()
            .unwrap();
        let streaming = tokio::spawn({
            let policy = Arc::clone(&policy);
            let usage = usage.clone();
            let ends = ends.clone();
            async move { policy.send(stream, Lane::Live, &usage, &ends).await.is_ok() }
        });
        while lock(&transport.seen).is_empty() {
            tokio::task::yield_now().await;
        }
        let read = policy
            .http()
            .get("http://lichess.test/api/account")
            .build()
            .unwrap();
        let begun = Instant::now();
        assert!(
            policy
                .send(read, Lane::Background, &usage, &CancellationToken::new())
                .await
                .is_ok()
        );
        assert_eq!(begun.elapsed(), Duration::ZERO);
        ends.cancel();
        assert!(!streaming.await.unwrap());
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_that_changes_something_is_sent_once() {
        assert_eq!(
            sent_over(1, reqwest::Method::POST).await,
            (false, vec![reqwest::Method::POST])
        );
    }

    struct Drips {
        every: Duration,
    }

    impl crate::net::Transport for Drips {
        fn execute(&self, request: reqwest::Request) -> crate::net::Answer {
            let every = self.every;
            let url = request.url().clone();
            let chunks = futures_util::stream::unfold(0, move |sent| async move {
                (sent < 3).then_some(())?;
                tokio::time::sleep(every).await;
                Some((
                    Ok::<_, std::io::Error>(format!("{sent}").into_bytes().into()),
                    sent + 1,
                ))
            });
            Box::pin(async move { crate::net::answer(url, 200, &[], chunks) })
        }
    }

    async fn read_drip(every: Duration) -> Result<String> {
        let http = crate::net::Http::build(
            kchess_host::http::client(),
            None,
            None,
            Some(Arc::new(Drips { every }) as Arc<dyn crate::net::Transport>),
        )
        .unwrap();
        let policy = Policy::new(
            Arc::new(TestHost::default()),
            Arc::new(Unmetered),
            http,
            CancellationToken::new(),
        );
        let client =
            crate::lichess::client::LichessClient::with_base("http://lichess.test", policy);
        let auth = client.anonymous(UsageKind::Other);
        client.get("/api/games", &auth).read_text(None).await
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_still_arriving_is_read_past_the_deadline() {
        assert_eq!(read_drip(REQUEST_TIMEOUT / 2).await.unwrap(), "012");
        let silent = read_drip(REQUEST_TIMEOUT + Duration::from_secs(1))
            .await
            .unwrap_err();
        assert_eq!(silent.kind, Some(ErrorKind::TimedOut));
    }

    #[tokio::test]
    async fn a_failed_request_is_logged_without_its_query() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .map(|address| address.port())
            .expect("a free port");
        let host = TestHost::new();
        let policy = Policy::new(
            Arc::clone(&host) as Arc<dyn Host>,
            Arc::new(Unmetered),
            kchess_host::http::client().build().unwrap(),
            CancellationToken::new(),
        );
        let request = policy
            .http()
            .request(
                reqwest::Method::POST,
                format!("http://127.0.0.1:{port}/api/challenge/g/start-clocks?token1=lip_secret"),
            )
            .build()
            .unwrap();
        let usage = policy.usage("alice", UsageKind::Other);
        let Err(failed) = policy
            .send(
                request,
                Lane::Interactive,
                &usage,
                &CancellationToken::new(),
            )
            .await
        else {
            panic!("something listens there");
        };
        assert_eq!(failed.kind, Some(ErrorKind::Offline));
        assert!(host.logged("/start-clocks"), "{:?}", host.logs());
        assert!(!host.logged("lip_secret"), "{:?}", host.logs());
    }

    #[test]
    fn a_cooldown_on_a_later_runtime_lasts_its_time() {
        let cooldown = Duration::from_secs(60);
        let run = |ahead: Duration| -> Duration {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .start_paused(true)
                .build()
                .unwrap();
            runtime.block_on(async {
                tokio::time::advance(ahead).await;
                let policy = quiet_policy();
                let cancel = CancellationToken::new();
                *lock(&policy.cooldown_until) = Some((policy.now)() + millis(cooldown));
                let started = Instant::now();
                drop(
                    policy
                        .admit(Lane::Background, &cancel)
                        .await
                        .expect("a slot"),
                );
                started.elapsed()
            })
        };
        let first = run(Duration::from_secs(3600));
        let later = run(Duration::ZERO);
        for waited in [first, later] {
            assert!(
                waited >= cooldown && waited < cooldown + Duration::from_secs(1),
                "waited {waited:?}"
            );
        }
    }

    fn quiet_policy() -> Arc<Policy> {
        Policy::new(
            TestHost::quiet(),
            Arc::new(Unmetered),
            kchess_host::http::client().build().unwrap(),
            CancellationToken::new(),
        )
    }

    async fn poll_once_to_queue<F: std::future::Future + Unpin>(future: &mut F) {
        tokio::select! {
            biased;
            _ = future => panic!("admitted at once"),
            () = std::future::ready(()) => {}
        }
    }

    #[tokio::test]
    async fn a_dropped_wait_returns_a_slot_granted_to_it() {
        let policy = quiet_policy();
        let cancel = CancellationToken::new();
        let first = policy
            .acquire_slot(READ, &cancel)
            .await
            .expect("first slot");
        let second = policy
            .acquire_slot(ACTION, &cancel)
            .await
            .expect("second slot");
        let mut third = Box::pin(policy.acquire_slot(READ, &cancel));
        poll_once_to_queue(&mut third).await;
        drop(first);
        assert_eq!(lock(&policy.lanes).running.len(), 2, "granted to the third");
        drop(third);
        drop(second);
        let lanes = lock(&policy.lanes);
        assert_eq!(lanes.active, 0);
        assert!(lanes.running.is_empty() && lanes.waiting.is_empty());
    }

    #[tokio::test]
    async fn a_released_export_lets_the_policy_go() {
        let policy = quiet_policy();
        let cancel = CancellationToken::new();
        let hold = policy.acquire_bulk(&cancel).await.expect("the lane");
        assert_eq!(Arc::strong_count(&policy), 2, "the hold keeps the policy");
        drop(hold);
        tokio::task::yield_now().await;
        assert_eq!(Arc::strong_count(&policy), 1, "nothing else keeps it");
        assert!(!lock(&policy.lanes).bulk_active, "the lane is free");
    }

    #[tokio::test]
    async fn lichess_is_asked_one_thing_at_a_time_and_an_action_goes_beside_it() {
        let policy = quiet_policy();
        let cancel = CancellationToken::new();
        let reading = policy.acquire_slot(READ, &cancel).await.expect("a slot");
        let mut next_read = Box::pin(policy.acquire_slot(READ, &cancel));
        poll_once_to_queue(&mut next_read).await;
        let moving = policy
            .acquire_slot(ACTION, &cancel)
            .await
            .expect("a move goes beside the read");
        let mut next_move = Box::pin(policy.acquire_slot(ACTION, &cancel));
        poll_once_to_queue(&mut next_move).await;
        drop(moving);
        next_move.await.expect("the next move");
        drop(reading);
        next_read.await.expect("the next read");
    }

    #[tokio::test]
    async fn a_rate_limited_sync_does_not_hold_up_moves() {
        let policy = quiet_policy();
        let cancel = CancellationToken::new();
        *lock(&policy.cooldown_until) = Some((policy.now)() + 60_000);
        let mut sync = Box::pin(policy.admit(Lane::Background, &cancel));
        let mut other = Box::pin(policy.admit(Lane::Background, &cancel));
        poll_once_to_queue(&mut sync).await;
        poll_once_to_queue(&mut other).await;
        assert_eq!(lock(&policy.lanes).active, 0, "waiting without a lane");
        let first = tokio::time::timeout(
            Duration::from_secs(1),
            policy.admit(Lane::Interactive, &cancel),
        )
        .await
        .expect("a move is admitted at once")
        .expect("slot");
        drop(first);

        *lock(&policy.interactive_cooldown_until) = Some((policy.now)() + 60_000);
        let mut moved = Box::pin(policy.admit(Lane::Interactive, &cancel));
        poll_once_to_queue(&mut moved).await;
        cancel.cancel();
        assert!(sync.await.is_err() && other.await.is_err() && moved.await.is_err());
    }

    #[tokio::test]
    async fn a_challenge_goes_before_the_reads_waiting_and_keeps_its_order() {
        let policy = quiet_policy();
        let cancel = CancellationToken::new();
        let reading = policy.admit(Lane::Background, &cancel).await.unwrap();
        let mut waiting_read = Box::pin(policy.admit(Lane::Background, &cancel));
        poll_once_to_queue(&mut waiting_read).await;
        let mut created = Box::pin(policy.admit(Lane::Asked, &cancel));
        poll_once_to_queue(&mut created).await;
        let mut withdrawn = Box::pin(policy.admit(Lane::Asked, &cancel));
        poll_once_to_queue(&mut withdrawn).await;

        drop(reading);
        poll_once_to_queue(&mut waiting_read).await;
        poll_once_to_queue(&mut withdrawn).await;
        drop(created.await.unwrap());
        poll_once_to_queue(&mut waiting_read).await;
        drop(withdrawn.await.unwrap());
        drop(waiting_read.await.unwrap());
    }

    #[tokio::test]
    async fn a_rate_limit_is_shared_by_challenges_and_reads_but_not_by_moves() {
        let cancel = CancellationToken::new();
        for (status, held_up) in [(429, true), (200, false)] {
            let policy = answering(status);
            drop(challenge(&policy).await);
            for (lane, waits) in [
                (Lane::Asked, held_up),
                (Lane::Background, held_up),
                (Lane::Interactive, false),
            ] {
                let admitted = policy.admit(lane, &cancel).now_or_never();
                assert_eq!(admitted.is_none(), waits, "{lane:?} after {status}");
            }
        }
    }

    #[tokio::test]
    async fn a_read_waits_until_a_challenges_answer_has_been_read() {
        let policy = answering(200);
        let cancel = CancellationToken::new();
        let answer = challenge(&policy).await;
        let mut read = Box::pin(policy.admit(Lane::Background, &cancel));
        poll_once_to_queue(&mut read).await;
        drop(answer);
        read.await.unwrap();
    }

    async fn challenge(policy: &Arc<Policy>) -> Admitted {
        let request = policy
            .http()
            .request(
                reqwest::Method::POST,
                "http://lichess.test/api/challenge/bob",
            )
            .build()
            .unwrap();
        let usage = policy.usage("alice", UsageKind::Play);
        policy
            .send(request, Lane::Asked, &usage, &CancellationToken::new())
            .await
            .unwrap()
    }

    fn answering(status: u16) -> Arc<Policy> {
        let transport: Arc<dyn crate::net::Transport> = Arc::new(Answers { status });
        Policy::new(
            TestHost::quiet(),
            Arc::new(Unmetered),
            crate::net::Http::build(kchess_host::http::client(), None, None, Some(transport))
                .unwrap(),
            CancellationToken::new(),
        )
    }

    struct Answers {
        status: u16,
    }

    impl crate::net::Transport for Answers {
        fn execute(&self, request: reqwest::Request) -> crate::net::Answer {
            let answer = crate::net::answer(
                request.url().clone(),
                self.status,
                &[],
                futures_util::stream::empty(),
            );
            Box::pin(std::future::ready(answer))
        }
    }

    #[tokio::test]
    async fn a_dropped_wait_passes_on_the_bulk_lane_handed_to_it() {
        let policy = quiet_policy();
        let cancel = CancellationToken::new();
        let first = policy.acquire_bulk(&cancel).await.expect("the lane");
        let mut second = Box::pin(policy.acquire_bulk(&cancel));
        poll_once_to_queue(&mut second).await;
        drop(first);
        drop(second);
        let lanes = lock(&policy.lanes);
        assert!(!lanes.bulk_active, "the lane is free");
        assert!(lanes.bulk_waiting.is_empty());
    }
}
