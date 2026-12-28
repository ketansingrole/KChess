use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt as _;
use tokio::time::Instant;

use kchess_contracts::types::UsageKind;
use reqwest::StatusCode;
use reqwest::header::{
    ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, ETAG, HeaderMap, IF_RANGE, LAST_MODIFIED, RANGE,
};
use sha2::{Digest as _, Sha256};
use tokio_util::sync::CancellationToken;

use crate::meter::Meter;
use kchess_contracts::error::{CoreError, ErrorKind, Result};
use kchess_contracts::said::Said;

pub use crate::tasks::ABORTED;

pub const SILENCE: Duration = Duration::from_secs(60);

pub const LONGEST_COMPONENT_DOWNLOAD: Duration = Duration::from_secs(60 * 60);

pub fn client(host: &dyn crate::host::Host, silence: Option<Duration>) -> Result<crate::net::Http> {
    let builder = kchess_host::http::client()
        .user_agent(kchess_contracts::USER_AGENT)
        .connect_timeout(CONNECT_TIMEOUT)
        .no_gzip();
    crate::net::Http::build(builder, None, silence, host).map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_START_THE_DOWNLOAD, cause)
    })
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy)]
pub struct Limits {
    pub max_bytes: u64,
    pub deadline: Option<Instant>,
}

pub struct Wording {
    pub what: kchess_contracts::said::Said,
    pub from: kchess_contracts::said::Said,
}

impl Wording {
    pub fn network(&self, cause: &crate::net::NetError) -> CoreError {
        let Wording { what, from } = self;
        let (message, kind) = if cause.is_timeout() {
            (
                kchess_contracts::said::could_not_download_took_too_long_to(what, from),
                ErrorKind::TimedOut,
            )
        } else {
            (
                kchess_contracts::said::could_not_download_check_your_connection_then(what),
                ErrorKind::Offline,
            )
        };
        CoreError::new(message).with_kind(kind).with_detail(cause)
    }

    pub fn status(&self, status: u16) -> CoreError {
        let Wording { what, from } = self;
        let error = match status {
            429 => CoreError::new(
                kchess_contracts::said::could_not_download_asked_kchess_to_slow(what, from),
            )
            .with_kind(ErrorKind::RateLimited),
            500.. => CoreError::new(
                kchess_contracts::said::could_not_download_is_having_trouble_try(what, from),
            )
            .with_kind(ErrorKind::Unavailable),
            _ => CoreError::new(
                kchess_contracts::said::could_not_download_did_not_answer_as(what, from),
            ),
        };
        error.with_detail(format!("HTTP {status}"))
    }

    pub fn too_large(&self) -> CoreError {
        CoreError::new(kchess_contracts::said::could_not_download_it_is_larger_than(&self.what))
    }
}

#[derive(Clone, Copy)]
pub struct Usage<'a> {
    pub meter: &'a dyn Meter,
    pub kind: UsageKind,
}

pub struct Body<'a> {
    body: Resumable,
    total: Option<u64>,
    received: u64,
    requests: u64,
    limits: Limits,
    cancel: &'a CancellationToken,
    usage: Usage<'a>,
    wording: &'a Wording,
}

pub async fn open<'a>(
    client: &crate::net::Http,
    request: impl Fn() -> crate::net::Builder,
    limits: Limits,
    cancel: &'a CancellationToken,
    usage: Usage<'a>,
    wording: &'a Wording,
) -> Result<Body<'a>> {
    let mut requests = 0;
    let sent = tokio::select! {
        biased;
        () = cancel.cancelled() => Err(crate::tasks::aborted()),
        sent = send_retrying(request, limits.deadline, &mut requests) => {
            sent.map_err(|cause| wording.network(&cause))
        }
    };
    let counted = |requests| usage.meter.count("", usage.kind, requests, 0);
    let response = match sent {
        Ok(response) => response,
        Err(error) => {
            counted(requests);
            return Err(error);
        }
    };
    if !response.status().is_success() {
        counted(requests);
        return Err(wording.status(response.status().as_u16()));
    }
    let total = response.content_length().filter(|&total| total > 0);
    if total.is_some_and(|total| total > limits.max_bytes) {
        counted(requests);
        return Err(wording.too_large());
    }
    Ok(Body {
        body: Resumable::new(client, response, limits.deadline),
        total,
        received: 0,
        requests,
        limits,
        cancel,
        usage,
        wording,
    })
}

impl Body<'_> {
    pub fn total(&self) -> Option<u64> {
        self.total
    }

    pub fn received(&self) -> u64 {
        self.received
    }

    pub async fn next(&mut self) -> Result<Option<bytes::Bytes>> {
        let chunk = tokio::select! {
            biased;
            () = self.cancel.cancelled() => return Err(crate::tasks::aborted()),
            chunk = self.body.chunk() => chunk,
        };
        let chunk = chunk.map_err(|cause| self.wording.network(&cause.into()))?;
        if let Some(chunk) = &chunk {
            self.received += chunk.len() as u64;
            if self.received > self.limits.max_bytes {
                return Err(self.wording.too_large());
            }
        }
        Ok(chunk)
    }

    pub async fn bytes(mut self) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        while let Some(chunk) = self.next().await? {
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    pub async fn save_to(
        mut self,
        path: &Path,
        not_saved: &Said,
        mut wrote: impl FnMut(u64),
    ) -> Result<Saved> {
        let refused = |cause| CoreError::caused_by(not_saved.clone(), cause);
        let mut file = tokio::fs::File::create(path).await.map_err(refused)?;
        let mut hasher = Sha256::new();
        let written: Result<()> = async {
            while let Some(chunk) = self.next().await? {
                hasher.update(&chunk);
                file.write_all(&chunk).await.map_err(refused)?;
                wrote(chunk.len() as u64);
            }
            Ok(())
        }
        .await;
        let flushed = file.flush().await.map_err(refused);
        drop(file);
        written?;
        flushed?;
        Ok(Saved {
            sha256: kchess_delta::hex(&hasher.finalize()),
            bytes: self.received,
        })
    }
}

pub struct Saved {
    pub sha256: String,
    pub bytes: u64,
}

impl Drop for Body<'_> {
    fn drop(&mut self) {
        self.usage.meter.count(
            "",
            self.usage.kind,
            self.requests + self.body.resumed() as u64,
            self.received,
        );
    }
}

const SEND_WAITS: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(3)];

const MAX_RETRY_AFTER: Duration = Duration::from_secs(10);

async fn send_retrying(
    request: impl Fn() -> crate::net::Builder,
    deadline: Option<Instant>,
    attempts: &mut u64,
) -> std::result::Result<reqwest::Response, crate::net::NetError> {
    let mut waits = SEND_WAITS.iter();
    loop {
        let mut builder = request();
        if let Some(deadline) = deadline {
            builder = builder.timeout(deadline.saturating_duration_since(Instant::now()));
        }
        *attempts += 1;
        let outcome = builder.send().await;
        let Some(wait) = retry_wait(&outcome) else {
            return outcome;
        };
        let Some(&base) = waits.next() else {
            return outcome;
        };
        let wait = wait.max(base);
        if deadline.is_some_and(|deadline| Instant::now() + wait >= deadline) {
            return outcome;
        }
        tokio::time::sleep(wait).await;
    }
}

fn retry_wait(
    outcome: &std::result::Result<reqwest::Response, crate::net::NetError>,
) -> Option<Duration> {
    match outcome {
        Err(error) => error.never_answered().then_some(Duration::ZERO),
        Ok(response) => match response.status() {
            StatusCode::BAD_GATEWAY
            | StatusCode::SERVICE_UNAVAILABLE
            | StatusCode::GATEWAY_TIMEOUT => Some(Duration::ZERO),
            StatusCode::TOO_MANY_REQUESTS => retry_after(response.headers()),
            _ => None,
        },
    }
}

fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    crate::net::retry_after(headers).filter(|wait| *wait <= MAX_RETRY_AFTER)
}

const RESUME_WAITS_IN_SECONDS: [u64; 11] = [1, 3, 8, 15, 15, 15, 15, 15, 15, 15, 15];

const OUTAGE_COVERED: Duration = Duration::from_secs(120);

const PROGRESS_RENEWING_WAITS: u64 = 1024 * 1024;

pub(crate) struct Resumable {
    client: crate::net::Http,
    url: reqwest::Url,
    response: reqwest::Response,
    resume: Option<(u64, String)>,
    received: u64,
    resumed: usize,
    waits_used: usize,
    waits_renewed_at: u64,
    deadline: Option<Instant>,
}

impl Resumable {
    pub(crate) fn new(
        client: &crate::net::Http,
        response: reqwest::Response,
        deadline: Option<Instant>,
    ) -> Resumable {
        let resume = (response.status() == StatusCode::OK)
            .then(|| resume_terms(response.headers()))
            .flatten();
        Resumable {
            client: client.clone(),
            url: response.url().clone(),
            response,
            resume,
            received: 0,
            resumed: 0,
            waits_used: 0,
            waits_renewed_at: 0,
            deadline,
        }
    }

    pub(crate) fn resumed(&self) -> usize {
        self.resumed
    }

    pub(crate) async fn chunk(&mut self) -> reqwest::Result<Option<bytes::Bytes>> {
        loop {
            match self.response.chunk().await {
                Ok(chunk) => {
                    if let Some(chunk) = &chunk {
                        self.received += chunk.len() as u64;
                    }
                    return Ok(chunk);
                }
                Err(error) => {
                    if !self.resume_after(&error).await {
                        return Err(error);
                    }
                }
            }
        }
    }

    fn ran_out_of_time(&self, error: &reqwest::Error) -> bool {
        error.is_timeout() && self.deadline.is_some_and(|at| Instant::now() >= at)
    }

    fn renew_waits_after_progress(&mut self) {
        if self.received - self.waits_renewed_at >= PROGRESS_RENEWING_WAITS {
            self.waits_renewed_at = self.received;
            self.waits_used = 0;
        }
    }

    async fn resume_after(&mut self, error: &reqwest::Error) -> bool {
        if self.ran_out_of_time(error) {
            return false;
        }
        let Some((length, validator)) = self.resume.clone() else {
            return false;
        };
        self.renew_waits_after_progress();
        let lost = Instant::now();
        let mut asked_to_wait = Duration::ZERO;
        while let Some(&wait) = RESUME_WAITS_IN_SECONDS.get(self.waits_used)
            && lost.elapsed() < OUTAGE_COVERED
        {
            let wait = Duration::from_secs(wait).max(std::mem::take(&mut asked_to_wait));
            if self
                .deadline
                .is_some_and(|deadline| Instant::now() + wait >= deadline)
            {
                return false;
            }
            self.waits_used += 1;
            tokio::time::sleep(wait).await;
            let mut request = self
                .client
                .get(self.url.clone())
                .header(RANGE, format!("bytes={}-", self.received))
                .header(IF_RANGE, &validator);
            if let Some(deadline) = self.deadline {
                let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                    return false;
                };
                request = request.timeout(left);
            }
            self.resumed += 1;
            let Ok(response) = request.send().await else {
                continue;
            };
            if response.status().is_server_error() {
                continue;
            }
            if response.status() == StatusCode::TOO_MANY_REQUESTS {
                asked_to_wait =
                    crate::net::retry_after(response.headers()).unwrap_or(Duration::ZERO);
                if asked_to_wait > OUTAGE_COVERED {
                    return false;
                }
                continue;
            }
            let header = if validator.starts_with('"') {
                ETAG
            } else {
                LAST_MODIFIED
            };
            if response.status() != StatusCode::PARTIAL_CONTENT
                || response
                    .headers()
                    .get(header)
                    .is_some_and(|value| value.as_bytes() != validator.as_bytes())
                || response
                    .headers()
                    .contains_key(reqwest::header::CONTENT_ENCODING)
            {
                return false;
            }
            let expected = format!("bytes {}-{}/{length}", self.received, length - 1);
            let range = response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|value| value.to_str().ok());
            if range != Some(expected.as_str()) {
                return false;
            }
            self.response = response;
            return true;
        }
        false
    }
}

fn resume_terms(headers: &HeaderMap) -> Option<(u64, String)> {
    let text = |name| headers.get(name).and_then(|value| value.to_str().ok());
    if !text(ACCEPT_RANGES).is_some_and(|value| value.eq_ignore_ascii_case("bytes")) {
        return None;
    }
    if headers.contains_key(reqwest::header::CONTENT_ENCODING) {
        return None;
    }
    let length: u64 = text(CONTENT_LENGTH)?.parse().ok().filter(|&n| n > 0)?;
    let validator = text(ETAG)
        .filter(|tag| !tag.starts_with("W/"))
        .or_else(|| text(LAST_MODIFIED))?;
    Some((length, validator.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    use kchess_testkit::loopback::{self, Reply, Step};

    #[derive(Clone, Copy, PartialEq)]
    enum Serve {
        HalfThenDrop,
        BytesThenDrop(usize),
        Changed,
        Whole,
        IgnoresRange,
        Unavailable,
        Busy(&'static str),
    }

    struct Fixture {
        url: String,
        served: loopback::Fixture,
    }

    async fn fixture(body: Vec<u8>, plan: Vec<Serve>, ranges: bool) -> Fixture {
        let mut turn = 0;
        let served = loopback::serve(move |request| {
            let serve = plan[turn.min(plan.len() - 1)];
            turn += 1;
            let start: Option<usize> = request
                .header("range")
                .and_then(|range| range.strip_prefix("bytes="))
                .and_then(|range| range.trim_end_matches('-').parse().ok());
            let mut headers = Vec::new();
            if ranges {
                headers.push(("Accept-Ranges", "bytes"));
                headers.push((
                    "ETag",
                    if serve == Serve::Changed {
                        "\"v2\""
                    } else {
                        "\"v1\""
                    },
                ));
            }
            let (status, from) = match (start, serve) {
                (_, Serve::Unavailable) => return refused(503, &[]),
                (_, Serve::Busy(seconds)) => return refused(429, &[("Retry-After", seconds)]),
                (_, Serve::IgnoresRange) => (200, 0),
                (Some(from), _) => (206, from),
                (None, _) => (200, 0),
            };
            let range = format!("bytes {from}-{}/{}", body.len() - 1, body.len());
            if status == 206 {
                headers.push(("Content-Range", range.as_str()));
            }
            let rest = &body[from..];
            let head = kchess_testkit::sized_head(status, &headers, rest.len());
            let mut answer = head.into_bytes();
            let kept = match serve {
                Serve::HalfThenDrop => rest.len() / 2,
                Serve::BytesThenDrop(bytes) => bytes.min(rest.len()),
                _ => rest.len(),
            };
            answer.extend_from_slice(&rest[..kept]);
            let mut steps = vec![Step::Send(answer)];
            if kept < rest.len() {
                steps.push(Step::Close);
            }
            Reply::Script(steps)
        })
        .await;
        let url = format!("{}/file.zst", served.base);
        Fixture { url, served }
    }

    fn refused(status: u16, headers: &[(&str, &str)]) -> Reply {
        let head = kchess_testkit::sized_head(status, headers, 0);
        Reply::Script(vec![Step::Send(head.into_bytes()), Step::Close])
    }

    const RENEWING: usize = PROGRESS_RENEWING_WAITS as usize;

    fn file() -> Vec<u8> {
        file_of(200_000)
    }

    fn file_of(bytes: usize) -> Vec<u8> {
        (0..bytes).map(|n| (n % 251) as u8).collect()
    }

    fn client() -> crate::net::Http {
        crate::net::Http::direct(kchess_host::http::client().no_proxy().build().unwrap())
    }

    async fn read_all(fixture: &Fixture) -> (reqwest::Result<Vec<u8>>, usize) {
        read_until(fixture, None).await
    }

    async fn read_until(
        fixture: &Fixture,
        deadline: Option<Instant>,
    ) -> (reqwest::Result<Vec<u8>>, usize) {
        let client = client();
        let response = client.get(&fixture.url).send().await.unwrap();
        let mut body = Resumable::new(&client, response, deadline);
        let mut bytes = Vec::new();
        loop {
            match body.chunk().await {
                Ok(Some(chunk)) => bytes.extend_from_slice(&chunk),
                Ok(None) => return (Ok(bytes), body.resumed()),
                Err(error) => return (Err(error), body.resumed()),
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_partial_response_with_a_changed_validator_cannot_extend_the_download() {
        let fixture = fixture(file(), vec![Serve::HalfThenDrop, Serve::Changed], true).await;
        let (bytes, resumed) = read_all(&fixture).await;
        assert!(bytes.is_err());
        assert_eq!(resumed, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_dropped_download_resumes_from_the_byte_it_reached() {
        let fixture = fixture(file(), vec![Serve::HalfThenDrop, Serve::Whole], true).await;
        let started = Instant::now();
        let (bytes, resumed) = read_all(&fixture).await;
        assert_eq!(bytes.unwrap(), file());
        assert_eq!(resumed, 1);
        assert!(
            started.elapsed() >= Duration::from_secs(RESUME_WAITS_IN_SECONDS[0]),
            "waited before resuming"
        );
        let requests = fixture.served.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            requests[1].header("range"),
            Some(format!("bytes={}-", file().len() / 2).as_str())
        );
        assert_eq!(requests[1].header("if-range"), Some("\"v1\""));
    }

    #[tokio::test(start_paused = true)]
    async fn a_download_that_keeps_progressing_outlives_more_drops_than_there_are_waits() {
        let whole = file_of(6 * RENEWING);
        let fixture = fixture(whole.clone(), vec![Serve::BytesThenDrop(RENEWING)], true).await;
        let (bytes, resumed) = read_all(&fixture).await;
        assert!(bytes.unwrap() == whole, "every byte arrived once, in order");
        assert_eq!(resumed, 5);
        assert_eq!(fixture.served.requests().len(), 6);
    }

    #[tokio::test(start_paused = true)]
    async fn a_download_that_only_trickles_gives_up_when_its_waits_run_out() {
        let fixture = fixture(file(), vec![Serve::BytesThenDrop(1)], true).await;
        let (bytes, resumed) = read_all(&fixture).await;
        assert!(bytes.is_err());
        assert_eq!(resumed, RESUME_WAITS_IN_SECONDS.len());
        assert_eq!(
            fixture.served.requests().len(),
            1 + RESUME_WAITS_IN_SECONDS.len()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_download_that_stops_progressing_gets_the_waits_once_more_and_gives_up() {
        let mut plan = vec![Serve::BytesThenDrop(RENEWING); 5];
        plan.push(Serve::BytesThenDrop(0));
        let fixture = fixture(file_of(6 * RENEWING), plan, true).await;
        let (bytes, resumed) = read_all(&fixture).await;
        assert!(bytes.is_err());
        assert_eq!(resumed, 4 + RESUME_WAITS_IN_SECONDS.len());
    }

    #[tokio::test(start_paused = true)]
    async fn a_download_waits_out_two_minutes_of_a_server_that_cannot_answer() {
        let mut plan = vec![Serve::HalfThenDrop];
        plan.extend([Serve::Unavailable; 10]);
        plan.push(Serve::Whole);
        let fixture = fixture(file(), plan, true).await;
        let started = Instant::now();
        let (bytes, resumed) = read_all(&fixture).await;
        assert_eq!(bytes.unwrap(), file());
        assert_eq!(resumed, 11);
        assert!(started.elapsed() >= OUTAGE_COVERED);
    }

    #[tokio::test(start_paused = true)]
    async fn a_download_whose_server_stays_away_gives_up_after_the_outage_it_covers() {
        let fixture = fixture(file(), vec![Serve::HalfThenDrop, Serve::Unavailable], true).await;
        let started = Instant::now();
        let (bytes, _) = read_all(&fixture).await;
        assert!(bytes.is_err());
        assert!(started.elapsed() >= OUTAGE_COVERED);
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_that_answers_the_rest_with_the_whole_file_ends_the_download() {
        let fixture = fixture(file(), vec![Serve::HalfThenDrop, Serve::IgnoresRange], true).await;
        let (bytes, resumed) = read_all(&fixture).await;
        assert!(bytes.is_err());
        assert_eq!(resumed, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_download_with_a_deadline_does_not_wait_past_it_for_a_busy_server() {
        let plan = vec![Serve::HalfThenDrop, Serve::Busy("100"), Serve::Whole];
        let fixture = fixture(file(), plan, true).await;
        let started = Instant::now();
        let limit = Duration::from_secs(30);
        let (bytes, resumed) = read_until(&fixture, Some(started + limit)).await;
        assert!(bytes.is_err());
        assert_eq!(resumed, 1);
        assert!(started.elapsed() <= limit, "{:?}", started.elapsed());
    }

    #[tokio::test(start_paused = true)]
    async fn a_wait_a_busy_server_asked_for_is_taken_once() {
        let plan = vec![
            Serve::HalfThenDrop,
            Serve::Busy("50"),
            Serve::Unavailable,
            Serve::Whole,
        ];
        let fixture = fixture(file(), plan, true).await;
        let started = Instant::now();
        let (bytes, _) = read_all(&fixture).await;
        assert_eq!(bytes.unwrap(), file());
        let waited = started.elapsed();
        assert!(waited >= Duration::from_secs(1 + 50 + 8), "{waited:?}");
        assert!(waited < Duration::from_secs(1 + 50 + 50), "{waited:?}");
    }

    #[tokio::test]
    async fn a_cancel_while_waiting_for_the_connection_ends_the_download_at_once() {
        let fixture = fixture(file(), vec![Serve::HalfThenDrop, Serve::Unavailable], true).await;
        let client = client();
        let cancel = CancellationToken::new();
        let limits = Limits {
            max_bytes: u64::MAX,
            deadline: None,
        };
        let usage = Usage {
            meter: &crate::meter::Unmetered,
            kind: UsageKind::Other,
        };
        let wording = Wording {
            what: kchess_contracts::said::STOCKFISH,
            from: kchess_contracts::said::GITHUB,
        };
        let request = || client.get(&fixture.url);
        let body = open(&client, request, limits, &cancel, usage, &wording)
            .await
            .unwrap();
        let reading = body.bytes();
        let cancelling = async {
            fixture
                .served
                .wait_for("a resume", |seen| seen.len() >= 2)
                .await;
            cancel.cancel();
            Instant::now()
        };
        let (read, cancelled_at) =
            tokio::join!(async { (reading.await, Instant::now()) }, cancelling);
        assert!(read.0.is_err_and(|error| error.aborted));
        assert!(read.1 - cancelled_at < Duration::from_secs(1));
    }

    #[tokio::test(start_paused = true)]
    async fn an_unavailable_server_is_asked_again_after_a_wait() {
        let fixture = fixture(file(), vec![Serve::Unavailable, Serve::Whole], false).await;
        let client = client();
        let started = Instant::now();
        let mut attempts = 0;
        let response = send_retrying(|| client.get(&fixture.url), None, &mut attempts)
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(attempts, 2);
        assert!(
            started.elapsed() >= SEND_WAITS[0],
            "waited before asking again"
        );
    }
}
