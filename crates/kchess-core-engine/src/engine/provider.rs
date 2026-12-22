use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::EngineContext;
use super::job;
use super::scheduler::Priority;
use super::slot::EngineSlot;
use crate::external_engine::{Acquired, ExternalEngineHost, Work};
use crate::host::Level;
use crate::tasks::lock;
use kchess_contracts::error::{CoreError, Result};

const BLOCKED_WAIT: Duration = Duration::from_secs(5);
const MIN_POLL: Duration = Duration::from_secs(2);
const RETRY_WAIT: Duration = Duration::from_secs(15);
pub const MAX_HASH: u32 = 1024;
const IDLE_BEFORE_CLOSE: Duration = Duration::from_secs(120);

pub fn variants() -> Vec<String> {
    std::iter::once("chess".to_string())
        .chain(fairy_names().map(str::to_string))
        .collect()
}

fn fairy_names() -> impl Iterator<Item = &'static str> {
    kchess_domain::variant::VARIANTS
        .iter()
        .filter_map(|key| kchess_domain::variant::Variant::from_key(key)?.fairy_name())
}

fn rules(variant: &str) -> Result<Option<&'static str>> {
    if variant.is_empty() || variant == "chess" {
        return Ok(None);
    }
    fairy_names()
        .find(|name| *name == variant)
        .map(Some)
        .ok_or_else(|| {
            CoreError::new(kchess_contracts::said::no_engine_here_plays(
                variant.to_string(),
            ))
        })
}

pub(crate) type Configured =
    Arc<dyn Fn() -> futures_util::future::BoxFuture<'static, Result<String>> + Send + Sync>;

#[derive(Clone)]
pub struct ProviderParts {
    pub host: Arc<dyn ExternalEngineHost>,
    pub configured: Configured,
    pub blocked: Arc<dyn Fn() -> bool + Send + Sync>,
}

struct Running {
    generation: u64,
    serving: CancellationToken,
    job: Option<CancellationToken>,
}

struct Inner {
    ctx: EngineContext,
    engine: Arc<EngineSlot>,
    running: Mutex<Option<Running>>,
    generations: std::sync::atomic::AtomicU64,
}

#[derive(Clone)]
pub struct Provider {
    inner: Arc<Inner>,
}

impl Provider {
    pub fn new(ctx: EngineContext) -> Provider {
        Provider {
            inner: Arc::new(Inner {
                engine: EngineSlot::new(ctx.clone(), IDLE_BEFORE_CLOSE),
                ctx,
                running: Mutex::new(None),
                generations: std::sync::atomic::AtomicU64::new(0),
            }),
        }
    }

    pub fn serving(&self) -> bool {
        lock(&self.inner.running).is_some()
    }

    pub fn start(&self, secret: String, parts: ProviderParts) {
        let serving = CancellationToken::new();
        let generation = 1 + self
            .inner
            .generations
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Some(old) = lock(&self.inner.running).replace(Running {
            generation,
            serving: serving.clone(),
            job: None,
        }) {
            old.serving.cancel();
            if let Some(job) = old.job {
                job.cancel();
            }
        }
        let inner = Arc::clone(&self.inner);
        crate::tasks::spawn(async move {
            serve(&inner, &secret, &parts, &serving, generation).await;
            let mut running = lock(&inner.running);
            if running
                .as_ref()
                .is_some_and(|now| now.generation == generation)
            {
                *running = None;
            }
        });
    }

    pub fn stop(&self) {
        if let Some(running) = lock(&self.inner.running).take() {
            running.serving.cancel();
            if let Some(job) = running.job {
                job.cancel();
            }
        }
        self.inner.engine.close();
    }

    pub fn restart_engine(&self) {
        self.interrupt();
        self.inner.engine.close();
    }

    pub fn interrupt(&self) {
        if let Some(job) = lock(&self.inner.running)
            .as_ref()
            .and_then(|running| running.job.clone())
        {
            job.cancel();
        }
    }
}

impl Inner {
    fn log(&self, level: Level, message: &str) {
        self.ctx.host.log(level, "engine-provider", message);
    }

    fn begin_job(&self, generation: u64) -> Option<CancellationToken> {
        let mut running = lock(&self.running);
        let current = running
            .as_mut()
            .filter(|now| now.generation == generation)?;
        let job = current.serving.child_token();
        current.job = Some(job.clone());
        self.engine.keep();
        Some(job)
    }

    fn end_job(&self, generation: u64) {
        if let Some(current) = lock(&self.running)
            .as_mut()
            .filter(|now| now.generation == generation)
        {
            current.job = None;
        }
    }
}

async fn wait(duration: Duration, cancel: &CancellationToken) {
    tokio::select! {
        () = tokio::time::sleep(duration) => {}
        () = cancel.cancelled() => {}
    }
}

async fn serve(
    inner: &Arc<Inner>,
    secret: &str,
    parts: &ProviderParts,
    serving: &CancellationToken,
    generation: u64,
) {
    while !serving.is_cancelled() {
        if (parts.blocked)() {
            wait(BLOCKED_WAIT, serving).await;
            continue;
        }
        let asked = tokio::time::Instant::now();
        match parts.host.acquire(secret, serving).await {
            Ok(None) => {
                if let Some(left) = MIN_POLL.checked_sub(asked.elapsed()) {
                    wait(left, serving).await;
                }
            }
            Ok(Some(acquired)) => {
                let Some(job) = inner.begin_job(generation) else {
                    return;
                };
                if (parts.blocked)() {
                    inner.log(
                        Level::Debug,
                        &format!("Request {} left during a live game", acquired.id),
                    );
                    inner.end_job(generation);
                    inner.engine.release();
                    continue;
                }
                let id = acquired.id.clone();
                if let Err(cause) = answer(inner, parts, acquired, &job, serving).await {
                    let level = if job.is_cancelled() {
                        Level::Debug
                    } else {
                        Level::Warn
                    };
                    inner.log(level, &format!("Request {id} ended: {}", cause.message));
                }
                inner.end_job(generation);
                inner.engine.release();
            }
            Err(cause) => {
                if serving.is_cancelled() {
                    return;
                }
                inner.log(
                    Level::Warn,
                    &format!("Waiting for requests failed: {}", cause.message),
                );
                wait(RETRY_WAIT, serving).await;
            }
        }
    }
}

async fn answer(
    inner: &Arc<Inner>,
    parts: &ProviderParts,
    acquired: Acquired,
    job: &CancellationToken,
    serving: &CancellationToken,
) -> Result<()> {
    let Acquired { id, work, .. } = acquired;
    let fairy = rules(&work.variant)?;
    let configured = (parts.configured)().await?;
    let located = inner.engine.locate(&configured, fairy.is_some()).await?;
    let target = inner.engine.open(&located, || job.is_cancelled())?.uci;
    let (lines, received) = mpsc::channel::<String>(UPLOAD_LINES);
    let body = reqwest::Body::wrap_stream(futures_util::stream::unfold(
        (received, job.clone()),
        |(mut received, job)| async move {
            let mut line = tokio::select! {
                biased;
                () = job.cancelled() => None,
                line = received.recv() => line,
            }?;
            line.push('\n');
            Some((
                Ok::<Bytes, std::io::Error>(Bytes::from(line)),
                (received, job),
            ))
        },
    ));
    let upload = parts.host.submit(&id, body, serving);
    let search = async {
        let outcome = search(inner, &target, &work, fairy, job, lines.clone()).await;
        drop(lines);
        outcome
    };
    tokio::pin!(upload);
    tokio::pin!(search);
    tokio::select! {
        uploaded = &mut upload => {
            job.cancel();
            let _ = search.await;
            inner.engine.release();
            uploaded
        }
        searched = &mut search => {
            let uploaded = if job.is_cancelled() {
                tokio::time::timeout(parts.host.request_timeout(), upload)
                    .await
                    .unwrap_or_else(|_| Err(parts.host.timed_out()))
            } else {
                upload.await
            };
            inner.engine.release();
            searched.and(uploaded)
        }
    }
}

async fn search(
    inner: &Arc<Inner>,
    target: &super::uci::UciController,
    work: &Work,
    fairy: Option<&'static str>,
    job: &CancellationToken,
    lines: mpsc::Sender<String>,
) -> Result<()> {
    inner
        .ctx
        .lease(Priority::Review, job, async {
            target.ready().await?;
            let allowed = inner.ctx.scheduler.search_threads().max(1);
            let threads = (work.threads.max(1) as usize).min(allowed).to_string();
            let hash = work.hash.clamp(1, MAX_HASH).to_string();
            let multi_pv = work.multi_pv.clamp(1, 5).to_string();
            let options = [
                ("Threads", threads.as_str()),
                ("Hash", hash.as_str()),
                ("MultiPV", multi_pv.as_str()),
                ("UCI_AnalyseMode", "true"),
                job::rules_option(fairy),
            ];
            target.ensure_options(&options).await?;
            let root = Some(work.initial_fen.as_str()).filter(|fen| !fen.is_empty());
            target.write(&job::position_command(root, &work.moves))?;
            let info = lines.clone();
            let finished = target
                .search(
                    &go_command(work),
                    move |line: &str| {
                        if line.starts_with("info ") && line.contains(" pv ") {
                            pass_on_if_there_is_room(&info, line);
                        }
                    },
                    None,
                    Some(job),
                )
                .await?;
            if finished.starts_with("bestmove") {
                let _ = lines.send(finished).await;
            }
            Ok(())
        })
        .await
}

const UPLOAD_LINES: usize = 256;

fn pass_on_if_there_is_room(lines: &mpsc::Sender<String>, line: &str) {
    let _ = lines.try_send(line.to_string());
}

fn go_command(work: &Work) -> String {
    if let Some(movetime) = work.movetime {
        format!("go movetime {}", movetime.max(1))
    } else if let Some(depth) = work.depth {
        format!("go depth {}", depth.max(1))
    } else if let Some(nodes) = work.nodes {
        format!("go nodes {}", nodes.max(1))
    } else {
        "go movetime 1000".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_stalled_upload_keeps_a_bounded_number_of_lines_and_still_sends_the_move() {
        let (lines, mut received) = mpsc::channel(UPLOAD_LINES);
        for depth in 0..UPLOAD_LINES * 40 {
            pass_on_if_there_is_room(&lines, &format!("info depth {depth} pv e2e4"));
        }
        assert_eq!(received.len(), UPLOAD_LINES);

        let sending = tokio::spawn(async move { lines.send("bestmove e2e4".into()).await });
        let mut last = None;
        while let Some(line) = received.recv().await {
            last = Some(line);
        }
        assert_eq!(last.as_deref(), Some("bestmove e2e4"));
        assert!(sending.await.expect("joined").is_ok());
    }
}
