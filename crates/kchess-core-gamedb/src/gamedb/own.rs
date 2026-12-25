use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rusqlite::OptionalExtension as _;
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::{Inner, import};
use crate::host::Level;
use crate::store::Database;
use crate::store::own_games::{self, OwnGames};
use crate::store::sql::Sql as _;
use crate::tasks::lock;
use kchess_contracts::CoreEvent;
use kchess_contracts::check::PgnPacking;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{DatabaseSource, ProfileArea, ProfileChange};

pub(crate) const OWN_ID: &str = "own";
pub(crate) const OWN_NAME: &str = "Your games";
pub(crate) const QUIET: Duration = Duration::from_secs(2);
const TREE_ROWS: usize = 229_376;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub passes: u64,
    pub served: u64,
    pub rebuilds: u64,
    pub building: bool,
}

pub(super) struct Own {
    lifetime: CancellationToken,
    pub(super) build: std::sync::Mutex<Option<CancellationToken>>,
    pub(super) idle: Notify,
    task: std::sync::Mutex<Option<JoinHandle<()>>>,
    asked: AtomicU64,
    wake: Notify,
    report: watch::Sender<Report>,
}

impl Own {
    pub(super) fn new() -> Own {
        Own {
            lifetime: CancellationToken::new(),
            build: std::sync::Mutex::new(None),
            idle: Notify::new(),
            task: std::sync::Mutex::new(None),
            asked: AtomicU64::new(0),
            wake: Notify::new(),
            report: watch::channel(Report::default()).0,
        }
    }

    pub(super) fn building(&self) -> bool {
        lock(&self.build).is_some()
    }
}

pub(super) fn start(inner: &Arc<Inner>, database: Arc<Database>, quiet: Duration) {
    let mut task = lock(&inner.own.task);
    if task.is_some() || inner.own.lifetime.is_cancelled() {
        return;
    }
    *task = Some(crate::tasks::spawn(keep(
        Arc::clone(inner),
        database,
        quiet,
    )));
}

pub(super) fn stop(inner: &Inner) {
    inner.own.lifetime.cancel();
}

pub(super) async fn close(inner: &Inner) {
    let task = lock(&inner.own.task).take();
    if let Some(task) = task
        && let Err(cause) = task.await
    {
        inner.host.log(
            Level::Error,
            "gamedb",
            &format!("Your games stopped: {cause}"),
        );
    }
}

#[cfg(any(test, feature = "test-support"))]
pub(super) async fn settle(inner: &Inner) -> Report {
    let own = &inner.own;
    let ticket = own.asked.fetch_add(1, Ordering::SeqCst) + 1;
    let mut report = own.report.subscribe();
    if lock(&own.task).is_none() {
        return *report.borrow();
    }
    own.wake.notify_one();
    tokio::select! {
        served = report.wait_for(|report| report.served >= ticket) => {
            served.map(|report| *report).unwrap_or_default()
        }
        () = own.lifetime.cancelled() => *own.report.borrow(),
    }
}

#[cfg(test)]
pub(super) fn report(inner: &Inner) -> watch::Receiver<Report> {
    inner.own.report.subscribe()
}

pub(super) fn refuse(id: &str, refusal: kchess_contracts::said::Said) -> Result<()> {
    if id == OWN_ID {
        return Err(CoreError::new(refusal));
    }
    Ok(())
}

enum Pass {
    Done(bool),
    Interrupted,
    Closed,
}

async fn keep(inner: Arc<Inner>, database: Arc<Database>, quiet: Duration) {
    let own = &inner.own;
    let mut changes = database.own_games_changes();
    let asked = || own.asked.load(Ordering::SeqCst) > own.report.borrow().served;
    let mut due = true;
    loop {
        if !due {
            tokio::select! {
                () = own.lifetime.cancelled() => return,
                changed = changes.changed() => if changed.is_err() { return },
                () = own.wake.notified() => {}
            }
        }
        while !asked() {
            tokio::select! {
                () = own.lifetime.cancelled() => return,
                () = tokio::time::sleep(quiet) => break,
                changed = changes.changed() => if changed.is_err() { return },
                () = own.wake.notified() => {}
            }
        }
        let serving = own.asked.load(Ordering::SeqCst);
        changes.borrow_and_update();
        let rebuilt = match pass(&inner, &database).await {
            Ok(Pass::Done(rebuilt)) => rebuilt,
            Ok(Pass::Interrupted) => {
                due = true;
                continue;
            }
            Ok(Pass::Closed) => return,
            Err(cause) => {
                inner.host.log(
                    Level::Warn,
                    "gamedb",
                    &format!("Your games not updated: {}", cause.message),
                );
                false
            }
        };
        due = false;
        own.report.send_modify(|report| {
            report.passes += 1;
            report.served = report.served.max(serving);
            report.rebuilds += u64::from(rebuilt);
        });
    }
}

struct Building<'a>(&'a Inner);

impl Drop for Building<'_> {
    fn drop(&mut self) {
        lock(&self.0.own.build).take();
        self.0
            .own
            .report
            .send_modify(|report| report.building = false);
    }
}

async fn claim(inner: &Inner) -> Option<(CancellationToken, Building<'_>)> {
    let own = &inner.own;
    loop {
        let idle = own.idle.notified();
        tokio::pin!(idle);
        idle.as_mut().enable();
        if own.lifetime.is_cancelled() {
            return None;
        }
        {
            let running = lock(&inner.running);
            if running.is_none() {
                let token = own.lifetime.child_token();
                *lock(&own.build) = Some(token.clone());
                return Some((token, Building(inner)));
            }
        }
        tokio::select! {
            () = idle => {}
            () = own.lifetime.cancelled() => return None,
        }
    }
}

async fn pass(inner: &Arc<Inner>, database: &Arc<Database>) -> Result<Pass> {
    let Some((token, _building)) = claim(inner).await else {
        return Ok(Pass::Closed);
    };
    let stored = fingerprint(inner).await;
    let games = database
        .read_async(move |ctx| own_games::own_games(ctx.host, ctx.db, stored.as_deref()))
        .await?;
    let file = inner.file(OWN_ID);
    let (fingerprint, pgn) = match games {
        OwnGames::Unchanged => return Ok(Pass::Done(false)),
        OwnGames::Empty => {
            if !file.is_file() {
                return Ok(Pass::Done(false));
            }
            remove(inner).await;
            return Ok(Pass::Done(true));
        }
        OwnGames::Changed { fingerprint, pgn } => {
            (fingerprint, Arc::<[u8]>::from(pgn.into_bytes()))
        }
    };
    std::fs::create_dir_all(&inner.dir).map_err(|e| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_CREATE_THE_DATABASES_FOLDER,
            e,
        )
    })?;
    inner
        .own
        .report
        .send_modify(|report| report.building = true);
    let mut built = build(inner, file.is_file(), &fingerprint, &pgn, &token).await;
    if let Err(cause) = &built
        && file.is_file()
        && !token.is_cancelled()
    {
        inner.host.log(
            Level::Warn,
            "gamedb",
            &format!("Your games written afresh: {}", cause.message),
        );
        inner.release(OWN_ID).await;
        import::remove_files(&file);
        built = build(inner, false, &fingerprint, &pgn, &token).await;
    }
    match built {
        Ok(count) => {
            if count.games == 0 {
                remove(inner).await;
            } else {
                databases_changed(inner);
            }
            Ok(Pass::Done(true))
        }
        Err(_) if inner.own.lifetime.is_cancelled() => Ok(Pass::Closed),
        Err(_) if token.is_cancelled() => Ok(Pass::Interrupted),
        Err(cause) => Err(cause),
    }
}

async fn build(
    inner: &Inner,
    existing: bool,
    fingerprint: &str,
    pgn: &Arc<[u8]>,
    token: &CancellationToken,
) -> Result<import::Count> {
    struct Quiet(CancellationToken);
    impl import::Watch for Quiet {
        fn reading(&mut self, _: import::Count) {}
        fn indexing(&mut self, _: import::Count) {}
        fn cancelled(&self) -> bool {
            self.0.is_cancelled()
        }
    }
    let target = if existing {
        import::Target::Replace {
            file: inner.file(OWN_ID),
        }
    } else {
        inner.new_target(OWN_ID, OWN_NAME.to_string(), DatabaseSource::Own, None)
    };
    let input = import::Input {
        reader: Cursor::new(Arc::clone(pgn)),
        total_bytes: pgn.len() as u64,
        packing: PgnPacking::Plain,
        label: Some(fingerprint.to_string()),
        keep: None,
        entry: None,
    };
    let dir = inner.dir.clone();
    let host = Arc::clone(&inner.host);
    let mut watch = Quiet(token.clone());
    tokio::task::spawn_blocking(move || {
        let count = import::read_into(input, &target, &dir, TREE_ROWS, &mut watch)?;
        if let import::Target::New { file, .. } = &target {
            crate::store::restrict_database(file, host.as_ref(), "gamedb");
        }
        Ok(count)
    })
    .await
    .map_err(|_| CoreError::new(kchess_contracts::said::YOUR_GAMES_STOPPED_IT_IS_WRITTEN_AGAIN))?
}

async fn fingerprint(inner: &Inner) -> Option<String> {
    if !inner.file(OWN_ID).is_file() {
        return None;
    }
    let read = match inner.reader(OWN_ID) {
        Ok(lane) => {
            lane.run(|db| {
                db.query_row(
                    "SELECT file FROM imports WHERE finished_at IS NOT NULL
                     ORDER BY id DESC LIMIT 1",
                    [],
                    |row| row.get::<_, Option<String>>(0),
                )
                .optional()
                .sql()
            })
            .await
        }
        Err(error) => Err(error),
    };
    match read {
        Ok(fingerprint) => fingerprint.flatten(),
        Err(cause) => {
            inner.host.log(
                Level::Debug,
                "gamedb",
                &format!("Your games unread: {}", cause.message),
            );
            None
        }
    }
}

async fn remove(inner: &Inner) {
    inner.release(OWN_ID).await;
    import::remove_files(&inner.file(OWN_ID));
    databases_changed(inner);
}

fn databases_changed(inner: &Inner) {
    inner.listed.forget();
    inner.host.emit(CoreEvent::ProfileChanged(ProfileChange {
        areas: vec![ProfileArea::GameDb],
        origin: crate::connection::NOBODY,
    }));
}
