use std::future::Future;
use std::panic::Location;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::time::Instant;

use rusqlite::Connection;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::task::TaskTracker;

use crate::host::{Host, Level};
use kchess_contracts::error::{CoreError, Result};

pub trait Sql<T> {
    fn sql(self) -> Result<T>;
}

impl<T> Sql<T> for rusqlite::Result<T> {
    fn sql(self) -> Result<T> {
        self.map_err(failure)
    }
}

pub(crate) fn failure(cause: rusqlite::Error) -> CoreError {
    use rusqlite::ErrorCode;
    let message = match cause.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => {
            kchess_contracts::said::KCHESSS_DATA_IS_IN_USE_TRY_AGAIN
        }
        Some(ErrorCode::DiskFull) => kchess_contracts::said::THE_DISK_IS_FULL_SO_KCHESS_COULD,
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => {
            kchess_contracts::said::KCHESSS_DATA_FILE_IS_DAMAGED
        }
        Some(
            ErrorCode::ReadOnly
            | ErrorCode::CannotOpen
            | ErrorCode::PermissionDenied
            | ErrorCode::SystemIoFailure,
        ) => kchess_contracts::said::KCHESS_COULD_NOT_READ_OR_WRITE_ITS,
        _ => kchess_contracts::said::KCHESS_COULD_NOT_READ_OR_SAVE_ITS,
    };
    CoreError::caused_by(message, cause)
}

pub(crate) fn number(value: Option<&serde_json::Value>) -> rusqlite::types::Value {
    use rusqlite::types::Value as Sql;
    match value.and_then(serde_json::Value::as_f64) {
        Some(n) if n.fract() == 0.0 && n.abs() < 9.0e15 => Sql::Integer(n as i64),
        Some(n) => Sql::Real(n),
        None => Sql::Null,
    }
}

pub fn transaction<T>(db: &Connection, work: impl FnOnce() -> Result<T>) -> Result<T> {
    db.execute_batch("BEGIN IMMEDIATE").sql()?;
    work()
        .and_then(|value| db.execute_batch("COMMIT").sql().map(|()| value))
        .map_err(|error| rolled_back(db, error))
}

fn rolled_back(db: &Connection, error: CoreError) -> CoreError {
    match db.execute_batch("ROLLBACK") {
        Ok(()) => error,
        Err(rollback) => error.with_rollback_failure(rollback),
    }
}

pub struct Batches<'db> {
    db: &'db Connection,
    per_commit: u64,
    written: u64,
    open: bool,
}

impl Batches<'_> {
    pub fn write<T>(&mut self, write: impl FnOnce() -> Result<T>) -> Result<T> {
        if !self.open {
            self.db.execute_batch("BEGIN").sql()?;
            self.open = true;
        }
        let value = write()?;
        self.written += 1;
        if self.written.is_multiple_of(self.per_commit) {
            self.commit()?;
        }
        Ok(value)
    }

    fn commit(&mut self) -> Result<()> {
        if self.open {
            self.db.execute_batch("COMMIT").sql()?;
            self.open = false;
        }
        Ok(())
    }
}

pub fn batched<T>(
    db: &Connection,
    per_commit: u64,
    work: impl FnOnce(&mut Batches<'_>) -> Result<T>,
) -> Result<T> {
    let mut batches = Batches {
        db,
        per_commit: per_commit.max(1),
        written: 0,
        open: false,
    };
    work(&mut batches)
        .and_then(|value| batches.commit().map(|()| value))
        .map_err(|error| {
            if batches.open {
                rolled_back(db, error)
            } else {
                error
            }
        })
}

pub fn schema_version(db: &Connection) -> Result<usize> {
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .sql()?;
    Ok(usize::try_from(version).unwrap_or(0))
}

pub fn migrate(
    db: &Connection,
    migrations: &[&str],
    newer: &kchess_contracts::said::Said,
) -> Result<()> {
    let applied = || match schema_version(db)? {
        version if version > migrations.len() => Err(CoreError::new(newer.clone())),
        version => Ok(version),
    };
    for (index, sql) in migrations.iter().enumerate().skip(applied()?) {
        transaction(db, || {
            if applied()? > index {
                return Ok(());
            }
            db.execute_batch(sql).sql()?;
            db.execute_batch(&format!("PRAGMA user_version = {}", index + 1))
                .sql()
        })?;
    }
    Ok(())
}

const SLOW_CALL: Duration = Duration::from_millis(500);

const STEPS_BETWEEN_LOOKS: std::ffi::c_int = 1000;

pub fn stop_when(db: &mut Connection, stopped: Arc<AtomicBool>) -> Result<()> {
    db.progress_handler(
        STEPS_BETWEEN_LOOKS,
        Some(move || stopped.load(Ordering::Relaxed)),
    )
    .sql()
}

const STOPPED: kchess_contracts::said::Said = kchess_contracts::said::THE_READ_STOPPED;

type Watched = Arc<Mutex<Option<Arc<AtomicBool>>>>;

type Opener = Box<dyn Fn(&dyn Host) -> Result<Connection> + Send + Sync>;

pub struct LaneMessages {
    pub closed: kchess_contracts::said::Said,
    pub stopped: kchess_contracts::said::Said,
}

pub(crate) const WAL_KEPT: i64 = 4 * 1024 * 1024;

fn release_without_checkpoint(db: &Connection) -> Result<()> {
    db.set_db_config(
        rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,
        true,
    )
    .sql()?;
    db.pragma_update(None, "journal_size_limit", WAL_KEPT).sql()
}

pub struct Lane {
    scope: &'static str,
    messages: LaneMessages,
    host: Arc<dyn Host>,
    open: Opener,
    connection: Mutex<Option<Connection>>,
    execution: Arc<Semaphore>,
    work: TaskTracker,
    closed: AtomicBool,
    slow_call: Duration,
    watched: Watched,
}

impl Lane {
    pub fn new(
        scope: &'static str,
        messages: LaneMessages,
        host: Arc<dyn Host>,
        open: impl Fn(&dyn Host) -> Result<Connection> + Send + Sync + 'static,
    ) -> Lane {
        Lane {
            scope,
            messages,
            host,
            open: Box::new(open),
            connection: Mutex::new(None),
            execution: Arc::new(Semaphore::new(1)),
            work: TaskTracker::new(),
            closed: AtomicBool::new(false),
            slow_call: SLOW_CALL,
            watched: Watched::default(),
        }
    }

    pub(crate) fn run_here<T>(&self, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut db = usable_connection(&self.connection, self.host.as_ref(), self.scope);
        if self.closed.load(Ordering::SeqCst) {
            return Err(CoreError::new(self.messages.closed.clone()));
        }
        if db.is_none() {
            let mut connection = (self.open)(self.host.as_ref())?;
            release_without_checkpoint(&connection)?;
            let watched = Arc::clone(&self.watched);
            connection
                .progress_handler(
                    STEPS_BETWEEN_LOOKS,
                    Some(move || {
                        watched.try_lock().is_ok_and(|stop| {
                            stop.as_ref()
                                .is_some_and(|stop| stop.load(Ordering::Relaxed))
                        })
                    }),
                )
                .sql()?;
            if self.closed.load(Ordering::SeqCst) {
                return Err(CoreError::new(self.messages.closed.clone()));
            }
            *db = Some(connection);
        }
        match db.as_ref() {
            Some(connection) => work(connection),
            None => Err(CoreError::new(self.messages.stopped.clone())),
        }
    }

    #[track_caller]
    pub fn run_stoppable<T, F>(
        self: &Arc<Self>,
        stopped: Arc<AtomicBool>,
        work: F,
    ) -> impl Future<Output = Result<T>> + use<T, F>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> Result<T> + Send + 'static,
    {
        let watched = Arc::clone(&self.watched);
        self.run_admitted(move || {
            Ok(move |db: &Connection| {
                if stopped.load(Ordering::Relaxed) {
                    return Err(CoreError::aborted(STOPPED));
                }
                let _watching = Watching::start(&watched, Arc::clone(&stopped));
                let result = work(db);
                match result {
                    Err(_) if stopped.load(Ordering::Relaxed) => Err(CoreError::aborted(STOPPED)),
                    result => result,
                }
            })
        })
    }

    #[track_caller]
    pub fn run<T, F>(self: &Arc<Self>, work: F) -> impl Future<Output = Result<T>> + use<T, F>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> Result<T> + Send + 'static,
    {
        self.run_admitted(move || Ok(work))
    }

    #[track_caller]
    pub(crate) fn run_admitted<T, W, P>(
        self: &Arc<Self>,
        prepare: P,
    ) -> impl Future<Output = Result<T>> + use<T, W, P>
    where
        T: Send + 'static,
        W: FnOnce(&Connection) -> Result<T> + Send + 'static,
        P: FnOnce() -> Result<W>,
    {
        let caller = Location::caller();
        let lane = Arc::clone(self);
        async move {
            let permit = lane.hold().await?;
            let tracked = lane.work.token();
            let work = prepare()?;
            let started = Instant::now();
            let worker = Arc::clone(&lane);
            let (answer, answered) = tokio::sync::oneshot::channel();
            let job: Box<dyn FnOnce() + Send> = Box::new(move || {
                let (_permit, _tracked) = (permit, tracked);
                let _ = answer.send(worker.run_here(work));
            });
            let stopped = || CoreError::new(lane.messages.stopped.clone());
            tokio::task::spawn_blocking(job)
                .await
                .map_err(|_| stopped())?;
            let result = answered.await.map_err(|_| stopped())?;
            let elapsed = started.elapsed();
            if elapsed > lane.slow_call {
                lane.host.log(
                    Level::Warn,
                    lane.scope,
                    &format!(
                        "Slow storage call: caller={}:{} durationMs={}",
                        caller.file(),
                        caller.line(),
                        elapsed.as_millis()
                    ),
                );
            }
            result
        }
    }

    pub(crate) async fn hold(&self) -> Result<OwnedSemaphorePermit> {
        Arc::clone(&self.execution)
            .acquire_owned()
            .await
            .map_err(|_| CoreError::new(self.messages.closed.clone()))
    }

    pub async fn close(self: &Arc<Self>) {
        self.closed.store(true, Ordering::SeqCst);
        self.execution.close();
        self.work.close();
        self.work.wait().await;
        let lane = Arc::clone(self);
        if let Err(cause) = tokio::task::spawn_blocking(move || lane.release()).await {
            self.host.log(
                Level::Warn,
                self.scope,
                &format!("Database close failed: {cause}"),
            );
        }
    }

    pub(crate) fn release(&self) {
        usable_connection(&self.connection, self.host.as_ref(), self.scope).take();
    }
}

struct Watching<'a>(&'a Watched);

impl<'a> Watching<'a> {
    fn start(watched: &'a Watched, stopped: Arc<AtomicBool>) -> Self {
        *lock_watched(watched) = Some(stopped);
        Watching(watched)
    }
}

impl Drop for Watching<'_> {
    fn drop(&mut self) {
        *lock_watched(self.0) = None;
    }
}

fn lock_watched(watched: &Watched) -> MutexGuard<'_, Option<Arc<AtomicBool>>> {
    crate::tasks::lock(watched)
}

fn usable_connection<'a>(
    slot: &'a Mutex<Option<Connection>>,
    host: &dyn Host,
    scope: &str,
) -> MutexGuard<'a, Option<Connection>> {
    let mut db = match slot.lock() {
        Ok(db) => db,
        Err(poisoned) => {
            slot.clear_poison();
            let mut db = poisoned.into_inner();
            if db.take().is_some() {
                host.log(
                    Level::Warn,
                    scope,
                    "A storage call failed while it held the database; it is opened again.",
                );
            }
            db
        }
    };
    if db
        .as_ref()
        .is_some_and(|connection| !connection.is_autocommit())
    {
        host.log(
            Level::Warn,
            scope,
            "The database was left inside a transaction; it is opened again.",
        );
        db.take();
    }
    db
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlites_failures_are_told_in_plain_words_with_sqlites_kept_for_the_log() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("data.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE games (id TEXT PRIMARY KEY)")
            .unwrap();

        let missing = db.execute("DELETE FROM moves", []).sql().unwrap_err();
        assert_eq!(missing.message, "KChess could not read or save its data.");
        assert!(
            missing
                .detail
                .as_deref()
                .unwrap()
                .contains("no such table: moves")
        );

        db.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let other = Connection::open(&path).unwrap();
        other.busy_timeout(Duration::ZERO).unwrap();
        let busy = other
            .execute("INSERT INTO games VALUES ('a')", [])
            .sql()
            .unwrap_err();
        assert_eq!(
            busy.message,
            "KChess's data is in use. Try again in a moment."
        );
        assert!(busy.detail.is_some());
        db.execute_batch("COMMIT").unwrap();

        let text = folder.path().join("notes.db");
        std::fs::write(&text, b"these are not the tables you are looking for").unwrap();
        let damaged = Connection::open(&text)
            .and_then(|db| db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(())))
            .sql()
            .unwrap_err();
        assert_eq!(damaged.message, "KChess's data file is damaged.");

        let read_only =
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let refused = read_only
            .execute("INSERT INTO games VALUES ('b')", [])
            .sql()
            .unwrap_err();
        assert_eq!(
            refused.message,
            "KChess could not read or write its data file."
        );
        for error in [&missing, &busy, &damaged, &refused] {
            assert!(!error.aborted);
            assert_eq!(error.kind, None);
        }
    }

    thread_local! {
        static UPGRADING: std::cell::RefCell<Option<Connection>> =
            const { std::cell::RefCell::new(None) };
    }

    fn the_other_upgrade_commits(_: i32) -> bool {
        let other = UPGRADING.with(|other| other.borrow_mut().take());
        other.is_some_and(|other| other.execute_batch("COMMIT").is_ok())
    }

    fn migrated_while_another_commits(version: usize) -> (Result<()>, usize) {
        let steps = ["CREATE TABLE one (id)", "CREATE TABLE two (id)"];
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("data.db");
        let (mut late, other) = (
            Connection::open(&path).unwrap(),
            Connection::open(&path).unwrap(),
        );
        other
            .execute_batch(&format!(
                "BEGIN IMMEDIATE; CREATE TABLE one (id); PRAGMA user_version = {version};"
            ))
            .unwrap();
        UPGRADING.with(|slot| slot.replace(Some(other)));
        late.busy_handler(Some(the_other_upgrade_commits)).unwrap();
        let newer = &kchess_contracts::said::THIS_PROFILE_WAS_USED_BY_A_NEWER;
        let migrated = migrate(&late, &steps, newer);
        assert!(UPGRADING.with(|slot| slot.borrow().is_none()));
        (migrated, schema_version(&late).unwrap())
    }

    #[test]
    fn a_step_another_connection_took_while_this_one_waited_is_not_taken_again() {
        let (migrated, version) = migrated_while_another_commits(1);
        migrated.unwrap();
        assert_eq!(version, 2);
        let (refused, version) = migrated_while_another_commits(3);
        assert_eq!(
            refused.unwrap_err().message,
            CoreError::new(kchess_contracts::said::THIS_PROFILE_WAS_USED_BY_A_NEWER.clone())
                .message
        );
        assert_eq!(version, 3);
    }

    use crate::test_host::TestHost;
    use std::sync::atomic::AtomicUsize;

    const MESSAGES: LaneMessages = LaneMessages {
        closed: kchess_contracts::said::Said::of("closed"),
        stopped: kchess_contracts::said::Said::of("stopped"),
    };

    fn memory_lane(opens: Arc<AtomicUsize>) -> Arc<Lane> {
        Arc::new(Lane::new("test", MESSAGES, TestHost::quiet(), move |_| {
            opens.fetch_add(1, Ordering::SeqCst);
            Connection::open_in_memory().sql()
        }))
    }

    #[test]
    fn a_failed_rollback_is_added_to_the_cause_not_put_in_its_place() {
        let db = Connection::open_in_memory().expect("open");
        let failed = transaction(&db, || -> Result<()> {
            db.execute_batch("COMMIT").sql()?;
            Err(CoreError::new(kchess_contracts::said::Said::data(
                "disk failure",
            )))
        })
        .expect_err("the work failed");
        assert_eq!(failed.message, "disk failure");
        assert!(
            failed
                .detail
                .as_deref()
                .is_some_and(|detail| detail.starts_with("rollback failed:")),
            "{failed:#}"
        );
        let failed = transaction(&db, || -> Result<()> {
            Err(CoreError::new(kchess_contracts::said::Said::data(
                "refused",
            )))
        })
        .expect_err("the work failed");
        assert_eq!(failed.message, "refused");
        assert!(db.is_autocommit());
    }

    #[test]
    fn a_full_disk_rolls_back_the_current_migration_and_reopening_finishes_once() {
        let profile = tempfile::tempdir().unwrap();
        let path = profile.path().join("profile.db");
        let newer = kchess_contracts::said::Said::of("newer");
        let steps = [
            "CREATE TABLE items (data BLOB); INSERT INTO items VALUES ('saved')",
            "INSERT INTO items VALUES ('pending'); INSERT INTO items VALUES (zeroblob(1000000))",
        ];
        {
            let db = Connection::open(&path).unwrap();
            migrate(&db, &steps[..1], &newer).unwrap();
            db.execute_batch("PRAGMA max_page_count = 3").unwrap();
            assert!(migrate(&db, &steps, &newer).is_err());
        }
        let db = Connection::open(&path).unwrap();
        assert_eq!(schema_version(&db).unwrap(), 1);
        let count = || {
            db.query_row("SELECT count(*) FROM items", [], |row| row.get::<_, i64>(0))
                .unwrap()
        };
        assert_eq!(count(), 1);
        assert_eq!(
            db.query_row("SELECT data FROM items", [], |row| row.get::<_, String>(0))
                .unwrap(),
            "saved"
        );
        for _ in 0..2 {
            migrate(&db, &steps, &newer).unwrap();
            assert_eq!(schema_version(&db).unwrap(), 2);
            assert_eq!(count(), 3);
        }
    }

    #[test]
    fn a_committed_transaction_keeps_its_writes() {
        let db = Connection::open_in_memory().expect("open");
        db.execute_batch("CREATE TABLE t (x)").expect("table");
        transaction(&db, || db.execute("INSERT INTO t VALUES (1)", []).sql()).expect("committed");
        let _ = transaction(&db, || -> Result<()> {
            db.execute("INSERT INTO t VALUES (2)", []).sql()?;
            Err(CoreError::new(kchess_contracts::said::Said::data("undo")))
        });
        let count: i64 = db
            .query_row("SELECT COUNT(*) FROM t", [], |row| row.get(0))
            .expect("count");
        assert_eq!(count, 1);
    }

    #[test]
    fn batched_writes_keep_the_batches_committed_before_a_failure() {
        let db = Connection::open_in_memory().expect("open");
        db.execute_batch("CREATE TABLE t (x)").expect("table");
        let failed = batched(&db, 2, |batches| {
            for x in 1..=5 {
                batches.write(|| {
                    if x == 5 {
                        return Err(CoreError::new(kchess_contracts::said::Said::data("stop")));
                    }
                    db.execute("INSERT INTO t VALUES (?1)", [x]).sql()
                })?;
            }
            Ok(())
        })
        .expect_err("the fifth write failed");
        assert_eq!(failed.message, "stop");
        assert!(db.is_autocommit());
        let count: i64 = db
            .query_row("SELECT COUNT(*) FROM t", [], |row| row.get(0))
            .expect("count");
        assert_eq!(count, 4);
    }

    #[test]
    fn batched_writes_commit_the_last_partial_batch() {
        let db = Connection::open_in_memory().expect("open");
        db.execute_batch("CREATE TABLE t (x)").expect("table");
        batched(&db, 2, |batches| {
            for x in 1..=3 {
                batches.write(|| db.execute("INSERT INTO t VALUES (?1)", [x]).sql())?;
            }
            Ok(())
        })
        .expect("written");
        assert!(db.is_autocommit());
        let count: i64 = db
            .query_row("SELECT COUNT(*) FROM t", [], |row| row.get(0))
            .expect("count");
        assert_eq!(count, 3);
    }

    const MINUTES_OF_COUNTING_UNLESS_STOPPED: i64 = 1_000_000_000;

    fn count_to(db: &Connection, n: i64) -> Result<i64> {
        db.query_row(
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < ?1)
             SELECT COUNT(*) FROM c",
            [n],
            |row| row.get(0),
        )
        .sql()
    }

    #[tokio::test]
    async fn a_read_stopped_by_its_caller_ends_and_frees_the_lane() {
        let lane = memory_lane(Arc::new(AtomicUsize::new(0)));
        let stopped = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stopped);
        let error = lane
            .run_stoppable(Arc::clone(&stopped), move |db| {
                flag.store(true, Ordering::Relaxed);
                count_to(db, MINUTES_OF_COUNTING_UNLESS_STOPPED)
            })
            .await
            .expect_err("stopped");
        assert!(error.aborted, "{error:?}");
        let counted = lane
            .run(|db| count_to(db, 100_000))
            .await
            .expect("the next call");
        assert_eq!(counted, 100_000);
        let started = Arc::new(AtomicBool::new(false));
        let ran = Arc::clone(&started);
        let error = lane
            .run_stoppable(stopped, move |_| {
                ran.store(true, Ordering::Relaxed);
                Ok(())
            })
            .await
            .expect_err("stopped before its turn");
        assert!(error.aborted, "{error:?}");
        assert!(!started.load(Ordering::Relaxed));
        let go = Arc::new(AtomicBool::new(false));
        let counted = lane
            .run_stoppable(go, |db| count_to(db, 100_000))
            .await
            .expect("a read nobody stopped");
        assert_eq!(counted, 100_000);
    }

    #[test]
    fn a_read_on_its_own_connection_stops_mid_statement() {
        let stopped = Arc::new(AtomicBool::new(false));
        let mut db = Connection::open_in_memory().expect("open");
        stop_when(&mut db, Arc::clone(&stopped)).expect("watched");
        assert_eq!(count_to(&db, 100_000).expect("not stopped"), 100_000);
        stopped.store(true, Ordering::Relaxed);
        assert!(count_to(&db, MINUTES_OF_COUNTING_UNLESS_STOPPED).is_err());
    }

    #[test]
    fn a_call_that_panicked_holding_the_connection_does_not_disable_the_lane() {
        let opens = Arc::new(AtomicUsize::new(0));
        let lane = memory_lane(Arc::clone(&opens));
        lane.run_here(|_| Ok(())).expect("open");
        let held = Arc::clone(&lane);
        let panicked = std::thread::spawn(move || {
            held.run_here(|db| -> Result<()> {
                db.execute_batch("BEGIN IMMEDIATE").sql()?;
                panic!("a storage call panicked");
            })
        })
        .join();
        assert!(panicked.is_err());
        lane.run_here(|db| {
            assert!(db.is_autocommit());
            Ok(())
        })
        .expect("the lane works after the panic");
        assert_eq!(opens.load(Ordering::SeqCst), 2, "opened afresh");
    }

    #[test]
    fn a_connection_left_inside_a_transaction_is_opened_again() {
        let opens = Arc::new(AtomicUsize::new(0));
        let lane = memory_lane(Arc::clone(&opens));
        lane.run_here(|db| db.execute_batch("BEGIN").sql())
            .expect("left open");
        lane.run_here(|db| {
            assert!(db.is_autocommit());
            Ok(())
        })
        .expect("reopened");
        assert_eq!(opens.load(Ordering::SeqCst), 2);
    }

    fn file_lane(path: &std::path::Path) -> Arc<Lane> {
        let path = path.to_path_buf();
        Arc::new(Lane::new("test", MESSAGES, TestHost::quiet(), move |_| {
            let db = Connection::open(&path).sql()?;
            db.execute_batch(
                "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;
                 CREATE TABLE IF NOT EXISTS t (x BLOB);",
            )
            .sql()?;
            Ok(db)
        }))
    }

    fn wal_size(path: &std::path::Path) -> Option<u64> {
        let wal = format!("{}-wal", path.display());
        std::fs::metadata(wal).ok().map(|meta| meta.len())
    }

    #[tokio::test]
    async fn a_closed_lane_leaves_its_log_for_the_next_open() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("lane.db");
        let lane = file_lane(&path);
        lane.run(|db| db.execute("INSERT INTO t VALUES (x'01')", []).sql())
            .await
            .expect("write");
        lane.close().await;
        assert!(
            wal_size(&path).is_some_and(|size| size > 0),
            "the close checkpointed the log away"
        );
        let reopened = file_lane(&path);
        let rows: i64 = reopened
            .run(|db| {
                db.query_row("SELECT COUNT(*) FROM t", [], |row| row.get(0))
                    .sql()
            })
            .await
            .expect("read");
        assert_eq!(rows, 1);
        reopened.close().await;
    }

    #[tokio::test]
    async fn admitted_work_keeps_its_order() {
        let lane = memory_lane(Arc::new(AtomicUsize::new(0)));
        lane.run(|db| db.execute_batch("CREATE TABLE t (x)").sql())
            .await
            .expect("table");
        let first = lane.run(|db| db.execute("INSERT INTO t VALUES (1)", []).sql());
        let second = lane.run(|db| db.execute("UPDATE t SET x = 2", []).sql());
        let (one, two) = tokio::join!(first, second);
        one.expect("first");
        two.expect("second");
        let x: i64 = lane
            .run(|db| db.query_row("SELECT x FROM t", [], |row| row.get(0)).sql())
            .await
            .expect("read");
        assert_eq!(x, 2);
    }

    #[tokio::test]
    async fn a_contended_lane_keeps_the_executor_free_and_close_drains_a_detached_worker() {
        let lane = memory_lane(Arc::new(AtomicUsize::new(0)));
        lane.run(|_| Ok(())).await.expect("first open");
        let (held, held_rx) = tokio::sync::oneshot::channel();
        let (release, release_rx) = std::sync::mpsc::channel::<()>();
        let blocked = Arc::clone(&lane);
        let caller = tokio::spawn(blocked.run(move |_| {
            held.send(()).expect("notify");
            release_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("release");
            Ok(())
        }));
        held_rx.await.expect("the worker runs");

        caller.abort();
        let _ = caller.await;
        let closing = Arc::clone(&lane);
        let close = tokio::spawn(async move { closing.close().await });
        tokio::task::yield_now().await;
        assert!(!close.is_finished(), "close waits for the detached worker");
        release.send(()).expect("release");
        tokio::time::timeout(Duration::from_secs(10), close)
            .await
            .expect("close completes")
            .expect("close task");
        assert_eq!(
            lane.run(|_| Ok(())).await.expect_err("closed").message,
            "closed"
        );
        assert_eq!(
            lane.run_here(|_| Ok(())).expect_err("closed").message,
            "closed"
        );
    }

    #[tokio::test]
    async fn cancelled_waiters_never_run_and_admission_is_checked_after_the_wait() {
        let lane = memory_lane(Arc::new(AtomicUsize::new(0)));
        let permit = lane.hold().await.expect("hold the lane");
        let started = Arc::new(AtomicBool::new(false));
        let queued_started = Arc::clone(&started);
        let queued_lane = Arc::clone(&lane);
        let queued = tokio::spawn(async move {
            queued_lane
                .run_admitted(|| {
                    queued_started.store(true, Ordering::SeqCst);
                    Ok(|_: &Connection| Ok(()))
                })
                .await
        });
        tokio::task::yield_now().await;
        queued.abort();
        let _ = queued.await;
        drop(permit);
        lane.run(|_| Ok(())).await.expect("next call");
        assert!(
            !started.load(Ordering::SeqCst),
            "cancelled work never starts"
        );

        let permit = lane.hold().await.expect("hold the lane");
        let current = AtomicBool::new(true);
        let guarded = lane.run_admitted(|| {
            if !current.load(Ordering::SeqCst) {
                return Err(CoreError::aborted(kchess_contracts::said::Said::data(
                    "Cancelled",
                )));
            }
            Ok(|_: &Connection| Ok(()))
        });
        tokio::pin!(guarded);
        assert!(futures_util::poll!(&mut guarded).is_pending());
        current.store(false, Ordering::SeqCst);
        drop(permit);
        assert_eq!(guarded.await.expect_err("stale").message, "Cancelled");
    }
}
