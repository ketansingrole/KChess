use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use super::{Inner, databases_changed, schema};
use crate::host::Level;
use crate::tasks::lock;

#[derive(Clone)]
pub(super) struct Upgrade {
    stop: CancellationToken,
    work: TaskTracker,
}

pub(super) struct Upgrades {
    pub(super) one_at_a_time: Arc<Semaphore>,
    lifetime: CancellationToken,
    files: Mutex<HashMap<String, Upgrade>>,
}

impl Upgrades {
    pub(super) fn new() -> Upgrades {
        Upgrades {
            one_at_a_time: Arc::new(Semaphore::new(1)),
            lifetime: CancellationToken::new(),
            files: Mutex::new(HashMap::new()),
        }
    }

    fn unstarted(&self) -> Upgrade {
        Upgrade {
            stop: self.lifetime.child_token(),
            work: TaskTracker::new(),
        }
    }

    pub(super) fn begin(&self, inner: &Inner, id: &str) {
        let mut files = lock(&self.files);
        if self.lifetime.is_cancelled() || files.contains_key(id) {
            return;
        }
        let upgrade = self.unstarted();
        files.insert(id.to_string(), upgrade.clone());
        let turn = Arc::clone(&self.one_at_a_time);
        let (host, path) = (Arc::clone(&inner.host), inner.file(id));
        let (working, stopped) = (upgrade.work.token(), Arc::clone(&host));
        crate::tasks::spawn(async move {
            let _turn = tokio::select! {
                biased;
                () = upgrade.stop.cancelled() => return,
                turn = turn.acquire_owned() => turn,
            };
            let done = tokio::task::spawn_blocking(move || {
                let _working = working;
                let stop = upgrade.stop;
                match schema::upgrade(&path, move || stop.is_cancelled()) {
                    Ok(true) => databases_changed(host.as_ref()),
                    Ok(false) => {}
                    Err(error) => host.log(
                        Level::Warn,
                        "gamedb",
                        &format!("Could not upgrade a game database: {}", error.message),
                    ),
                }
            });
            if let Err(cause) = done.await {
                stopped.log(
                    Level::Error,
                    "gamedb",
                    &format!("A game database's upgrade stopped: {cause}"),
                );
            }
        });
    }

    pub(super) async fn end(&self, id: &str) {
        let upgrade = lock(&self.files)
            .entry(id.to_string())
            .or_insert_with(|| self.unstarted())
            .clone();
        upgrade.stop.cancel();
        ended(&upgrade).await;
    }

    pub(super) fn stop(&self) {
        self.lifetime.cancel();
    }

    pub(super) async fn close(&self) {
        self.stop();
        let upgrades: Vec<Upgrade> = lock(&self.files).values().cloned().collect();
        for upgrade in upgrades {
            ended(&upgrade).await;
        }
    }

    pub(super) fn hold_off_if_none_runs(&self) -> Option<MutexGuard<'_, HashMap<String, Upgrade>>> {
        let files = lock(&self.files);
        files
            .values()
            .all(|upgrade| upgrade.work.is_empty())
            .then_some(files)
    }

    #[cfg(test)]
    pub(super) async fn finished(&self, id: &str) {
        let upgrade = lock(&self.files).get(id).cloned();
        if let Some(upgrade) = upgrade {
            ended(&upgrade).await;
        }
    }
}

async fn ended(upgrade: &Upgrade) {
    upgrade.work.close();
    upgrade.work.wait().await;
}

#[cfg(test)]
pub(super) mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use rusqlite::Connection;
    use tokio::sync::OwnedSemaphorePermit;

    use super::super::tests::{GAMES, every_kind_of_search, imported, query, service, source};
    use super::super::{GameDbService, edit, event, explore, names, report, search};
    use super::super::{lone, write_database};
    use super::*;
    use crate::test_host::TestHost;
    use kchess_contracts::check::PgnPacking;
    use kchess_contracts::types::{
        DatabaseSource, GameDbQueryFields, GameDbSort, GameDbTheme, LookupOptionsFields,
    };
    use kchess_domain::rules;
    use kchess_testkit::random;
    use shakmaty::Position as _;
    use shakmaty::variant::Variant;

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    const SOON: Duration = Duration::from_secs(60);
    const FORMATS: usize = 7;

    fn file_of(profile: &Path, id: &str) -> PathBuf {
        profile.join("databases").join(format!("{id}.kdb"))
    }

    pub(in super::super) fn write_as(path: &Path, format: usize) {
        let db = Connection::open(path).unwrap();
        for undone in (format + 1..=FORMATS).rev() {
            match undone {
                7 => lone::tests::unpack(&db),
                6 => db
                    .execute_batch(
                        "DROP TRIGGER interest_of_a_deleted_game;
                         DROP TABLE interest;
                         ALTER TABLE meta DROP COLUMN interest_built;",
                    )
                    .unwrap(),
                5 => db
                    .execute_batch("ALTER TABLE meta DROP COLUMN player")
                    .unwrap(),
                4 => db
                    .execute_batch("DROP TABLE deep; ALTER TABLE meta DROP COLUMN deep_built;")
                    .unwrap(),
                3 => db
                    .execute_batch("DROP TABLE player_words; DROP TABLE event_words;")
                    .unwrap(),
                _ => db.execute_batch("DROP INDEX games_replay").unwrap(),
            }
        }
        db.execute_batch(&format!(
            "PRAGMA user_version = {format}; PRAGMA wal_checkpoint(TRUNCATE);"
        ))
        .unwrap();
    }

    pub(in super::super) fn is_current(path: &Path) -> bool {
        schema::is_current(&schema::open_read(path).unwrap()).unwrap()
    }

    fn log_size(path: &Path) -> u64 {
        std::fs::metadata(format!("{}-wal", path.display())).map_or(0, |log| log.len())
    }

    fn long_line(rng: &mut random::Rng) -> Vec<String> {
        let mut pos = rules::default_position(Variant::Chess);
        let mut sans = Vec::new();
        while let (true, Some(m)) = (sans.len() < 60, rng.pick(&pos.legal_moves()).copied()) {
            sans.push(rules::san_and_play(&mut pos, m));
        }
        sans
    }

    fn long_games(rng: &mut random::Rng) -> (String, Vec<String>) {
        let line = long_line(rng);
        let mut pos = rules::default_position(Variant::Chess);
        let mut fens = vec![START.to_string()];
        for (ply, san) in line.iter().enumerate() {
            pos.play_unchecked(rules::parse_san(&pos, san).unwrap());
            if [3, 20, 45, 55].contains(&ply) {
                fens.push(rules::make_fen(&pos));
            }
        }
        assert_eq!(fens.len(), 5);
        let mut pgn = String::new();
        for game in 0..12 {
            let moves = if game % 3 == 0 {
                line.clone()
            } else {
                long_line(rng)
            };
            let moves = moves.join(" ");
            pgn += &format!(
                "[Event \"Open\"]\n[White \"Kamsky, G\"]\n[Black \"Short {game}\"]\n\
                 [Date \"{}.02.03\"]\n[WhiteElo \"2400\"]\n[BlackElo \"2{game:03}\"]\n\
                 [Result \"1-0\"]\n\n{moves} 1-0\n\n",
                2020 + game % 4
            );
        }
        (pgn, fens)
    }

    fn answers(db: &Connection, fens: &[String]) -> Vec<String> {
        let go = AtomicBool::new(false);
        let mut found = Vec::new();
        for query in every_kind_of_search() {
            for sort in [GameDbSort::Newest, GameDbSort::Rating] {
                let query = GameDbQueryFields {
                    sort: Some(sort),
                    ..query.clone()
                };
                found.push(format!("{:?}", search::games(db, &query).unwrap()));
            }
            let exciting = GameDbQueryFields {
                sort: Some(GameDbSort::Interest),
                ..query.clone()
            };
            let mut listed: Vec<i64> = search::games(db, &exciting)
                .unwrap()
                .games
                .iter()
                .map(|game| game.id as i64)
                .collect();
            listed.sort_unstable();
            let exported = search::ids(db, &query).unwrap();
            assert_eq!(listed, exported);
            found.push(format!("{exported:?}"));
        }
        let themed = GameDbQueryFields {
            theme: Some(GameDbTheme::StrongSquare),
            player: Some("kamsky".into()),
            limit: 200,
            ..GameDbQueryFields::default()
        };
        let at = |fen: &String| GameDbQueryFields {
            position: Some(fen.clone()),
            limit: 200,
            ..GameDbQueryFields::default()
        };
        for query in fens.iter().map(at).chain([themed]) {
            let page = explore::games_at(db, &query, &explore::Listed::default(), &go);
            found.push(format!("{:?}", page.unwrap()));
        }
        let everyone = LookupOptionsFields {
            database: Some("a".into()),
            ..LookupOptionsFields::default()
        };
        let one = LookupOptionsFields {
            player: Some("kamsky".into()),
            min_elo: Some(2300),
            ..everyone.clone()
        };
        for fen in fens {
            for options in [&everyone, &one] {
                let looked = explore::lookup(db, "a", fen, options, 0, &go).unwrap();
                found.push(format!("{looked:?}"));
            }
        }
        found.push(format!("{:?}", names::groups(db).unwrap()));
        found.push(format!("{:?}", report::player(db, "Kamsky, G").unwrap()));
        found.push(format!("{:?}", event::report(db, 1).unwrap()));
        found.push(format!("{:?}", edit::duplicates(db).unwrap()));
        found.push(format!("{:?}", schema::info(db, "a", 0).unwrap()));
        let mut pgn = Vec::new();
        let ids = search::ids(db, &GameDbQueryFields::default()).unwrap();
        edit::write_pgn(db, &ids, &mut pgn, &|| false).unwrap();
        found.push(String::from_utf8(pgn).unwrap());
        found
    }

    struct Aged {
        profile: tempfile::TempDir,
        path: PathBuf,
        fens: Vec<String>,
        expected: Vec<String>,
    }

    impl Aged {
        fn of(format: usize) -> Aged {
            let mut rng = random::Rng::new(7);
            let profile = tempfile::tempdir().unwrap();
            let (pgn, fens) = long_games(&mut rng);
            let id = write_database(profile.path(), "Old", &format!("{pgn}{GAMES}")).unwrap();
            let path = file_of(profile.path(), &id);
            let expected = answers(&schema::open_read(&path).unwrap(), &fens);
            write_as(&path, format);
            assert!(!is_current(&path));
            Aged {
                profile,
                path,
                fens,
                expected,
            }
        }

        fn copy(&self, name: &str) -> PathBuf {
            let copy = self.profile.path().join(name);
            std::fs::copy(&self.path, &copy).unwrap();
            copy
        }

        fn check(&self, path: &Path, when: &str) {
            let db = schema::open_read(path).unwrap();
            assert_eq!(answers(&db, &self.fens), self.expected, "{when}");
            let sound: String = db
                .query_row("PRAGMA integrity_check", [], |row| row.get(0))
                .unwrap();
            assert_eq!(sound, "ok", "{when}");
        }
    }

    #[test]
    fn every_earlier_format_answers_alike_all_through_its_upgrade() {
        for format in 1..FORMATS {
            let aged = Aged::of(format);
            aged.check(&aged.path, &format!("format {format} as it was"));
            let path = aged.copy("watched.kdb");
            let kept = Arc::new(Mutex::new(schema::open_read(&path).unwrap()));
            assert_eq!(answers(&lock(&kept), &aged.fens), aged.expected);
            let differed = Arc::new(Mutex::new(Vec::new()));
            let looks = Arc::new(AtomicUsize::new(0));
            let look = {
                let (differed, looks) = (Arc::clone(&differed), Arc::clone(&looks));
                let (fens, expected) = (aged.fens.clone(), aged.expected.clone());
                let path = path.clone();
                move || {
                    let look = looks.fetch_add(1, Ordering::SeqCst);
                    let fresh = schema::open_read(&path).unwrap();
                    for (reader, db) in [("kept", &*lock(&kept)), ("fresh", &fresh)] {
                        if answers(db, &fens) != expected {
                            lock(&differed).push(format!("{reader} at look {look}"));
                        }
                    }
                    false
                }
            };
            assert!(schema::upgrade(&path, look).unwrap());
            assert_eq!(*lock(&differed), Vec::<String>::new(), "format {format}");
            assert!(looks.load(Ordering::SeqCst) > 4, "read during the upgrade");
            assert!(is_current(&path));
            assert_eq!(log_size(&path), 0, "the log is given back");
            aged.check(&path, &format!("format {format} upgraded"));
        }
    }

    #[test]
    fn an_upgrade_stopped_anywhere_leaves_a_file_that_answers_alike_and_goes_on_later() {
        for format in 1..FORMATS {
            let aged = Aged::of(format);
            for stopped_at in 0.. {
                let path = aged.copy(&format!("{stopped_at}.kdb"));
                let looks = Arc::new(AtomicUsize::new(0));
                let stop = move || looks.fetch_add(1, Ordering::SeqCst) >= stopped_at;
                let when = format!("format {format} stopped at {stopped_at}");
                let open = schema::open_read(&path).unwrap();
                assert!(schema::info(&open, "a", 0).unwrap().is_some());
                let finished = schema::upgrade(&path, stop).unwrap();
                assert_eq!(log_size(&path), 0, "{when}: the log is given back");
                drop(open);
                aged.check(&path, &when);
                if finished {
                    assert!(is_current(&path), "{when}");
                    break;
                }
                assert!(schema::upgrade(&path, || false).unwrap() || is_current(&path));
                assert!(is_current(&path), "{when}");
                aged.check(&path, &format!("{when}, then finished"));
                std::fs::remove_file(path).unwrap();
            }
        }
    }

    async fn queued(
        profile: &Path,
    ) -> (GameDbService, Arc<TestHost>, String, OwnedSemaphorePermit) {
        let id = write_database(profile, "Old", GAMES).unwrap();
        write_as(&file_of(profile, &id), 5);
        let (games, host) = service(profile);
        let turn = Arc::clone(&games.inner.upgrades.one_at_a_time)
            .acquire_owned()
            .await
            .unwrap();
        (games, host, id, turn)
    }

    async fn soon<T>(work: impl Future<Output = T>) -> T {
        tokio::time::timeout(SOON, work)
            .await
            .expect("waits for no upgrade")
    }

    fn changes(host: &TestHost) -> usize {
        host.named("profile:changed").len()
    }

    #[tokio::test]
    async fn an_older_database_is_listed_and_searched_before_its_upgrade_and_told_of_after_it() {
        let profile = tempfile::tempdir().unwrap();
        let (games, host, id, turn) = queued(profile.path()).await;
        let status = soon(games.status()).await.unwrap();
        assert_eq!(status.databases[0].games, 3);
        assert!(!status.busy);
        let exciting = GameDbQueryFields {
            sort: Some(GameDbSort::Interest),
            ..query(&id)
        };
        let page = soon(games.games(exciting)).await.unwrap();
        assert_eq!(page.games.len(), 3);
        assert_eq!(changes(&host), 0);
        drop(turn);
        games.inner.upgrades.finished(&id).await;
        assert!(is_current(&file_of(profile.path(), &id)));
        assert_eq!(changes(&host), 1);
        games.status().await.unwrap();
        games.inner.upgrades.finished(&id).await;
        assert_eq!(changes(&host), 1);
        games.close().await;
    }

    #[tokio::test]
    async fn a_current_database_is_neither_upgraded_nor_told_of() {
        let profile = tempfile::tempdir().unwrap();
        let id = write_database(profile.path(), "New", GAMES).unwrap();
        let path = file_of(profile.path(), &id);
        let before = std::fs::read(&path).unwrap();
        let (games, host) = service(profile.path());
        games.status().await.unwrap();
        games.inner.upgrades.finished(&id).await;
        assert_eq!(changes(&host), 0);
        games.close().await;
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[tokio::test]
    async fn deleting_or_closing_waits_for_no_upgrade() {
        let profile = tempfile::tempdir().unwrap();
        let (games, _, id, turn) = queued(profile.path()).await;
        games.status().await.unwrap();
        let left = soon(games.delete(&id)).await.unwrap();
        assert!(left.databases.is_empty());
        assert!(!file_of(profile.path(), &id).exists());
        let other = write_database(profile.path(), "Other", GAMES).unwrap();
        let path = file_of(profile.path(), &other);
        write_as(&path, 5);
        games.status().await.unwrap();
        soon(games.close()).await;
        assert!(!is_current(&path));
        drop(turn);
    }

    #[tokio::test]
    async fn a_write_ends_the_upgrade_waiting_for_its_turn_and_brings_the_file_up_to_date() {
        let files = tempfile::tempdir().unwrap();
        for write in ["rename", "import", "edit", "names"] {
            let profile = tempfile::tempdir().unwrap();
            let (games, host, id, turn) = queued(profile.path()).await;
            games.status().await.unwrap();
            let expected = match write {
                "rename" => {
                    let renamed = soon(games.rename(&id, "Renamed".into())).await.unwrap();
                    assert_eq!(renamed.databases[0].name, "Renamed");
                    3
                }
                "import" => {
                    let path = source(files.path(), "more.pgn", GAMES.as_bytes());
                    let into = Some(id.clone());
                    let from = DatabaseSource::Imported;
                    let added = games.import(path, PgnPacking::Plain, into, None, from);
                    assert_eq!(soon(added).await.unwrap().added, 3);
                    6
                }
                "edit" => {
                    let chosen = edit::Selection::Games(vec![2]);
                    assert_eq!(soon(games.delete_games(&id, chosen)).await.unwrap(), 1);
                    2
                }
                _ => {
                    let smith = vec!["Smith".to_string()];
                    soon(games.merge_names(&id, "Jones".into(), smith))
                        .await
                        .unwrap();
                    3
                }
            };
            let path = file_of(profile.path(), &id);
            assert!(is_current(&path), "{write}");
            if write == "rename" {
                assert!(log_size(&path) < 40_000, "one page or two");
            }
            let told = changes(&host);
            drop(turn);
            games.inner.upgrades.finished(&id).await;
            assert_eq!(changes(&host), told, "{write}: upgraded once");
            assert_eq!(games.status().await.unwrap().databases[0].games, expected);
            games.close().await;
        }
    }

    #[tokio::test]
    async fn an_upgrade_that_fails_is_tried_once_and_its_file_still_read() {
        let profile = tempfile::tempdir().unwrap();
        let id = write_database(profile.path(), "Old", GAMES).unwrap();
        let path = file_of(profile.path(), &id);
        write_as(&path, 5);
        Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE interest (in_the_way)")
            .unwrap();
        let (games, host) = service(profile.path());
        for _ in 0..3 {
            assert_eq!(games.status().await.unwrap().databases[0].games, 3);
            assert_eq!(games.games(query(&id)).await.unwrap().games.len(), 3);
            games.inner.upgrades.finished(&id).await;
        }
        let failures = host
            .logs()
            .into_iter()
            .filter(|line| line.contains("Could not upgrade"))
            .count();
        assert_eq!((failures, changes(&host)), (1, 0));
        games.close().await;
    }

    #[tokio::test]
    async fn an_upgrades_own_files_are_not_swept_while_it_runs() {
        let profile = tempfile::tempdir().unwrap();
        let (games, _, id, turn) = queued(profile.path()).await;
        games.status().await.unwrap();
        let runs = profile.path().join("databases").join(".deep-runs");
        std::fs::create_dir(&runs).unwrap();
        games.status().await.unwrap();
        assert!(runs.is_dir());
        drop(turn);
        games.inner.upgrades.finished(&id).await;
        games.status().await.unwrap();
        assert!(!runs.exists());
        games.close().await;
    }

    #[tokio::test]
    async fn an_import_of_a_new_database_leaves_the_upgrades_of_others_waiting() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _, id, turn) = queued(profile.path()).await;
        games.status().await.unwrap();
        let path = source(files.path(), "new.pgn", GAMES.as_bytes());
        soon(imported(&games, path)).await;
        assert!(!is_current(&file_of(profile.path(), &id)));
        drop(turn);
        games.inner.upgrades.finished(&id).await;
        assert!(is_current(&file_of(profile.path(), &id)));
        games.close().await;
    }
}
