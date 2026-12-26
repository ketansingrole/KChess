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
pub mod puzzle_sets;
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
        "puzzles" | "puzzle_meta" | "puzzle_sets" | "puzzle_set_answers" | "runs" => Puzzles,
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
pub(crate) fn test_connection() -> Connection {
    let db = Connection::open_in_memory().expect("open");
    migrations::migrate(&db).expect("migrate");
    db
}

#[cfg(test)]
pub(crate) fn in_memory<T>(work: impl FnOnce(&StoreContext) -> T) -> T {
    let db = test_connection();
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
    fn a_kept_lichess_game_is_counted_for_no_account() {
        let (_dir, database) = database();
        let sizes = database
            .write(|ctx| {
                games::write_api_cache(ctx.db, "exportGame:abcdefgh", &json!("1. e4 *"))?;
                games::write_api_cache(ctx.db, "alice:profile", &json!({}))?;
                usage::accounts_storage(ctx)
            })
            .expect("the sizes");
        let stored: Vec<(&str, bool)> = sizes
            .iter()
            .map(|(name, kept)| (name, kept.cache_bytes > 0))
            .collect();
        assert_eq!(stored.len(), 2, "{stored:?}");
        assert!(stored.contains(&("", true)), "{stored:?}");
        assert!(stored.contains(&("alice", true)), "{stored:?}");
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

    #[test]
    fn every_table_says_where_it_shows() {
        let (_dir, database) = database();
        let tables: Vec<String> = database
            .read(|ctx| {
                let mut statement = ctx
                    .db
                    .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
                    .sql()?;
                let names = statement
                    .query_map([], |row| row.get::<_, String>(0))
                    .sql()?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .sql()?;
                Ok(names)
            })
            .expect("tables");
        assert!(tables.contains(&"usage".to_string()), "{tables:?}");
        for table in tables.iter().filter(|table| !table.starts_with("sqlite_")) {
            assert_ne!(super::shown_in(table), super::Shown::Unknown, "{table}");
        }
    }

    #[tokio::test]
    async fn a_write_no_call_made_is_announced_and_a_calls_is_not() {
        let dir = tempfile::tempdir().expect("profile");
        let host = crate::test_host::TestHost::new();
        let database = Arc::new(Database::new(
            Config::new(dir.path().to_path_buf()),
            host.clone(),
        ));
        let changes = || host.named("profile:changed");
        let usage = |account: &str| {
            vec![crate::store::usage::UsageRow {
                account: account.into(),
                kind: "api".into(),
                requests: 1,
                bytes_in: 1,
            }]
        };
        let rows = usage("alice");
        database
            .write_async(move |ctx| usage::flush_usage(ctx.db, &rows))
            .await
            .expect("flushed");
        assert_eq!(
            changes(),
            [serde_json::json!({"areas": ["usage"], "origin": crate::connection::NOBODY})]
        );
        let rows = usage("bob");
        let database_in_call = Arc::clone(&database);
        crate::connection::scope(3, async move {
            database_in_call
                .write_async(move |ctx| usage::flush_usage(ctx.db, &rows))
                .await
        })
        .await
        .expect("flushed in a call");
        assert_eq!(changes().len(), 1, "a call's write is the call's to report");

        database
            .read_async(usage::usage_report)
            .await
            .expect("read");
        assert_eq!(changes().len(), 1);
        database.close_async().await;
    }

    #[test]
    fn counting_downloads_does_not_measure_the_games() {
        let dir = tempfile::tempdir().expect("profile");
        let database = Database::new(
            Config::new(dir.path().to_path_buf()),
            crate::test_host::TestHost::quiet(),
        );
        let measured = |ctx: &StoreContext| Ok(ctx.cache.storage(ctx.db).is_some());
        database.read(usage::usage_report).expect("the counters");
        assert!(!database.read(measured).expect("read"));
        database.read(usage::accounts_storage).expect("the sizes");
        assert!(database.read(measured).expect("read"));
    }

    #[test]
    fn a_kept_read_lasts_until_a_table_it_came_from_changes() {
        type Change = fn(&StoreContext) -> Result<()>;
        let changes: [(&str, Change, (bool, bool)); 7] = [
            (
                "nothing",
                |ctx| games::load_app_data(ctx.db).map(drop),
                (true, true),
            ),
            (
                "the settings",
                |ctx| {
                    games::save_settings(ctx.db, &kchess_contracts::defaults::default_settings())
                        .map(drop)
                },
                (true, true),
            ),
            (
                "a view preference",
                |ctx| {
                    view_preferences::set(
                        ctx,
                        &kchess_contracts::types::ViewPreference::BoardSize(Some(1.)),
                    )
                },
                (true, true),
            ),
            (
                "an account",
                |ctx| games::add_account(ctx.db, "Alice", false).map(drop),
                (false, true),
            ),
            (
                "a session",
                |ctx| {
                    ctx.db
                        .execute(
                            "INSERT INTO documents (key, body, updatedAt) VALUES ('session:local', '{}', 1)",
                            [],
                        )
                        .sql()
                        .map(drop)
                },
                (true, false),
            ),
            (
                "a played game",
                |ctx| {
                    let game = json!({
                        "id": "one", "source": "board", "startedAt": 1, "updatedAt": 2,
                        "white": "A", "black": "B", "result": "1-0", "reason": "Checkmate",
                        "timeControl": "-", "finished": true,
                        "moves": ["e2e4", "e7e5", "d1h5", "b8c6", "f1c4", "g8f6", "h5f7"],
                        "setup": { "variant": "standard", "fen": kchess_domain::rules::INITIAL_FEN },
                    });
                    let game =
                        kchess_domain::library::decode_archived_game(&game).ok_or_else(|| {
                            kchess_contracts::error::CoreError::new(
                                kchess_contracts::said::Said::data("not a game"),
                            )
                        })?;
                    library::write_game(ctx.db, &game)
                },
                (true, false),
            ),
            (
                "a scratch table emptied",
                |ctx| {
                    ctx.db
                        .execute_batch(
                            "CREATE TEMP TABLE IF NOT EXISTS scratch (x);
                             INSERT INTO scratch VALUES (1);
                             DELETE FROM scratch;",
                        )
                        .sql()
                },
                (true, true),
            ),
        ];
        let (_dir, database) = database();
        for (change, write, expected) in changes {
            database
                .read(|ctx| {
                    ctx.cache.remember_count(ctx.db, "all".into(), 3);
                    library::cached_library(ctx, 0.0).map(drop)
                })
                .expect("read");
            database.write(write).expect(change);
            let kept = database
                .read(|ctx| {
                    Ok((
                        ctx.cache.count(ctx.db, "all").is_some(),
                        ctx.cache.library(ctx.db).is_some(),
                    ))
                })
                .expect("read");
            assert_eq!(kept, expected, "after a change to {change}");
        }
    }

    #[test]
    fn an_insights_report_lasts_until_its_games_reviews_or_period_change() {
        let (_dir, database) = database();
        let report = InsightsReport {
            variants: vec![kchess_domain::variant::Variant::Chess960],
            ..InsightsReport::default()
        };
        let keep = || {
            database
                .read(|ctx| {
                    let stamp = ctx.cache.insights_stamp(ctx.db);
                    ctx.cache
                        .remember_insights(stamp, "alice".into(), None, 100.0, 200.0, &report);
                    Ok(())
                })
                .expect("keep")
        };
        let kept = |key: &str, now: f64| {
            database
                .read(|ctx| Ok(ctx.cache.insights(ctx.db, key, now)))
                .expect("read")
        };
        keep();
        assert_eq!(kept("alice", 150.0), Some(report.clone()));
        assert_eq!(kept("bob", 150.0), None, "another filter");
        assert_eq!(
            kept("alice", 200.0),
            None,
            "its oldest game left the period"
        );
        assert_eq!(kept("alice", 50.0), None, "the clock went back");
        database
            .write(|ctx| {
                games::save_settings(ctx.db, &kchess_contracts::defaults::default_settings())
                    .map(drop)
            })
            .expect("settings");
        assert_eq!(
            kept("alice", 150.0),
            Some(report.clone()),
            "a setting keeps it"
        );
        type Change = fn(&StoreContext) -> Result<()>;
        let changes: [(&str, Change); 2] = [
            ("a review", |ctx| {
                ctx.db
                    .execute(
                        "INSERT INTO reviews (key, source, complete, depth, data, summary,
                           updatedAt) VALUES ('r', 'local', 1, 18, '{}', '{}', 1)",
                        [],
                    )
                    .sql()
                    .map(drop)
            }),
            ("a game", |ctx| {
                games::add_account(ctx.db, "Alice", false)?;
                ctx.db
                    .execute(
                        "INSERT INTO games (account, id, createdAt, lastMoveAt, rated, speed, perf,
                           status, color, opponent, moves)
                         VALUES ('Alice', 'g', 1, 1, 1, 'blitz', 'blitz', 'mate', 'white', 'X', '')",
                        [],
                    )
                    .sql()
                    .map(drop)
            }),
        ];
        for (change, write) in changes {
            keep();
            database.write(write).expect(change);
            assert_eq!(kept("alice", 150.0), None, "after {change}");
        }
    }
}
