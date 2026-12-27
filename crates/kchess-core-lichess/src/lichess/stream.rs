#![cfg_attr(not(test), deny(clippy::indexing_slicing))]

use std::sync::Arc;
use std::time::Duration;

use futures_util::{Stream, StreamExt};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::online::session::RETRY;
use crate::host::Host;
use kchess_contracts::error::CoreError;
use kchess_contracts::said::Said;

pub(crate) const MAX_LINE_BYTES: usize = 2_000_000;
pub const IDLE: Duration = Duration::from_secs(45);
pub const EVENTS_KEEP_ALIVE: Duration = Duration::from_secs(7);
pub const SEEK_KEEP_ALIVE: Duration = Duration::from_secs(10);

pub fn stalled_after(keep_alive_every: Duration) -> Duration {
    keep_alive_every * 3 + Duration::from_secs(1)
}

pub use kchess_core_base::retry::Backoff;

#[derive(Clone, Debug)]
pub(crate) struct LineOptions {
    pub max_line_bytes: usize,
    pub idle: Duration,
    pub heartbeats: bool,
}

impl Default for LineOptions {
    fn default() -> LineOptions {
        LineOptions {
            max_line_bytes: MAX_LINE_BYTES,
            idle: IDLE,
            heartbeats: false,
        }
    }
}

const OVERSIZED: kchess_contracts::said::Said =
    kchess_contracts::said::LICHESS_SENT_AN_OVERSIZED_STREAM_RECORD;
const STALLED: kchess_contracts::said::Said =
    kchess_contracts::said::LICHESS_STREAM_STALLED_RECONNECTING;

const RECONNECTING: Said = kchess_contracts::said::CONNECTION_INTERRUPTED_RECONNECTING;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Followed {
    Ended,
    Stalled,
}

impl Followed {
    pub(crate) fn ended(self) -> kchess_contracts::error::Result<()> {
        match self {
            Followed::Ended => Ok(()),
            Followed::Stalled => {
                Err(CoreError::new(STALLED).with_kind(kchess_contracts::error::ErrorKind::TimedOut))
            }
        }
    }
}

pub(crate) async fn reconnect_wait(
    host: &Arc<dyn Host>,
    wait: Duration,
    network: bool,
    cancel: &CancellationToken,
) {
    let connectivity = host.connectivity();
    if let Some(connectivity) = &connectivity {
        connectivity.watch(Arc::clone(host));
    }
    let returned = connectivity
        .as_ref()
        .filter(|_| network)
        .map(|connectivity| connectivity.back_online());
    let back_online = async move {
        match returned {
            Some(returned) => returned.await,
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        _ = cancel.cancelled() => {}
        _ = tokio::time::sleep(wait) => {}
        () = back_online => {}
    }
}

pub(crate) struct Reopening<'a> {
    host: &'a Arc<dyn Host>,
    cancel: &'a CancellationToken,
    backoff: Backoff,
    opened_at: Option<Instant>,
    lost_at: Option<Instant>,
    failures: u32,
}

impl<'a> Reopening<'a> {
    pub(crate) fn new(host: &'a Arc<dyn Host>, cancel: &'a CancellationToken) -> Reopening<'a> {
        Reopening {
            host,
            cancel,
            backoff: Backoff::default(),
            opened_at: None,
            lost_at: None,
            failures: 0,
        }
    }

    pub(crate) fn opened(&mut self) {
        self.opened_at = Some(Instant::now());
    }

    pub(crate) async fn after(
        &mut self,
        cause: &CoreError,
        lost: impl FnOnce(Option<&Said>),
    ) -> bool {
        if let Some(opened_at) = self.opened_at.take() {
            self.lost_at = Some(Instant::now());
            if opened_at.elapsed() >= self.backoff.most {
                self.failures = 0;
            }
        }
        let in_time = self
            .lost_at
            .is_some_and(|lost_at| lost_at.elapsed() <= RETRY.budget);
        if self.cancel.is_cancelled() || !in_time || !cause.is_transient() {
            return false;
        }
        self.failures += 1;
        lost((self.failures > 1).then_some(&RECONNECTING));
        let wait = self.backoff.after(self.failures);
        reconnect_wait(self.host, wait, true, self.cancel).await;
        !self.cancel.is_cancelled()
    }
}

pub(crate) fn connection_dropped() -> CoreError {
    CoreError::new(kchess_contracts::said::THE_CONNECTION_TO_LICHESS_DROPPED)
        .with_kind(kchess_contracts::error::ErrorKind::Offline)
}

pub(crate) async fn read_lines<S, B, E, F, Err>(
    body: S,
    cancel: &CancellationToken,
    options: &LineOptions,
    mut on_line: F,
) -> std::result::Result<Followed, Err>
where
    S: Stream<Item = std::result::Result<B, E>> + Unpin,
    B: AsRef<[u8]>,
    F: FnMut(&str) -> std::result::Result<(), Err>,
    Err: From<CoreError>,
{
    let mut body = body;
    let mut tail: Vec<u8> = Vec::new();
    let max = options.max_line_bytes;
    loop {
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(super::aborted().into()),
            answer = tokio::time::timeout(options.idle, body.next()) => answer,
        };
        let chunk = match next {
            Err(_) => return Ok(Followed::Stalled),
            Ok(None) => break,
            Ok(Some(Err(_))) => return Err(connection_dropped().into()),
            Ok(Some(Ok(chunk))) => chunk,
        };
        tail.extend_from_slice(chunk.as_ref());
        let mut start = 0;
        while let Some(rest) = tail.get(start..)
            && let Some(offset) = rest.iter().position(|byte| *byte == b'\n')
        {
            if offset > max {
                return Err(CoreError::new(OVERSIZED).into());
            }
            emit(
                rest.get(..offset).unwrap_or_default(),
                options.heartbeats,
                &mut on_line,
            )?;
            start += offset + 1;
        }
        if start > 0 {
            tail.drain(..start);
        }
        if tail.len() > max {
            return Err(CoreError::new(OVERSIZED).into());
        }
    }
    if !tail.is_empty() {
        emit(&tail, options.heartbeats, &mut on_line)?;
    }
    Ok(Followed::Ended)
}

async fn next_within<S, B, E>(
    body: &mut S,
    idle: Option<Duration>,
) -> std::result::Result<Option<std::result::Result<B, E>>, CoreError>
where
    S: Stream<Item = std::result::Result<B, E>> + Unpin,
{
    match idle {
        Some(idle) => tokio::time::timeout(idle, body.next())
            .await
            .map_err(|_| super::policy::timed_out()),
        None => Ok(body.next().await),
    }
}

pub(crate) async fn read_chunks<S, B, E, F, Err>(
    body: S,
    cancel: &CancellationToken,
    idle: Option<Duration>,
    mut on_chunk: F,
) -> std::result::Result<(), Err>
where
    S: Stream<Item = std::result::Result<B, E>> + Unpin,
    B: AsRef<[u8]>,
    F: FnMut(&str) -> std::result::Result<(), Err>,
    Err: From<CoreError>,
{
    let mut body = body;
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(super::aborted().into()),
            answer = next_within(&mut body, idle) => answer,
        };
        let Some(item) = next.map_err(Err::from)? else {
            break;
        };
        let chunk = item.map_err(|_| connection_dropped())?;
        pending.extend_from_slice(chunk.as_ref());
        let complete = match std::str::from_utf8(&pending) {
            Ok(_) => pending.len(),
            Err(cause) if cause.error_len().is_none() => cause.valid_up_to(),
            Err(_) => pending.len(),
        };
        if complete > 0 {
            let text =
                String::from_utf8_lossy(pending.get(..complete).unwrap_or_default()).into_owned();
            pending.drain(..complete);
            on_chunk(&text)?;
        }
    }
    if !pending.is_empty() {
        let text = String::from_utf8_lossy(&pending).into_owned();
        on_chunk(&text)?;
    }
    Ok(())
}

fn emit<F, Err>(line: &[u8], heartbeats: bool, on_line: &mut F) -> std::result::Result<(), Err>
where
    F: FnMut(&str) -> std::result::Result<(), Err>,
{
    let text = String::from_utf8_lossy(line);
    let trimmed = text.trim();
    if trimmed.is_empty() && !heartbeats {
        return Ok(());
    }
    on_line(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream_of(
        chunks: Vec<&'static [u8]>,
    ) -> impl Stream<Item = std::result::Result<Vec<u8>, String>> + Unpin {
        futures_util::stream::iter(
            chunks
                .into_iter()
                .map(|chunk| Ok(chunk.to_vec()))
                .collect::<Vec<_>>(),
        )
    }

    #[tokio::test]
    async fn reassembles_lines_split_across_chunks() {
        let mut seen = Vec::new();
        read_lines(
            stream_of(vec![b"{\"a\"", b":1}\n{\"b\":2}\npart", b"ial\n"]),
            &CancellationToken::new(),
            &LineOptions::default(),
            |line| {
                seen.push(line.to_string());
                Ok::<(), CoreError>(())
            },
        )
        .await
        .unwrap();
        assert_eq!(seen, vec![r#"{"a":1}"#, r#"{"b":2}"#, "partial"]);
    }

    #[tokio::test]
    async fn rejects_an_oversized_line_measured_from_its_start() {
        let body = stream_of(vec![b"xxxxxxxxxxxxxxxxxxxx\n"]);
        let options = LineOptions {
            max_line_bytes: 10,
            ..LineOptions::default()
        };
        let error: CoreError = read_lines(body, &CancellationToken::new(), &options, |_| {
            Ok::<(), CoreError>(())
        })
        .await
        .unwrap_err();
        assert!(error.message.contains("oversized"));
    }
}
