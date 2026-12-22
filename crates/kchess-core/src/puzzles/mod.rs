pub(crate) mod attempts;
pub mod queries;

use kchess_contracts::CoreEvent;
use kchess_contracts::types::{PuzzleDbPhase as Phase, PuzzleDbProgress};
use rusqlite::Connection;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::host::{Config, Host};
use crate::store::sql::{Lane, LaneMessages, Sql as _, transaction};
use crate::tasks::lock;
use crate::usage::Meter;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    LocalLadderQuery, LocalPuzzleQuery, Puzzle, PuzzleAttemptInput, PuzzleCard, PuzzleDbStatus,
    PuzzleProgress, PuzzleProgressQuery, PuzzleProgressQueryFields,
};
use kchess_domain::puzzle::{Random, Sampler};

const DOWNLOAD_SILENCE: std::time::Duration = std::time::Duration::from_secs(60);
const MAX_DOWNLOAD: u64 = 2 * 1024 * 1024 * 1024;
const PROGRESS_REPORT_GAP: Duration = Duration::from_millis(250);

struct Download {
    cancel: CancellationToken,
}

struct Installing<'a> {
    inner: &'a Inner,
    download: Arc<Download>,
    end: Option<PuzzleDbProgress>,
}

impl Drop for Installing<'_> {
    fn drop(&mut self) {
        self.download.cancel.cancel();
        let _ending = lock(&self.inner.ending);
        let ours = {
            let mut running = lock(&self.inner.running);
            let ours = running
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, &self.download));
            if ours {
                running.take();
            }
            ours
        };
        if !ours {
            return;
        }
        let end = self.end.take().unwrap_or(PuzzleDbProgress {
            phase: Phase::Cancelled,
            received: 0,
            kept: 0,
            total: None,
            message: None,
        });
        self.inner.host.emit(CoreEvent::PuzzleDbProgress(end));
    }
}

struct Inner {
    host: Arc<dyn Host>,
    meter: Arc<dyn Meter>,
    lane: Arc<Lane>,
    running: Mutex<Option<Arc<Download>>>,
    ending: Mutex<()>,
}

pub(crate) struct PuzzleService {
    inner: Arc<Inner>,
}

pub fn write_database(data_dir: &Path, rows: &[queries::DbPuzzle]) -> Result<usize> {
    let db = Connection::open(data_dir.join("puzzles.db")).map_err(|e| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_OPEN_THE_PUZZLE_DATABASE,
            e,
        )
    })?;
    queries::create_schema(&db)?;
    attempts::create_schema(&db)?;
    let count = queries::store_sample(&db, rows, &|| false)?;
    db.execute_batch("INSERT OR IGNORE INTO worker_meta VALUES (1)")
        .sql()?;
    Ok(count)
}

fn open(config: &Config, host: &dyn Host) -> Result<Connection> {
    let path = config.data_dir.join("puzzles.db");
    let db = Connection::open(&path).map_err(|e| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_OPEN_THE_PUZZLE_DATABASE,
            e,
        )
    })?;
    db.execute_batch("PRAGMA busy_timeout = 5000;").sql()?;
    queries::create_schema(&db)?;
    attempts::create_schema(&db)?;
    restrict(&path, host);
    let migrated = db
        .query_row("SELECT id FROM worker_meta WHERE id = 1", [], |_| Ok(()))
        .is_ok();
    let legacy = config.data_dir.join("kchess.db");
    let mut deferred = false;
    if !migrated && legacy.exists() {
        db.execute(
            "ATTACH DATABASE ?1 AS legacy",
            [legacy.to_string_lossy().as_ref()],
        )
        .sql()?;
        let has_tables: bool = db
            .query_row(
                "SELECT COUNT(*) = 2 FROM legacy.sqlite_master
                 WHERE type = 'table' AND name IN ('puzzles', 'puzzle_meta')",
                [],
                |row| row.get(0),
            )
            .sql()?;
        if has_tables {
            transaction(&db, || {
                db.execute_batch(
                    "INSERT OR IGNORE INTO puzzles (id, fen, moves, rating, plays, themes)
                        SELECT id, fen, moves, rating, plays, themes FROM legacy.puzzles;
                    INSERT OR IGNORE INTO puzzle_meta SELECT id, importedAt, count, bytes FROM legacy.puzzle_meta;
                    INSERT OR REPLACE INTO worker_meta VALUES (1);",
                )
                .sql()
            })?;
        }
        deferred = !has_tables;
        db.execute_batch("DETACH DATABASE legacy").sql()?;
    }
    if !deferred {
        db.execute_batch("INSERT OR IGNORE INTO worker_meta VALUES (1)")
            .sql()?;
    }
    Ok(db)
}

fn restrict(path: &Path, host: &dyn Host) {
    crate::store::restrict_database(path, host, "puzzles");
}

fn seed() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64),
    );
    hasher.finish() as u32
}

fn random() -> impl FnMut() -> f64 {
    let mut generator = Random::new(seed());
    move || generator.next_f64()
}

impl Inner {
    async fn with_db<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.lane.run(work).await
    }

    fn running(&self) -> Option<Arc<Download>> {
        lock(&self.running).clone()
    }

    fn failed(&self, method: &str, error: &CoreError) {
        crate::host::log_failure(&*self.host, "puzzles", "Puzzle operation", method, error);
    }
}

impl PuzzleService {
    pub(crate) fn new(config: Config, host: Arc<dyn Host>, meter: Arc<dyn Meter>) -> PuzzleService {
        let lane = Lane::new(
            "puzzles",
            LaneMessages {
                closed: kchess_contracts::said::PUZZLE_SERVICE_CLOSED,
                stopped: kchess_contracts::said::PUZZLE_SERVICE_STOPPED_RETRY_THE_OPERATION,
            },
            Arc::clone(&host),
            move |host| open(&config, host),
        );
        PuzzleService {
            inner: Arc::new(Inner {
                host,
                meter,
                lane: Arc::new(lane),
                running: Mutex::new(None),
                ending: Mutex::new(()),
            }),
        }
    }

    fn logged<T>(&self, method: &str, result: Result<T>) -> Result<T> {
        let host = &*self.inner.host;
        crate::host::logged(host, "puzzles", "Puzzle operation", method, result)
    }

    pub(crate) async fn status(&self) -> Result<PuzzleDbStatus> {
        let running = self.inner.running().is_some();
        let result = self
            .inner
            .with_db(move |db| queries::read_status(db, running))
            .await;
        self.logged("status", result)
    }

    pub(crate) async fn query(&self, query: LocalPuzzleQuery) -> Result<Vec<Puzzle>> {
        let result = self
            .inner
            .with_db(move |db| queries::query_puzzles(db, &query, &mut random()))
            .await;
        self.logged("query", result)
    }

    pub(crate) async fn ladder(&self, query: LocalLadderQuery) -> Result<Vec<Puzzle>> {
        let result = self
            .inner
            .with_db(move |db| queries::query_ladder(db, &query, &mut random()))
            .await;
        self.logged("ladder", result)
    }

    pub(crate) async fn record_attempt(
        &self,
        attempt: PuzzleAttemptInput,
    ) -> Result<PuzzleProgress> {
        let result = self
            .inner
            .with_db(move |db| {
                attempts::record(db, &attempt, crate::time::now_ms())?;
                let query = PuzzleProgressQueryFields {
                    today: attempt.day.clone(),
                    limit: attempts::RECENT,
                };
                attempts::progress(db, &query)
            })
            .await;
        self.logged("recordAttempt", result)
    }

    pub(crate) async fn progress(&self, query: PuzzleProgressQuery) -> Result<PuzzleProgress> {
        let result = self
            .inner
            .with_db(move |db| attempts::progress(db, &query))
            .await;
        self.logged("progress", result)
    }

    pub(crate) async fn schedule(&self) -> Result<Vec<PuzzleCard>> {
        let result = self.inner.with_db(attempts::schedule).await;
        self.logged("schedule", result)
    }

    pub(crate) async fn delete(&self) -> Result<PuzzleDbStatus> {
        let result = if self.inner.running().is_some() {
            Err(CoreError::new(
                kchess_contracts::said::CANCEL_THE_DOWNLOAD_BEFORE_DELETING_PUZZLES,
            ))
        } else {
            self.inner
                .with_db(|db| {
                    queries::clear_stored(db)?;
                    let compacted = queries::compact(db);
                    Ok((queries::read_status(db, false)?, compacted))
                })
                .await
                .map(|(status, compacted)| {
                    if let Err(error) = &compacted {
                        self.inner.failed("delete (compacting)", error);
                    }
                    status
                })
        };
        self.logged("delete", result)
    }

    pub(crate) fn cancel(&self) {
        if let Some(download) = self.inner.running() {
            download.cancel.cancel();
        }
    }

    pub(crate) async fn close(&self) {
        self.cancel();
        self.inner.lane.close().await;
    }

    pub(crate) async fn install(&self, url: String) -> Result<PuzzleDbStatus> {
        let download = {
            let _ending = lock(&self.inner.ending);
            let mut running = lock(&self.inner.running);
            if running.is_some() {
                let error = CoreError::new(
                    kchess_contracts::said::THE_PUZZLE_DATABASE_IS_ALREADY_DOWNLOADING,
                );
                self.inner.failed("install", &error);
                return Err(error);
            }
            let download = Arc::new(Download {
                cancel: CancellationToken::new(),
            });
            *running = Some(Arc::clone(&download));
            download
        };
        let mut installing = Installing {
            inner: &self.inner,
            download: Arc::clone(&download),
            end: None,
        };
        let mut progress = Progress {
            host: Arc::clone(&self.inner.host),
            received: 0,
            total: None,
            last: None,
        };
        let result = self.download(&url, &download, &mut progress).await;
        let aborted = download.cancel.is_cancelled();
        let (end, outcome) = match result {
            Ok(kept) => (progress.event(Phase::Done, kept, None), Ok(())),
            Err(error) => {
                let phase = if aborted {
                    Phase::Cancelled
                } else {
                    Phase::Failed
                };
                let end = progress.event(phase, 0, (!aborted).then_some(&error.said));
                (end, if aborted { Ok(()) } else { Err(error) })
            }
        };
        installing.end = Some(end);
        drop(installing);
        let result = match outcome {
            Ok(()) => {
                self.inner
                    .with_db(|db| queries::read_status(db, false))
                    .await
            }
            Err(error) => Err(error),
        };
        self.logged("install", result)
    }

    async fn download(
        &self,
        url: &str,
        download: &Arc<Download>,
        progress: &mut Progress,
    ) -> Result<usize> {
        let cancelled = || CoreError::aborted(crate::download::ABORTED);
        let client = crate::download::client(&*self.inner.host, Some(DOWNLOAD_SILENCE))?;
        let limits = crate::download::Limits {
            max_bytes: MAX_DOWNLOAD,
            deadline: None,
        };
        let usage = crate::download::Usage {
            meter: &*self.inner.meter,
            kind: kchess_contracts::types::UsageKind::Database,
        };
        let mut body = crate::download::open(
            &client,
            || client.get(url),
            limits,
            &download.cancel,
            usage,
            &WORDING,
        )
        .await?;
        progress.total = body.total();
        let (send, receive) = tokio::sync::mpsc::channel::<Vec<u8>>(16);
        let counted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&counted);
        let sampling = tokio::task::spawn_blocking(move || -> Result<Vec<queries::DbPuzzle>> {
            let mut sampler = Sampler::new(Random::new(seed()));
            crate::zst::decode(crate::zst::ChannelReader::new(receive), |chunk| {
                sampler.push(chunk).map_err(|e| {
                    std::io::Error::new(std::io::ErrorKind::InvalidData, e.english())
                })?;
                count.store(sampler.rating_bucket_rows(), Ordering::Relaxed);
                Ok(())
            })
            .map_err(|e| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_READ_THE_PUZZLE_DATABASE,
                    e,
                )
            })?;
            sampler.finish().map_err(CoreError::new)?;
            let rows = sampler
                .kept()
                .into_iter()
                .map(|row| queries::DbPuzzle {
                    id: row.id.clone(),
                    fen: row.fen.clone(),
                    moves: row.moves.clone(),
                    rating: row.rating,
                    plays: Some(row.plays),
                    themes: row.themes.clone(),
                    openings: row.openings.clone(),
                    game_id: row.game_id.clone(),
                })
                .collect();
            Ok(rows)
        });
        let fed: Result<()> = async {
            while let Some(chunk) = body.next().await? {
                progress.received = body.received();
                progress.report(Phase::Downloading, counted.load(Ordering::Relaxed), false);
                if send.send(chunk.to_vec()).await.is_err() {
                    return Ok(());
                }
            }
            Ok(())
        }
        .await;
        drop(body);
        drop(send);
        let sampled = sampling.await.map_err(|_| {
            CoreError::new(kchess_contracts::said::PUZZLE_SERVICE_STOPPED_RETRY_THE_OPERATION)
        })?;
        fed?;
        let rows = sampled?;
        if download.cancel.is_cancelled() {
            return Err(cancelled());
        }
        progress.report(Phase::Importing, rows.len(), true);
        let cancel = download.cancel.clone();
        self.inner
            .with_db(move |db| queries::store_sample(db, &rows, &|| cancel.is_cancelled()))
            .await
    }
}

static WORDING: crate::download::Wording = crate::download::Wording {
    what: kchess_contracts::said::THE_PUZZLE_DATABASE,
    from: kchess_contracts::said::LICHESS,
};

struct Progress {
    host: Arc<dyn Host>,
    received: u64,
    total: Option<u64>,
    last: Option<Instant>,
}

impl Progress {
    fn report(&mut self, phase: Phase, kept: usize, force: bool) {
        if !force && self.last.is_some_and(|t| t.elapsed() < PROGRESS_REPORT_GAP) {
            return;
        }
        self.last = Some(Instant::now());
        self.send(phase, kept, None);
    }

    fn send(&self, phase: Phase, kept: usize, message: Option<&kchess_contracts::said::Said>) {
        let progress = self.event(phase, kept, message);
        self.host.emit(CoreEvent::PuzzleDbProgress(progress));
    }

    fn event(
        &self,
        phase: Phase,
        kept: usize,
        message: Option<&kchess_contracts::said::Said>,
    ) -> PuzzleDbProgress {
        PuzzleDbProgress {
            phase,
            received: self.received,
            kept: kept as u64,
            total: self.total,
            message: message.cloned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_host::TestHost;
    use serde_json::json;

    use kchess_testkit::loopback::{self, Reply, Step};

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    fn csv(rows: &[(&str, u32, &str)]) -> Vec<u8> {
        let mut text = String::from(
            "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags\n",
        );
        for (id, rating, themes) in rows {
            text.push_str(&format!(
                "{id},{START},e2e4 e7e5 g1f3,{rating},75,95,1000,{themes},https://lichess.org/abcdefgh#1,\n"
            ));
        }
        ruzstd::encoding::compress_to_vec(
            text.as_bytes(),
            ruzstd::encoding::CompressionLevel::Fastest,
        )
    }

    async fn serve(status: u16, body: Vec<u8>) -> String {
        let fixture =
            loopback::serve(move |_| Reply::Bytes(status, Vec::new(), body.clone())).await;
        format!("{}/puzzles.csv.zst", fixture.base)
    }

    fn service(dir: &Path) -> (PuzzleService, Arc<TestHost>, Arc<crate::usage::UsageLog>) {
        let host = TestHost::new();
        let usage = Arc::new(crate::usage::UsageLog::default());
        let config = Config::new(dir.to_path_buf());
        (
            PuzzleService::new(
                config,
                Arc::clone(&host) as Arc<dyn Host>,
                Arc::clone(&usage) as Arc<dyn Meter>,
            ),
            host,
            usage,
        )
    }

    fn phases(host: &TestHost) -> Vec<String> {
        host.named("puzzledb:progress")
            .iter()
            .map(|payload| payload["phase"].as_str().unwrap().to_string())
            .collect()
    }

    #[tokio::test]
    async fn installs_a_download_then_answers_queries_until_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let (puzzles, host, usage) = service(dir.path());
        assert!(!puzzles.status().await.unwrap().installed);
        let url = serve(
            200,
            csv(&[
                ("aaa", 1200, "fork short"),
                ("bbb", 1500, "pin middlegame"),
                ("ccc", 1800, "fork long"),
            ]),
        )
        .await;
        let status = puzzles.install(url).await.unwrap();
        assert!(status.installed);
        assert_eq!(status.count, 3);
        assert!(status.bytes > 0);
        assert!(!status.busy);
        assert!(status.imported_at.is_some());
        let phases = phases(&host);
        assert_eq!(phases.first().map(String::as_str), Some("downloading"));
        assert_eq!(&phases[phases.len() - 2..], ["importing", "done"]);
        let done = host.named("puzzledb:progress").pop().unwrap();
        assert_eq!(done["kept"], json!(3));
        assert!(done["total"].as_u64().is_some_and(|total| total > 0));
        let usage = usage.counted();
        assert_eq!(usage.len(), 1);
        assert_eq!(usage[0]["requests"], json!(1));
        assert_eq!(usage[0]["bytes"], done["received"]);

        let forks = puzzles
            .query(
                LocalPuzzleQuery::new(kchess_contracts::types::LocalPuzzleQueryFields {
                    theme: Some("fork".into()),
                    min_rating: None,
                    max_rating: Some(1600),
                    count: 10,
                })
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(forks.len(), 1);
        assert_eq!(forks[0].id, "aaa");
        assert_eq!(forks[0].last_move.as_deref(), Some("e2e4"));
        assert_eq!(forks[0].solution, ["e7e5", "g1f3"]);
        let ladder = puzzles
            .ladder(
                LocalLadderQuery::new(kchess_contracts::types::LocalLadderQueryFields {
                    from: 1000,
                    to: 2000,
                    count: 3,
                })
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ladder.len(), 3);

        let deleted = puzzles.delete().await.unwrap();
        assert!(!deleted.installed);
        assert_eq!(deleted.count, 0);
        puzzles.close().await;
        let closed = puzzles.status().await.unwrap_err();
        assert_eq!(closed.message, "Puzzle service closed.");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_downloads_end_is_reported_before_the_next_one_starts() {
        struct Slow {
            host: Arc<TestHost>,
            ending: tokio::sync::Notify,
        }
        impl Host for Slow {
            fn log(&self, level: crate::host::Level, scope: &str, message: &str) {
                self.host.log(level, scope, message);
            }
            fn emit(&self, event: CoreEvent) {
                if let CoreEvent::PuzzleDbProgress(progress) = &event
                    && progress.phase == Phase::Failed
                {
                    self.ending.notify_one();
                    std::thread::sleep(Duration::from_millis(300));
                }
                self.host.emit(event);
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let slow = Arc::new(Slow {
            host: TestHost::new(),
            ending: tokio::sync::Notify::new(),
        });
        let puzzles = Arc::new(PuzzleService::new(
            Config::new(dir.path().to_path_buf()),
            Arc::clone(&slow) as Arc<dyn Host>,
            Arc::new(crate::usage::UsageLog::default()) as Arc<dyn Meter>,
        ));
        let hanging = loopback::serve(|_| {
            let mut first = kchess_testkit::sized_head(200, &[], 100_000).into_bytes();
            first.extend_from_slice(&[0u8; 1000]);
            Reply::Script(vec![Step::Send(first), Step::Stall])
        })
        .await;
        let hanging = format!("{}/puzzles.csv.zst", hanging.base);
        let next = tokio::spawn({
            let (puzzles, slow) = (Arc::clone(&puzzles), Arc::clone(&slow));
            async move {
                slow.ending.notified().await;
                puzzles.install(hanging).await
            }
        });
        let refused = serve(404, b"gone".to_vec()).await;
        assert!(puzzles.install(refused).await.is_err());
        tokio::time::timeout(Duration::from_secs(30), async {
            while phases(&slow.host).len() < 2 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the next download reports its progress");
        let phases = phases(&slow.host);
        assert_eq!(phases[..2], ["failed", "downloading"], "{phases:?}");
        puzzles.cancel();
        next.await.unwrap().unwrap();
        puzzles.close().await;
    }

    #[tokio::test]
    async fn a_download_whose_lock_was_poisoned_still_counts_as_running() {
        let dir = tempfile::tempdir().unwrap();
        let (puzzles, _host, _) = service(dir.path());
        let download = Arc::new(Download {
            cancel: CancellationToken::new(),
        });
        *lock(&puzzles.inner.running) = Some(Arc::clone(&download));
        let inner = Arc::clone(&puzzles.inner);
        std::thread::spawn(move || {
            let _held = inner.running.lock().unwrap();
            panic!("a download task failed holding the lock");
        })
        .join()
        .expect_err("the thread panicked");
        assert!(puzzles.inner.running.is_poisoned());

        assert!(puzzles.status().await.unwrap().busy);
        let refused = puzzles.delete().await.expect_err("the download still runs");
        assert_eq!(
            refused.message,
            "Cancel the download before deleting puzzles."
        );
        puzzles.cancel();
        assert!(download.cancel.is_cancelled());
        puzzles.close().await;
    }

    #[tokio::test]
    async fn the_first_open_takes_over_the_puzzles_of_the_main_database_once() {
        let dir = tempfile::tempdir().unwrap();
        {
            let main = Connection::open(dir.path().join("kchess.db")).unwrap();
            crate::store::migrations::migrate(&main).unwrap();
            main.execute_batch(&format!(
                "INSERT INTO puzzles (id, fen, moves, rating, plays, themes)
                   VALUES ('old', '{START}', 'e2e4 e7e5', 1400, 10, 'fork');
                 INSERT INTO puzzle_meta (id, importedAt, count, bytes) VALUES (1, 5, 1, 60);"
            ))
            .unwrap();
        }
        let (puzzles, ..) = service(dir.path());
        let status = puzzles.status().await.unwrap();
        assert_eq!((status.count, status.imported_at), (1, Some(5)));
        puzzles.delete().await.unwrap();
        puzzles.close().await;
        let (puzzles, ..) = service(dir.path());
        assert!(!puzzles.status().await.unwrap().installed);
        puzzles.close().await;
    }

    #[tokio::test]
    async fn a_main_database_without_puzzle_tables_is_taken_over_later() {
        let dir = tempfile::tempdir().unwrap();
        Connection::open(dir.path().join("kchess.db"))
            .unwrap()
            .execute_batch("CREATE TABLE unrelated (id INTEGER)")
            .unwrap();
        let (puzzles, ..) = service(dir.path());
        assert!(!puzzles.status().await.unwrap().installed);
        puzzles.close().await;
        {
            let main = Connection::open(dir.path().join("kchess.db")).unwrap();
            crate::store::migrations::migrate(&main).unwrap();
            main.execute_batch(&format!(
                "INSERT INTO puzzles (id, fen, moves, rating, themes)
                   VALUES ('old', '{START}', 'e2e4 e7e5', 1400, 'fork');
                 INSERT INTO puzzle_meta (id, importedAt, count, bytes) VALUES (1, 5, 1, 60);"
            ))
            .unwrap();
        }
        let (puzzles, ..) = service(dir.path());
        assert_eq!(puzzles.status().await.unwrap().count, 1);
        puzzles.close().await;
    }

    async fn downloading(puzzles: &PuzzleService) {
        tokio::time::timeout(Duration::from_secs(30), async {
            while !puzzles.status().await.unwrap().busy {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the download starts");
    }

    #[tokio::test]
    async fn a_refused_download_fails_and_keeps_the_stored_puzzles() {
        let dir = tempfile::tempdir().unwrap();
        let (puzzles, host, _usage) = service(dir.path());
        let good = serve(200, csv(&[("aaa", 1200, "fork")])).await;
        puzzles.install(good).await.unwrap();
        let refused = serve(404, b"gone".to_vec()).await;
        let error = puzzles.install(refused).await.unwrap_err();
        let failed = host.named("puzzledb:progress").pop().unwrap();
        assert_eq!(failed["phase"], json!("failed"));
        assert_eq!(failed["message"], json!(error.said));

        let garbage = serve(200, b"definitely not zstd".to_vec()).await;
        assert!(puzzles.install(garbage).await.is_err());
        assert_eq!(puzzles.status().await.unwrap().count, 1);
        assert!(host.logged("[puzzles] Puzzle operation install failed"));
        puzzles.close().await;
    }

    #[tokio::test]
    async fn an_aborted_install_stops_its_download() {
        let dir = tempfile::tempdir().unwrap();
        let (puzzles, host, _) = service(dir.path());
        let puzzles = Arc::new(puzzles);
        let fixture = loopback::serve(|_| {
            let head = b"HTTP/1.1 200 OK\r\ncontent-length: 1000\r\n\r\n".to_vec();
            Reply::Script(vec![Step::Send(head), Step::Stall])
        })
        .await;
        let stalled = format!("{}/puzzles.csv.zst", fixture.base);
        let first = tokio::spawn({
            let puzzles = Arc::clone(&puzzles);
            async move { puzzles.install(stalled).await }
        });
        downloading(&puzzles).await;
        first.abort();
        assert!(first.await.unwrap_err().is_cancelled());
        assert!(!puzzles.status().await.unwrap().busy);

        assert_eq!(phases(&host).last().map(String::as_str), Some("cancelled"));
        puzzles.delete().await.expect("deleting is allowed again");
        puzzles.close().await;
    }
}
