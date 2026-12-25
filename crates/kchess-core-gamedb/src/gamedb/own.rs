use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::sync::{Notify, mpsc, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::own_write::{self, Followed};
use super::{Inner, import};
use crate::host::Level;
use crate::store::Database;
use crate::store::own_games::{self, Changed, Key, Source, Version, Versions};
use crate::tasks::lock;
use kchess_contracts::CoreEvent;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{DatabaseSource, ProfileArea, ProfileChange};

pub(crate) const OWN_ID: &str = "own";
pub(crate) const OWN_NAME: &str = "Your games";
pub(crate) const QUIET: Duration = Duration::from_secs(2);
const VERSIONS_AT_ONCE: u32 = 2_000;
const SOURCES_AT_ONCE: usize = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub passes: u64,
    pub served: u64,
    pub rebuilds: u64,
    pub from_every_game: u64,
    pub building: bool,
}

#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Held {
    pub holding: bool,
    pub pass_waits: bool,
    pub close_waits: bool,
}

pub(super) struct Own {
    lifetime: CancellationToken,
    pub(super) build: std::sync::Mutex<Option<CancellationToken>>,
    pub(super) idle: Notify,
    task: std::sync::Mutex<Option<JoinHandle<()>>>,
    asked: AtomicU64,
    wake: Notify,
    report: watch::Sender<Report>,
    pub(super) held: watch::Sender<Held>,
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
            held: watch::channel(Held::default()).0,
        }
    }

    pub(super) fn building(&self) -> bool {
        lock(&self.build).is_some()
    }

    fn building_now(&self) {
        self.report.send_modify(|report| report.building = true);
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
    inner.own.held.send_modify(|held| held.close_waits = true);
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

async fn held_here(own: &Own) {
    let mut held = own.held.subscribe();
    if !held.borrow().holding {
        return;
    }
    own.held.send_modify(|held| held.pass_waits = true);
    held.wait_for(|held| !held.holding).await.ok();
}

enum Pass {
    Done(Written),
    Interrupted,
    Closed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Written {
    Nothing,
    Changes,
    EveryGame,
}

enum Unread {
    Everything,
    Games(BTreeSet<Key>),
}

impl Unread {
    fn and(&mut self, changed: Changed) {
        match (&mut *self, changed) {
            (Unread::Games(known), Changed::Games(more)) => known.extend(more),
            _ => *self = Unread::Everything,
        }
    }
}

async fn keep(inner: Arc<Inner>, database: Arc<Database>, quiet: Duration) {
    let own = &inner.own;
    let mut changes = database.own_games_changes();
    let asked = || own.asked.load(Ordering::SeqCst) > own.report.borrow().served;
    let mut due = true;
    let mut unread = Unread::Everything;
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
        let written = match pass(&inner, &database, &mut unread).await {
            Ok(Pass::Done(written)) => {
                unread = Unread::Games(BTreeSet::new());
                written
            }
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
                unread = Unread::Everything;
                Written::Nothing
            }
        };
        due = false;
        own.report.send_modify(|report| {
            report.passes += 1;
            report.served = report.served.max(serving);
            report.rebuilds += u64::from(written != Written::Nothing);
            report.from_every_game += u64::from(written == Written::EveryGame);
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

async fn pass(inner: &Arc<Inner>, database: &Arc<Database>, unread: &mut Unread) -> Result<Pass> {
    let Some((token, _building)) = claim(inner).await else {
        return Ok(Pass::Closed);
    };
    held_here(&inner.own).await;
    let changed = database
        .read_async(|ctx| own_games::changed_since_read(ctx.db))
        .await?;
    unread.and(changed);
    let written = match differing(inner, database, unread).await? {
        Some(keys) if keys.is_empty() => return Ok(Pass::Done(Written::Nothing)),
        Some(keys) => follow(inner, database, keys, &token).await,
        None => Ok(None),
    };
    let written = match written {
        Ok(Some(written)) => Ok(written),
        Ok(None) => write_afresh(inner, database, &token).await,
        Err(cause) if token.is_cancelled() => Err(cause),
        Err(cause) => {
            inner.host.log(
                Level::Warn,
                "gamedb",
                &format!("Your games not followed: {}", cause.message),
            );
            write_afresh(inner, database, &token).await
        }
    };
    match written {
        Ok(written) => Ok(Pass::Done(written)),
        Err(_) if inner.own.lifetime.is_cancelled() => Ok(Pass::Closed),
        Err(_) if token.is_cancelled() => Ok(Pass::Interrupted),
        Err(cause) => Err(cause),
    }
}

async fn differing(
    inner: &Inner,
    database: &Arc<Database>,
    unread: &Unread,
) -> Result<Option<Vec<Key>>> {
    let file = inner.file(OWN_ID);
    if !file.is_file() {
        return Ok(None);
    }
    match unread {
        Unread::Games(keys) if keys.len() > own_write::MOST_CHANGED => Ok(None),
        Unread::Games(keys) => {
            let follows = looked_at(inner, move || own_write::can_follow(&file)).await;
            Ok((follows == Some(true)).then(|| keys.iter().cloned().collect()))
        }
        Unread::Everything => match looked_at(inner, move || own_write::versions(&file)).await {
            Some(Some(written)) => compared(database, written).await,
            _ => Ok(None),
        },
    }
}

async fn looked_at<T: Send + 'static>(
    inner: &Inner,
    look: impl FnOnce() -> Result<T> + Send + 'static,
) -> Option<T> {
    match blocking(look).await {
        Ok(found) => Some(found),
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

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work).await.map_err(|_| {
        CoreError::new(kchess_contracts::said::YOUR_GAMES_STOPPED_IT_IS_WRITTEN_AGAIN)
    })?
}

async fn compared(
    database: &Arc<Database>,
    mut written: HashMap<Key, Version>,
) -> Result<Option<Vec<Key>>> {
    let mut differing = Vec::new();
    let mut compare = |games: Versions| {
        for (key, version) in games {
            if written.remove(&key) != Some(version) {
                differing.push(key);
            }
        }
        differing.len() <= own_write::MOST_CHANGED
    };
    let mut after = Some(i64::MIN);
    while let Some(from) = after {
        let (games, more) = database
            .read_async(move |ctx| own_games::synced_versions(ctx.db, from, VERSIONS_AT_ONCE))
            .await?;
        if !compare(games) {
            return Ok(None);
        }
        after = more;
    }
    let played = database
        .read_async(|ctx| own_games::played_versions(ctx.db))
        .await?;
    if !compare(played) {
        return Ok(None);
    }
    differing.extend(written.into_keys());
    Ok((differing.len() <= own_write::MOST_CHANGED).then_some(differing))
}

type Read = Vec<(Key, Option<Source>)>;

async fn sources(database: &Arc<Database>, keys: &[Key]) -> Result<Read> {
    let keys = keys.to_vec();
    database
        .read_async(move |ctx| {
            keys.into_iter()
                .map(|key| own_games::source(ctx.db, &key).map(|source| (key, source)))
                .collect()
        })
        .await
}

async fn follow(
    inner: &Inner,
    database: &Arc<Database>,
    keys: Vec<Key>,
    token: &CancellationToken,
) -> Result<Option<Written>> {
    let mut changed = Vec::with_capacity(keys.len());
    for keys in keys.chunks(SOURCES_AT_ONCE) {
        changed.extend(sources(database, keys).await?);
    }
    inner.own.building_now();
    let (file, dir, mut watch) = (inner.file(OWN_ID), inner.dir.clone(), Quiet(token.clone()));
    let followed = blocking(move || own_write::follow(&file, &dir, changed, &mut watch)).await?;
    Ok(match followed {
        Followed::Same => Some(Written::Nothing),
        Followed::Changed { games } => {
            written(inner, games).await;
            Some(Written::Changes)
        }
        Followed::NoRoom => None,
    })
}

async fn written(inner: &Inner, games: u64) {
    if games == 0 {
        remove(inner).await;
    } else {
        databases_changed(inner);
    }
}

async fn write_afresh(
    inner: &Inner,
    database: &Arc<Database>,
    token: &CancellationToken,
) -> Result<Written> {
    let file = inner.file(OWN_ID);
    let keys = database
        .read_async(|ctx| own_games::in_order(ctx.db))
        .await?;
    if keys.is_empty() {
        if !file.is_file() {
            return Ok(Written::Nothing);
        }
        remove(inner).await;
        return Ok(Written::EveryGame);
    }
    std::fs::create_dir_all(&inner.dir).map_err(|e| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_CREATE_THE_DATABASES_FOLDER,
            e,
        )
    })?;
    inner.own.building_now();
    let existing = file.is_file();
    let mut built = build(
        inner,
        database,
        existing.then(|| file.clone()),
        &keys,
        token,
    )
    .await;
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
        built = build(inner, database, None, &keys, token).await;
    }
    written(inner, built?.games).await;
    Ok(Written::EveryGame)
}

struct Quiet(CancellationToken);

impl import::Watch for Quiet {
    fn reading(&mut self, _: import::Count) {}
    fn indexing(&mut self, _: import::Count) {}
    fn cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
}

async fn build(
    inner: &Inner,
    database: &Arc<Database>,
    existing: Option<PathBuf>,
    keys: &[Key],
    token: &CancellationToken,
) -> Result<import::Count> {
    let target = match existing {
        Some(file) => import::Target::Replace { file },
        None => inner.new_target(OWN_ID, OWN_NAME.to_string(), DatabaseSource::Own, None),
    };
    let dir = inner.dir.clone();
    let host = Arc::clone(&inner.host);
    let mut watch = Quiet(token.clone());
    let (send, mut receive) = mpsc::channel::<Result<Read>>(2);
    let mut awaited = keys.len().div_ceil(SOURCES_AT_ONCE);
    let every_source = std::iter::from_fn(move || {
        awaited = awaited.checked_sub(1)?;
        Some(receive.blocking_recv().unwrap_or_else(|| {
            Err(CoreError::new(
                kchess_contracts::said::YOUR_GAMES_STOPPED_IT_IS_WRITTEN_AGAIN,
            ))
        }))
    })
    .flat_map(|read| match read {
        Ok(read) => (read.into_iter().filter_map(|(_, source)| source).map(Ok)).collect(),
        Err(cause) => vec![Err(cause)],
    });
    let writing = blocking(move || {
        let count = own_write::write_afresh(&target, &dir, &mut watch, every_source)?;
        if let import::Target::New { file, .. } = &target {
            crate::store::restrict_database(file, host.as_ref(), "gamedb");
        }
        Ok(count)
    });
    let reading = async move {
        for keys in keys.chunks(SOURCES_AT_ONCE) {
            let read = sources(database, keys).await;
            let failed = read.is_err();
            if send.send(read).await.is_err() || failed {
                return;
            }
        }
    };
    let (count, ()) = tokio::join!(writing, reading);
    count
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
