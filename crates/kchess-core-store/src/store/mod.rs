pub mod ai;
pub mod chesscom;
pub(crate) mod decode;
pub(crate) mod documents;
pub mod engine_provider;
pub mod games;
pub mod import;
pub mod insights;
pub(crate) mod json_codec;
pub mod library;
pub mod library_import;
pub mod lookups;
pub mod migrations;
pub mod notifications;
pub mod own_games;
pub mod reviews;
pub mod runs;
pub mod sql;
pub mod studies;
#[doc(hidden)]
pub mod usage;
pub mod view_preferences;
pub mod voice_log;

use kchess_contracts::types::Library;
use rusqlite::Connection;
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use shakmaty::Chess;
use shakmaty_syzygy::Tablebase;

use crate::host::{Config, Host};
use crate::tasks::lock;
use kchess_contracts::error::Result;
use kchess_contracts::types::{GameLibraryOverview, InsightsReport};
use sql::{Lane, LaneMessages, Sql as _};

#[derive(Default)]
pub struct StoreCache {
    changes: Arc<Changes>,
    games: Mutex<Option<(Stamp, GameTotals)>>,
    library: Mutex<Option<(Stamp, Arc<Library>)>>,
    insights: Mutex<Vec<KeptInsights>>,
}

struct KeptInsights {
    stamp: Stamp,
    key: String,
    _tablebases_address_held: Option<Weak<Tablebase<Chess>>>,
    made_at: f64,
    until: f64,
    report: InsightsReport,
}

#[derive(Clone, Copy)]
pub struct InsightsStamp(Stamp);

const INSIGHTS_KEPT: usize = 16;

#[derive(Default)]
struct GameTotals {
    counts: HashMap<String, i64>,
    overview: Option<GameLibraryOverview>,
    storage: Option<Vec<(String, i64, i64)>>,
}

#[derive(Clone, Copy)]
enum Area {
    Games,
    Library,
    Insights,
}

#[derive(Default)]
struct Changes {
    connections_watched: AtomicU64,
    told: AtomicU64,
    games: AtomicU64,
    library: AtomicU64,
    reviews: AtomicU64,
    documents_written_unsettled: Mutex<Vec<i64>>,
    tables_touched: Mutex<std::collections::BTreeSet<String>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    connection: u64,
    area_changes: u64,
    untold_changes: u64,
}

const DOCUMENTS_KEPT: usize = 64;

impl Changes {
    fn told(&self, action: rusqlite::hooks::Action, table: &str, rowid: i64) {
        self.told.fetch_add(1, Ordering::Relaxed);
        {
            let mut touched = lock(&self.tables_touched);
            if !touched.contains(table) {
                touched.insert(table.to_string());
            }
        }
        match table {
            "games" | "accounts" => {
                self.games.fetch_add(1, Ordering::Relaxed);
            }
            "documents" if action != rusqlite::hooks::Action::SQLITE_DELETE => {
                let mut documents = lock(&self.documents_written_unsettled);
                if documents.len() < DOCUMENTS_KEPT {
                    documents.push(rowid);
                } else {
                    self.library.fetch_add(1, Ordering::Relaxed);
                }
            }
            "documents" | "archived_games" | "studies" | "study_chapters" => {
                self.library.fetch_add(1, Ordering::Relaxed);
            }
            "reviews" | "game_reviews" => {
                self.reviews.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
    }

    fn stamp(&self, db: &Connection, area: Area) -> Stamp {
        let area_changes = match area {
            Area::Games => self.games.load(Ordering::Relaxed),
            Area::Library => {
                self.settle_documents(db);
                self.library.load(Ordering::Relaxed)
            }
            Area::Insights => self
                .games
                .load(Ordering::Relaxed)
                .wrapping_add(self.reviews.load(Ordering::Relaxed)),
        };
        let untold_changes = db
            .total_changes()
            .wrapping_sub(self.told.load(Ordering::Relaxed));
        Stamp {
            connection: self.connections_watched.load(Ordering::Relaxed),
            area_changes,
            untold_changes,
        }
    }

    fn settle_documents(&self, db: &Connection) {
        let written = std::mem::take(&mut *lock(&self.documents_written_unsettled));
        let library = written.iter().any(|rowid| {
            db.query_row(
                "SELECT key = ?2 FROM documents WHERE rowid = ?1",
                rusqlite::params![rowid, view_preferences::VIEW_PREFERENCES],
                |row| row.get::<_, bool>(0),
            ) != Ok(true)
        });
        if library {
            self.library.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl StoreCache {
    pub(crate) fn watch(&self, db: &mut Connection) -> Result<()> {
        self.changes
            .connections_watched
            .fetch_add(1, Ordering::Relaxed);
        let changes = Arc::clone(&self.changes);
        db.update_hook(Some(move |action, _: &str, table: &str, rowid| {
            changes.told(action, table, rowid);
        }))
        .sql()?;
        let mut dropping = None::<String>;
        db.authorizer(Some(move |context: rusqlite::hooks::AuthContext<'_>| {
            use rusqlite::hooks::{AuthAction, Authorization};
            match context.action {
                AuthAction::DropTable { table_name }
                | AuthAction::DropTempTable { table_name }
                | AuthAction::DropView {
                    view_name: table_name,
                }
                | AuthAction::DropTempView {
                    view_name: table_name,
                } => {
                    dropping = Some(table_name.to_string());
                    Authorization::Allow
                }
                AuthAction::Delete { table_name }
                    if dropping.as_deref() == Some(table_name)
                        || table_name.starts_with("sqlite_") =>
                {
                    dropping = None;
                    Authorization::Allow
                }
                AuthAction::Delete { .. } => Authorization::Ignore,
                _ => Authorization::Allow,
            }
        }))
        .sql()
    }

    fn games<T>(&self, db: &Connection, work: impl FnOnce(&mut GameTotals) -> T) -> T {
        let stamp = self.changes.stamp(db, Area::Games);
        let mut games = lock(&self.games);
        let kept = games.get_or_insert_with(|| (stamp, GameTotals::default()));
        if kept.0 != stamp {
            *kept = (stamp, GameTotals::default());
        }
        work(&mut kept.1)
    }

    pub(crate) fn count(&self, db: &Connection, key: &str) -> Option<i64> {
        self.games(db, |games| games.counts.get(key).copied())
    }

    pub(crate) fn remember_count(&self, db: &Connection, key: String, total: i64) {
        self.games(db, |games| {
            if games.counts.len() >= 128 {
                games.counts.clear();
            }
            games.counts.insert(key, total);
        });
    }

    pub(crate) fn overview(&self, db: &Connection) -> Option<GameLibraryOverview> {
        self.games(db, |games| games.overview.clone())
    }

    pub(crate) fn remember_overview(&self, db: &Connection, overview: &GameLibraryOverview) {
        self.games(db, |games| games.overview = Some(overview.clone()));
    }

    pub(crate) fn storage(&self, db: &Connection) -> Option<Vec<(String, i64, i64)>> {
        self.games(db, |games| games.storage.clone())
    }

    pub(crate) fn remember_storage(&self, db: &Connection, rows: &[(String, i64, i64)]) {
        self.games(db, |games| games.storage = Some(rows.to_vec()));
    }

    pub(crate) fn library(&self, db: &Connection) -> Option<Arc<Library>> {
        let stamp = self.changes.stamp(db, Area::Library);
        let library = lock(&self.library);
        let (read_at, snapshot) = library.as_ref()?;
        (*read_at == stamp).then(|| Arc::clone(snapshot))
    }

    pub(crate) fn remember_library(&self, db: &Connection, snapshot: Arc<Library>) {
        let stamp = self.changes.stamp(db, Area::Library);
        *lock(&self.library) = Some((stamp, snapshot));
    }

    pub fn insights(&self, db: &Connection, key: &str, now: f64) -> Option<InsightsReport> {
        let stamp = self.changes.stamp(db, Area::Insights);
        let mut kept = lock(&self.insights);
        kept.retain(|report| report.stamp == stamp);
        kept.iter()
            .find(|report| report.key == key && report.made_at <= now && now < report.until)
            .map(|report| report.report.clone())
    }

    pub fn insights_stamp(&self, db: &Connection) -> InsightsStamp {
        InsightsStamp(self.changes.stamp(db, Area::Insights))
    }

    pub fn remember_insights(
        &self,
        stamp: InsightsStamp,
        key: String,
        tables: Option<&Arc<Tablebase<Chess>>>,
        now: f64,
        until: f64,
        report: &InsightsReport,
    ) {
        let InsightsStamp(stamp) = stamp;
        let mut kept = lock(&self.insights);
        kept.retain(|report| report.key != key);
        if kept.len() >= INSIGHTS_KEPT {
            kept.remove(0);
        }
        kept.push(KeptInsights {
            stamp,
            key,
            _tablebases_address_held: tables.map(Arc::downgrade),
            made_at: now,
            until,
            report: report.clone(),
        });
    }

    pub(crate) fn clear(&self) {
        *lock(&self.library) = None;
        *lock(&self.games) = None;
        lock(&self.insights).clear();
    }
}

pub struct Database {
    lane: Arc<Lane>,
    host: Arc<dyn Host>,
    config: Config,
    cache: Arc<StoreCache>,
    own_games: tokio::sync::watch::Sender<u64>,
}

#[derive(Clone, Copy)]
enum Access {
    Read,
    Write { announce: bool },
}

impl Access {
    fn write() -> Access {
        Access::Write {
            announce: crate::connection::current().is_none(),
        }
    }
}

pub(crate) fn shown_in(table: &str) -> Shown {
    use kchess_contracts::types::ProfileArea::*;
    Shown::In(match table {
        "accounts" | "tokens" | "chesscom_accounts" | "dismissed_friends" => Accounts,
        "games" | "chesscom_archives" | "reviews" | "game_reviews" => LichessGames,
        "archived_games" => PlayedGames,
        "studies" | "study_chapters" => Studies,
        "puzzles" | "puzzle_meta" | "runs" => Puzzles,
        "settings" => DesktopSettings,
        "usage" => Usage,
        "voice_log" => VoiceHistory,
        "documents" => return Shown::ByWriter,
        "api_cache"
        | "position_lookups"
        | "pending_game_sync"
        | "lichess_review_checks"
        | "legacy_import"
        | "legacy_logins" => return Shown::Nowhere,
        _ => return Shown::Unknown,
    })
}

#[derive(Debug, PartialEq)]
pub(crate) enum Shown {
    In(kchess_contracts::types::ProfileArea),
    ByWriter,
    Nowhere,
    Unknown,
}

impl Database {
    pub fn legacy_database(&self) -> Option<&std::path::Path> {
        self.config.legacy_database_path.as_deref()
    }

    pub fn new(config: Config, host: Arc<dyn Host>) -> Database {
        let cache = Arc::new(StoreCache::default());
        let path = config.data_dir.join("kchess.db");
        let opened = Arc::clone(&cache);
        let lane = Lane::new(
            "db",
            LaneMessages {
                closed: kchess_contracts::said::THE_DATABASE_IS_CLOSED,
                stopped: kchess_contracts::said::DATABASE_WORKER_FAILED,
            },
            Arc::clone(&host),
            move |host| {
                let mut db = open(&path, host)?;
                opened.clear();
                opened.watch(&mut db)?;
                Ok(db)
            },
        );
        Database {
            lane: Arc::new(lane),
            host,
            config,
            cache,
            own_games: tokio::sync::watch::channel(0).0,
        }
    }

    pub fn own_games_changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.own_games.subscribe()
    }

    pub fn host(&self) -> &dyn Host {
        self.host.as_ref()
    }

    pub fn read<T>(&self, work: impl FnOnce(&StoreContext) -> Result<T>) -> Result<T> {
        self.here(Access::Read, work)
    }

    pub fn write<T>(&self, work: impl FnOnce(&StoreContext) -> Result<T>) -> Result<T> {
        self.here(Access::write(), work)
    }

    #[track_caller]
    pub fn read_async<T, F>(
        self: &Arc<Self>,
        work: F,
    ) -> impl Future<Output = Result<T>> + use<T, F>
    where
        T: Send + 'static,
        F: FnOnce(&StoreContext) -> Result<T> + Send + 'static,
    {
        self.admitted(Access::Read, move || Ok(work))
    }

    #[track_caller]
    pub fn write_async<T, F>(
        self: &Arc<Self>,
        work: F,
    ) -> impl Future<Output = Result<T>> + use<T, F>
    where
        T: Send + 'static,
        F: FnOnce(&StoreContext) -> Result<T> + Send + 'static,
    {
        self.admitted(Access::write(), move || Ok(work))
    }

    #[track_caller]
    pub fn write_admitted<T, W, P>(
        self: &Arc<Self>,
        prepare: P,
    ) -> impl Future<Output = Result<T>> + use<T, W, P>
    where
        T: Send + 'static,
        W: FnOnce(&StoreContext) -> Result<T> + Send + 'static,
        P: FnOnce() -> Result<W>,
    {
        self.admitted(Access::write(), prepare)
    }

    #[track_caller]
    fn admitted<T, W, P>(
        self: &Arc<Self>,
        access: Access,
        prepare: P,
    ) -> impl Future<Output = Result<T>> + use<T, W, P>
    where
        T: Send + 'static,
        W: FnOnce(&StoreContext) -> Result<T> + Send + 'static,
        P: FnOnce() -> Result<W>,
    {
        let database = Arc::clone(self);
        self.lane.run_admitted(move || {
            let work = prepare()?;
            Ok(move |db: &Connection| database.with_context(access, db, work))
        })
    }

    fn here<T>(&self, access: Access, work: impl FnOnce(&StoreContext) -> Result<T>) -> Result<T> {
        self.lane.run_here(|db| self.with_context(access, db, work))
    }

    fn with_context<T>(
        &self,
        access: Access,
        db: &Connection,
        work: impl FnOnce(&StoreContext) -> Result<T>,
    ) -> Result<T> {
        let ctx = StoreContext {
            db,
            host: self.host.as_ref(),
            config: &self.config,
            cache: &self.cache,
        };
        if matches!(access, Access::Write { .. }) {
            lock(&self.cache.changes.tables_touched).clear();
        }
        let result = work(&ctx);
        if let Access::Write { announce } = access {
            let touched = std::mem::take(&mut *lock(&self.cache.changes.tables_touched));
            if announce {
                self.announce(&touched);
            }
            match own_games::take_changes(db) {
                Ok(true) => self.own_games.send_modify(|count| *count += 1),
                Ok(false) => {}
                Err(cause) => self.host.log(
                    crate::host::Level::Warn,
                    "db",
                    &format!("Changes to your games not counted: {}", cause.message),
                ),
            }
        }
        result
    }

    fn announce(&self, touched: &std::collections::BTreeSet<String>) {
        let mut areas = Vec::new();
        for table in touched {
            match shown_in(table) {
                Shown::In(area) if !areas.contains(&area) => areas.push(area),
                Shown::Unknown => self.host.log(
                    crate::host::Level::Warn,
                    "db",
                    &format!("A write to {table}, which shows nowhere known, was not announced"),
                ),
                _ => {}
            }
        }
        if !areas.is_empty() {
            self.host
                .emit(kchess_contracts::events::CoreEvent::ProfileChanged(
                    kchess_contracts::types::ProfileChange {
                        areas,
                        origin: crate::connection::NOBODY,
                    },
                ));
        }
    }

    pub fn cache(&self) -> &StoreCache {
        &self.cache
    }

    pub async fn hold_execution(&self) -> Result<tokio::sync::OwnedSemaphorePermit> {
        self.lane.hold().await
    }

    pub async fn close_async(&self) {
        self.lane.close().await;
        self.cache.clear();
    }

    pub fn close(&self) {
        self.cache.clear();
        self.lane.release();
    }
}

pub struct StoreContext<'a> {
    pub db: &'a Connection,
    pub host: &'a dyn Host,
    pub config: &'a Config,
    pub cache: &'a StoreCache,
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    reason = "tests only: a database in memory that fails to open fails the test"
)]
pub(crate) fn in_memory<T>(work: impl FnOnce(&StoreContext) -> T) -> T {
    let db = Connection::open_in_memory().expect("open");
    migrations::migrate(&db).expect("migrate");
    let config = Config::new(std::path::PathBuf::new());
    let cache = StoreCache::default();
    work(&StoreContext {
        db: &db,
        host: &crate::test_host::QUIET,
        config: &config,
        cache: &cache,
    })
}

pub fn open(path: &Path, host: &dyn Host) -> Result<Connection> {
    let db = Connection::open(path).map_err(|e| {
        kchess_contracts::error::CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_OPEN_THE_DATABASE,
            e,
        )
    })?;
    db.execute_batch(
        "PRAGMA busy_timeout = 5000;
         PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -20000;",
    )
    .sql()?;
    migrations::migrate(&db)?;
    own_games::watch(&db)?;
    restrict_database(path, host, "db");
    Ok(db)
}

#[cfg(unix)]
pub fn restrict_database(path: &Path, host: &dyn Host, tag: &str) {
    use crate::host::Level;
    use std::os::unix::fs::PermissionsExt;
    let mut files = vec![path.to_path_buf()];
    for suffix in ["-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        files.push(name.into());
    }
    for (index, file) in files.iter().enumerate() {
        match std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600)) {
            Err(cause) if index == 0 || cause.kind() != std::io::ErrorKind::NotFound => {
                host.log(Level::Debug, tag, &format!("chmod failed: {cause}"));
            }
            _ => {}
        }
    }
}

#[cfg(not(unix))]
pub fn restrict_database(_path: &Path, _host: &dyn Host, _tag: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    fn database() -> (tempfile::TempDir, Arc<Database>) {
        let dir = tempfile::tempdir().expect("profile");
        let database = Arc::new(Database::new(
            Config::new(dir.path().to_path_buf()),
            crate::test_host::TestHost::quiet(),
        ));
        (dir, database)
    }

    fn played_games(database: &Database) -> usize {
        database
            .read(|ctx| library::cached_library(ctx, 0.0))
            .expect("library")
            .games
            .len()
    }

    #[test]
    fn a_reopened_connection_reads_the_library_afresh() {
        let (dir, database) = database();
        assert_eq!(played_games(&database), 0);
        database.lane.release();
        let other = Database::new(
            Config::new(dir.path().to_path_buf()),
            crate::test_host::TestHost::quiet(),
        );
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let game = json!({
            "id": "g", "source": "board", "startedAt": 1, "updatedAt": 2, "white": "A",
            "black": "B", "result": "*", "reason": "-", "timeControl": "-",
            "finished": false, "setup": { "variant": "standard", "fen": start },
            "moves": ["e2e4"],
        });
        other
            .write(|ctx| {
                library::write_game(
                    ctx.db,
                    &kchess_domain::library::decode_archived_game(&game).expect("a played game"),
                )
            })
            .expect("save");
        other.close();
        assert_eq!(played_games(&database), 1);
    }

    #[test]
    fn an_emptied_table_after_a_failed_statement_drops_what_it_kept() {
        let (_dir, database) = database();
        database
            .write(|ctx| {
                let command = kchess_contracts::types::StudyCommandFields::Save {
                    name: "Study".into(),
                    pgn: "1. e4 *".into(),
                    id: None,
                    chapter_id: None,
                };
                library::run_study_command(ctx.db, command, 0.0, false, None).map(drop)
            })
            .expect("study");
        let studies = |database: &Database| {
            database
                .read(|ctx| library::cached_library(ctx, 0.0).map(|library| library.studies.len()))
                .expect("read")
        };
        assert_eq!(studies(&database), 1);
        database
            .write(|ctx| {
                ctx.db
                    .execute_batch(
                        "CREATE TEMP TABLE once (x UNIQUE); INSERT INTO once VALUES (1);",
                    )
                    .sql()?;
                let refused = ctx.db.execute("INSERT INTO once VALUES (2), (1)", []);
                assert!(refused.is_err(), "the second row is refused");
                ctx.db.execute_batch("DELETE FROM studies").sql()
            })
            .expect("write");
        assert_eq!(studies(&database), 0);
        let left: i64 = database
            .write(|ctx| {
                ctx.db
                    .execute_batch(
                        "CREATE TABLE gone (x); CREATE INDEX gone_x ON gone (x);
                         DROP INDEX gone_x; DROP TABLE gone;",
                    )
                    .sql()?;
                ctx.db
                    .query_row(
                        "SELECT COUNT(*) FROM sqlite_schema WHERE name IN ('gone', 'gone_x')",
                        [],
                        |row| row.get(0),
                    )
                    .sql()
            })
            .expect("drop");
        assert_eq!(left, 0);
    }
}
