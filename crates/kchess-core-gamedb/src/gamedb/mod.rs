mod buckets;
mod databases;
pub mod deep;
pub mod edit;
mod editing;
pub(crate) mod endgames;
pub(crate) mod event;
pub(crate) mod explore;
pub(crate) mod import;
pub(crate) mod insights;
pub(crate) mod interest;
mod keyed;
pub(crate) mod lichess;
mod lone;
pub(crate) mod master;
pub(crate) mod names;
pub mod novelty;
pub(crate) mod opening;
pub mod own;
mod own_write;
pub mod player;
mod prepare;
mod reading;
mod recount;
mod references;
pub(crate) mod repertoire;
mod replayed;
pub(crate) mod report;
mod runs;
pub(crate) mod scan;
pub mod schema;
pub(crate) mod search;
pub(crate) mod similar;
pub(crate) mod style;
pub(crate) mod tcec;
pub(crate) mod tournament;
pub(crate) mod tree;
pub(crate) mod trends;
mod upgrades;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

use tokio_util::sync::CancellationToken;

use crate::host::{Config, Host};
use crate::store::Database;
use crate::store::sql::{Lane, LaneMessages};
use crate::tasks::lock;
use kchess_contracts::CoreEvent;
use kchess_contracts::check::PgnPacking;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    DatabaseInfo, DatabaseSource, GameDbPhase as Phase, GameDbProgress, ProfileArea, ProfileChange,
};
use kchess_domain::gamedb;

const TREE_ROWS: usize = 1_835_008;
const FEW_ROWS: usize = 4_096;
const COPY_PREFIX: &str = ".copy-";
const REPORT_EVERY: Duration = Duration::from_millis(250);

struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct Running {
    cancel: CancellationToken,
    database: String,
}

struct Inner {
    host: Arc<dyn Host>,
    profile: PathBuf,
    dir: PathBuf,
    readers: Mutex<HashMap<String, Arc<Lane>>>,
    upgrades: upgrades::Upgrades,
    running: Mutex<Option<Arc<Running>>>,
    listed: Arc<explore::Listed>,
    samples: Arc<style::Samples>,
    own: own::Own,
    deleted: Mutex<HashMap<String, tempfile::TempPath>>,
    #[cfg(test)]
    hold_imports: AtomicBool,
}

pub struct GameDbService {
    inner: Arc<Inner>,
}

struct Importing<'a> {
    inner: &'a Inner,
    running: Arc<Running>,
    end: Option<GameDbProgress>,
    writer: Option<Arc<upgrades::Writer>>,
}

impl Drop for Importing<'_> {
    fn drop(&mut self) {
        self.writer.take();
        self.running.cancel.cancel();
        {
            let mut running = lock(&self.inner.running);
            if running
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, &self.running))
            {
                running.take();
            }
        }
        let end = self.end.take().unwrap_or_else(|| GameDbProgress {
            phase: Phase::Cancelled,
            database: self.running.database.clone(),
            games: 0,
            skipped: 0,
            bytes: 0,
            total_bytes: None,
            month: None,
            message: None,
        });
        self.inner.host.emit(CoreEvent::GameDbProgress(end));
        self.inner.own.idle.notify_waiters();
    }
}

struct Reporter {
    host: Arc<dyn Host>,
    database: String,
    cancel: CancellationToken,
    last: Option<Instant>,
    earlier: import::Count,
    month: Option<String>,
    #[cfg(test)]
    hold: bool,
}

impl Reporter {
    fn new(host: &Arc<dyn Host>, database: &str, cancel: &CancellationToken) -> Reporter {
        Reporter {
            host: Arc::clone(host),
            database: database.to_string(),
            cancel: cancel.clone(),
            last: None,
            earlier: import::Count::default(),
            month: None,
            #[cfg(test)]
            hold: false,
        }
    }

    fn send(&mut self, phase: Phase, count: import::Count, force: bool) {
        if !force && self.last.is_some_and(|last| last.elapsed() < REPORT_EVERY) {
            return;
        }
        self.last = Some(Instant::now());
        let count = import::Count {
            games: self.earlier.games + count.games,
            skipped: self.earlier.skipped + count.skipped,
            ..count
        };
        self.host.emit(CoreEvent::GameDbProgress(GameDbProgress {
            month: self.month.clone(),
            ..progress(phase, &self.database, count, None)
        }));
    }
}

impl import::Watch for Reporter {
    fn reading(&mut self, count: import::Count) {
        self.send(Phase::Reading, count, false);
        #[cfg(test)]
        if self.hold {
            tokio::runtime::Handle::current().block_on(self.cancel.cancelled());
        }
    }

    fn indexing(&mut self, count: import::Count) {
        self.send(Phase::Indexing, count, true);
    }

    fn cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
}

fn progress(
    phase: Phase,
    database: &str,
    count: import::Count,
    message: Option<kchess_contracts::said::Said>,
) -> GameDbProgress {
    GameDbProgress {
        phase,
        database: database.to_string(),
        games: count.games,
        skipped: count.skipped,
        bytes: count.bytes,
        total_bytes: (count.total_bytes > 0).then_some(count.total_bytes),
        month: None,
        message,
    }
}

fn new_id(name: &str) -> String {
    let mut stem: String = gamedb::fold_name(name)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .filter(|c| c.is_ascii())
        .take(28)
        .collect();
    stem = stem.trim_matches('-').to_string();
    if stem.is_empty() {
        stem = "games".to_string();
    }
    let mut suffix = [0u8; 3];
    if getrandom::fill(&mut suffix).is_err() {
        suffix.copy_from_slice(&crate::time::now_ms().to_le_bytes()[..3]);
    }
    format!("{stem}-{:02x}{:02x}{:02x}", suffix[0], suffix[1], suffix[2])
}

fn file_stem(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let lower = name.to_ascii_lowercase();
    let stem = [
        ".pgn.zst", ".pgn.bz2", ".pgn.zip", ".pgn.7z", ".zip", ".7z", ".pgn",
    ]
    .iter()
    .find_map(|ext| {
        lower
            .ends_with(ext)
            .then(|| &name[..name.len() - ext.len()])
    })
    .unwrap_or(&name);
    let stem: String = stem.trim().chars().take(80).collect();
    if stem.is_empty() {
        "Games".to_string()
    } else {
        stem
    }
}

impl Inner {
    fn file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.{}", schema::EXTENSION))
    }

    fn make_dir(&self) -> Result<()> {
        std::fs::create_dir_all(&self.dir).map_err(|e| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_CREATE_THE_DATABASES_FOLDER,
                e,
            )
        })
    }

    fn accepts_games(&self, id: &str) -> Result<PathBuf> {
        own::refuse(
            id,
            kchess_contracts::said::YOUR_GAMES_HOLDS_ONLY_YOUR_OWN_GAMES,
        )?;
        let file = self.file(id);
        if !file.is_file() {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_DATABASE_IS_NOT_ON_THIS_COMPUTER,
            ));
        }
        Ok(file)
    }

    fn reader(&self, id: &str) -> Result<Arc<Lane>> {
        if !kchess_contracts::check::is_database_id(id) || !self.file(id).is_file() {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_DATABASE_IS_NOT_ON_THIS_COMPUTER,
            ));
        }
        self.upgrades.begin(self, id);
        let mut readers = lock(&self.readers);
        if let Some(lane) = readers.get(id) {
            return Ok(Arc::clone(lane));
        }
        let path = self.file(id);
        let lane = Arc::new(Lane::new(
            "gamedb",
            LaneMessages {
                closed: kchess_contracts::said::GAME_DATABASE_CLOSED,
                stopped: kchess_contracts::said::GAME_DATABASE_STOPPED_RETRY_THE_OPERATION,
            },
            Arc::clone(&self.host),
            move |_| schema::open_read(&path),
        ));
        readers.insert(id.to_string(), Arc::clone(&lane));
        Ok(lane)
    }

    async fn release(&self, id: &str) -> Arc<upgrades::Writer> {
        let writer = self.upgrades.end(id).await;
        let lane = lock(&self.readers).remove(id);
        if let Some(lane) = lane {
            lane.close().await;
        }
        writer
    }

    fn running(&self) -> Option<Arc<Running>> {
        lock(&self.running).clone()
    }

    fn logged<T>(&self, method: &str, result: Result<T>) -> Result<T> {
        crate::host::logged(&*self.host, "gamedb", "Game database", method, result)
    }

    fn sweep(&self) {
        let running = lock(&self.running);
        if running.is_some() || self.own.building() {
            return;
        }
        let Some(_held_off) = self.upgrades.hold_off_if_no_file_is_written() else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if name.starts_with(".tree-") || name.starts_with(".deep-") {
                std::fs::remove_dir_all(&path).ok();
            } else if name.starts_with(COPY_PREFIX) {
                std::fs::remove_file(&path).ok();
            } else if name.ends_with(".partial") {
                import::remove_files(&path);
            }
        }
    }

    fn ids(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                (path.extension()? == schema::EXTENSION)
                    .then(|| path.file_stem()?.to_str().map(str::to_string))?
            })
            .filter(|id| kchess_contracts::check::is_database_id(id))
            .collect();
        ids.sort();
        ids
    }

    async fn info(&self, id: &str) -> Result<Option<DatabaseInfo>> {
        let bytes = std::fs::metadata(self.file(id)).map_or(0, |m| m.len())
            + std::fs::metadata(self.dir.join(format!("{id}.{}-wal", schema::EXTENSION)))
                .map_or(0, |m| m.len());
        let lane = self.reader(id)?;
        let id = id.to_string();
        lane.run(move |db| schema::info(db, &id, bytes)).await
    }

    fn new_target(
        &self,
        id: &str,
        name: String,
        source: DatabaseSource,
        attribution: Option<String>,
    ) -> import::Target {
        import::Target::New {
            partial: self.dir.join(format!("{id}.{}.partial", schema::EXTENSION)),
            file: self.file(id),
            name,
            source,
            attribution,
        }
    }

    async fn run_import(
        &self,
        target: import::Target,
        packing: PgnPacking,
        mut reporter: Reporter,
        open: impl FnOnce() -> Result<import::Source> + Send + 'static,
    ) -> Result<import::Count> {
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || {
            let result = open().and_then(|source| {
                import::run(source, packing, &target, &dir, TREE_ROWS, &mut reporter)
            });
            if let import::Target::New { file, .. } = &target
                && result.is_ok()
            {
                crate::store::restrict_database(file, reporter.host.as_ref(), "gamedb");
            }
            result
        })
        .await
        .map_err(|_| CoreError::new(kchess_contracts::said::THE_IMPORT_STOPPED_TRY_AGAIN))?
    }
}

fn open_references(
    files: Vec<(String, PathBuf)>,
    stopped: &Arc<AtomicBool>,
) -> Vec<(String, rusqlite::Connection)> {
    files
        .into_iter()
        .filter_map(|(id, file)| Some((id, open_stoppable(&file, stopped).ok()?)))
        .collect()
}

fn open_stoppable(file: &Path, stopped: &Arc<AtomicBool>) -> Result<rusqlite::Connection> {
    let mut db = schema::open_read(file)?;
    crate::store::sql::stop_when(&mut db, Arc::clone(stopped))?;
    Ok(db)
}

fn databases_changed(host: &dyn Host) {
    host.emit(CoreEvent::ProfileChanged(ProfileChange {
        areas: vec![ProfileArea::GameDb],
        origin: crate::connection::NOBODY,
    }));
}

fn cancelled() -> CoreError {
    CoreError::new(kchess_contracts::said::DOWNLOAD_CANCELLED)
}

fn failed(running: &Running, database: &str, error: &CoreError) -> GameDbProgress {
    let phase = if running.cancel.is_cancelled() {
        Phase::Cancelled
    } else {
        Phase::Failed
    };
    progress(
        phase,
        database,
        import::Count::default(),
        (phase == Phase::Failed).then(|| error.said.clone()),
    )
}

impl GameDbService {
    pub fn new(config: &Config, host: Arc<dyn Host>) -> GameDbService {
        GameDbService {
            inner: Arc::new(Inner {
                host,
                profile: config.data_dir.clone(),
                dir: config.data_dir.join("databases"),
                readers: Mutex::new(HashMap::new()),
                upgrades: upgrades::Upgrades::new(),
                running: Mutex::new(None),
                listed: Arc::default(),
                samples: Arc::default(),
                own: own::Own::new(),
                deleted: Mutex::new(HashMap::new()),
                #[cfg(test)]
                hold_imports: AtomicBool::new(false),
            }),
        }
    }

    #[cfg(test)]
    fn hold_imports(&self) {
        self.inner.hold_imports.store(true, Ordering::SeqCst);
    }

    pub fn keep_own(&self, database: Arc<Database>) {
        own::start(&self.inner, database, own::QUIET);
    }

    #[cfg(test)]
    fn keep_own_after(&self, database: Arc<Database>, quiet: Duration) {
        own::start(&self.inner, database, quiet);
    }

    #[cfg(test)]
    fn own_report(&self) -> tokio::sync::watch::Receiver<own::Report> {
        own::report(&self.inner)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub async fn settle_own(&self) -> own::Report {
        own::settle(&self.inner).await
    }

    pub fn stop(&self) {
        self.cancel();
        self.inner.upgrades.stop();
        own::stop(&self.inner);
    }

    pub async fn close(&self) {
        self.stop();
        own::close(&self.inner).await;
        self.inner.upgrades.close().await;
        let lanes: Vec<Arc<Lane>> = lock(&self.inner.readers).drain().map(|(_, l)| l).collect();
        for lane in lanes {
            lane.close().await;
        }
    }
}

#[cfg(test)]
struct Quiet;

#[cfg(test)]
impl import::Watch for Quiet {
    fn reading(&mut self, _: import::Count) {}
    fn indexing(&mut self, _: import::Count) {}
    fn cancelled(&self) -> bool {
        false
    }
}

#[cfg(test)]
pub(crate) fn write_database(data_dir: &Path, name: &str, pgn: &str) -> Result<String> {
    let source = tempfile::tempdir()
        .map_err(|e| CoreError::caused_by(kchess_contracts::said::NO_TEMPORARY_FOLDER, e))?;
    let path = source.path().join("games.pgn");
    std::fs::write(&path, pgn)
        .map_err(|e| CoreError::caused_by(kchess_contracts::said::COULD_NOT_WRITE_THE_GAMES, e))?;
    let dir = data_dir.join("databases");
    std::fs::create_dir_all(&dir)
        .map_err(|e| CoreError::caused_by(kchess_contracts::said::NO_DATABASES_FOLDER, e))?;
    let id = new_id(name);
    let file = dir.join(format!("{id}.{}", schema::EXTENSION));
    let target = import::Target::New {
        partial: dir.join(format!("{id}.{}.partial", schema::EXTENSION)),
        file,
        name: name.to_string(),
        source: DatabaseSource::Imported,
        attribution: None,
    };
    let source = import::Source::chosen(&path, data_dir)?;
    import::run(
        source,
        PgnPacking::Plain,
        &target,
        &dir,
        TREE_ROWS,
        &mut Quiet,
    )?;
    Ok(id)
}

#[cfg(test)]
mod tests;
