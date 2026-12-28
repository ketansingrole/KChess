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
    writers: Arc<Writer>,
}

impl Upgrade {
    fn may_begin_again(&self) -> bool {
        self.stop.is_cancelled() && self.work.is_empty() && !self.is_written()
    }

    fn is_written(&self) -> bool {
        Arc::strong_count(&self.writers) > 1
    }
}

#[must_use = "the upgrade may begin again once this is dropped"]
pub(super) struct Writer;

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
            writers: Arc::new(Writer),
        }
    }

    pub(super) fn begin(&self, inner: &Inner, id: &str) {
        let mut files = lock(&self.files);
        let begun = files.get(id).is_some_and(|known| !known.may_begin_again());
        if self.lifetime.is_cancelled() || begun {
            return;
        }
        let upgrade = self.unstarted();
        let stop = upgrade.stop.clone();
        let turn = Arc::clone(&self.one_at_a_time);
        let (host, path) = (Arc::clone(&inner.host), inner.file(id));
        let (working, stopped) = (upgrade.work.token(), Arc::clone(&host));
        files.insert(id.to_string(), upgrade);
        crate::tasks::spawn(async move {
            let _turn = tokio::select! {
                biased;
                () = stop.cancelled() => return,
                turn = turn.acquire_owned() => turn,
            };
            let done = tokio::task::spawn_blocking(move || {
                let _working = working;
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

    pub(super) async fn end(&self, id: &str) -> Arc<Writer> {
        let upgrade = lock(&self.files)
            .entry(id.to_string())
            .or_insert_with(|| self.unstarted())
            .clone();
        upgrade.stop.cancel();
        ended(&upgrade).await;
        upgrade.writers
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

    pub(super) fn hold_off_if_no_file_is_written(
        &self,
    ) -> Option<MutexGuard<'_, HashMap<String, Upgrade>>> {
        let files = lock(&self.files);
        files
            .values()
            .all(|file| file.work.is_empty() && !file.is_written())
            .then_some(files)
    }

    #[cfg(test)]
    pub(super) fn held_by_a_writer(&self, id: &str) -> bool {
        lock(&self.files).get(id).is_some_and(Upgrade::is_written)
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
    use super::super::{GameDbService, edit, event, explore, import, names, report, search};
    use super::super::{deep, interest, lone, write_database};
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

    struct Go;

    impl import::Watch for Go {
        fn reading(&mut self, _: import::Count) {}
        fn indexing(&mut self, _: import::Count) {}
        fn cancelled(&self) -> bool {
            false
        }
    }

    fn lock_is_free(path: &Path) -> bool {
        let db = Connection::open(path).unwrap();
        db.busy_timeout(Duration::ZERO).unwrap();
        db.execute_batch("BEGIN IMMEDIATE; ROLLBACK;").is_ok()
    }

    fn write_without_ending_the_upgrade(path: &Path) {
        let dir = path.parent().unwrap();
        let file = path.to_path_buf();
        let last: i64 = Connection::open(path)
            .unwrap()
            .query_row("SELECT MAX(id) FROM games", [], |row| row.get(0))
            .unwrap();
        edit::remove(path, dir, &[1, last - 1, last], 4_096, &mut Go).unwrap();
        for target in [
            import::Target::Existing { file: file.clone() },
            import::Target::Swap { file, old: 4 },
        ] {
            let input = import::Input {
                reader: std::io::Cursor::new(NEW_GAME.as_bytes()),
                total_bytes: 0,
                packing: PgnPacking::Plain,
                label: None,
                keep: None,
                entry: None,
            };
            let count = import::read_into(input, &target, dir, 4_096, &mut Go).unwrap();
            assert_eq!(count.games, 1);
        }
    }

    const MANY: usize = 150;

    const NEW_GAME: &str = "[White \"New\"]\n[Black \"Short 1\"]\n[Result \"0-1\"]\n\n\
        1. e4 e5 2. Qh5 Ke7 3. Qxe5# 0-1\n\n";

    type Derived = (Vec<(i64, Vec<u8>)>, Vec<(i64, i64)>, String);

    fn derived(path: &Path) -> Derived {
        let db = schema::open_read(path).unwrap();
        let mut deep = db
            .prepare("SELECT bucket, entries FROM deep ORDER BY 1")
            .unwrap();
        let mut scores = db
            .prepare("SELECT game, score FROM interest ORDER BY 1")
            .unwrap();
        let deep = deep
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap();
        let scores = scores
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap();
        let moves = lone::tests::answers(path);
        assert!(moves.iter().all(|moves| !moves.is_empty()));
        (
            deep.map(|row| row.unwrap()).collect(),
            scores.map(|row| row.unwrap()).collect(),
            format!("{moves:?}"),
        )
    }

    fn check_against_one_built_afresh(path: &Path, when: &str) {
        assert!(is_current(path), "{when}");
        let afresh = path.with_extension("afresh");
        let db = Connection::open(path).unwrap();
        db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
        std::fs::copy(path, &afresh).unwrap();
        drop(db);
        edit::remove(&afresh, afresh.parent().unwrap(), &[], 4_096, &mut Go).unwrap();
        Connection::open(&afresh)
            .unwrap()
            .execute_batch("DELETE FROM interest; UPDATE meta SET interest_built = 0;")
            .unwrap();
        assert!(schema::upgrade(&afresh, || false).unwrap());
        let (deep, scores, moves) = derived(path);
        let (deep_afresh, scores_afresh, moves_afresh) = derived(&afresh);
        assert_eq!(scores, scores_afresh, "{when}: scores");
        assert!(deep == deep_afresh, "{when}: the position index");
        assert!(moves == moves_afresh, "{when}: the tree and lone moves");
        import::remove_files(&afresh);
    }

    fn looked_at_while_it_is_read(profile: &Path, format: usize) -> PathBuf {
        let (pgn, _) = long_games(&mut random::Rng::new(7));
        let pgn = format!("{pgn}{}", GAMES.repeat(MANY));
        let id = write_database(profile, "Old", &pgn).unwrap();
        let path = file_of(profile, &id);
        write_as(&path, format);
        assert!(!is_current(&path));
        path
    }

    const FIRST_WITHOUT_POSITION_INDEX: usize = 1;
    const FIRST_WITHOUT_SCORES: usize = 4;
    const FIRST_WITHOUT_LONE_MOVES: usize = 6;

    #[test]
    fn a_writer_that_never_ends_a_position_index_upgrade_leaves_no_wrong_index() {
        write_at_every_look_of_an_upgrade_from(FIRST_WITHOUT_POSITION_INDEX);
    }

    #[test]
    fn a_writer_that_never_ends_a_scores_upgrade_leaves_no_wrong_index() {
        write_at_every_look_of_an_upgrade_from(FIRST_WITHOUT_SCORES);
    }

    #[test]
    fn a_writer_that_never_ends_a_lone_moves_upgrade_leaves_no_wrong_index() {
        write_at_every_look_of_an_upgrade_from(FIRST_WITHOUT_LONE_MOVES);
    }

    fn write_at_every_look_of_an_upgrade_from(format: usize) {
        let profile = tempfile::tempdir().unwrap();
        let aged = looked_at_while_it_is_read(profile.path(), format);
        let refused = Arc::new(AtomicUsize::new(0));
        for asked_at in 0.. {
            let path = aged.with_file_name(format!("{asked_at}.kdb"));
            std::fs::copy(&aged, &path).unwrap();
            let looks = Arc::new(AtomicUsize::new(0));
            let written = Arc::new(AtomicBool::new(false));
            let look = {
                let (looks, written, path) =
                    (Arc::clone(&looks), Arc::clone(&written), path.clone());
                let refused = Arc::clone(&refused);
                move || {
                    let due = looks.fetch_add(1, Ordering::SeqCst) >= asked_at;
                    if due && !written.load(Ordering::SeqCst) {
                        if lock_is_free(&path) {
                            write_without_ending_the_upgrade(&path);
                            written.store(true, Ordering::SeqCst);
                        } else {
                            refused.fetch_add(1, Ordering::SeqCst);
                        }
                    }
                    false
                }
            };
            schema::upgrade(&path, look).unwrap();
            if !written.load(Ordering::SeqCst) {
                write_without_ending_the_upgrade(&path);
            }
            let when = format!("format {format}, asked at look {asked_at}");
            check_against_one_built_afresh(&path, &when);
            import::remove_files(&path);
            if looks.load(Ordering::SeqCst) <= asked_at {
                break;
            }
        }
        let refused = refused.load(Ordering::SeqCst);
        assert!(refused > 0, "format {format}: no step was looked at");
    }

    #[test]
    fn a_write_during_a_stopped_position_index_upgrade_leaves_no_wrong_index() {
        write_after_every_stop_of_an_upgrade_from(FIRST_WITHOUT_POSITION_INDEX);
    }

    #[test]
    fn a_write_during_a_stopped_scores_upgrade_leaves_no_wrong_index() {
        write_after_every_stop_of_an_upgrade_from(FIRST_WITHOUT_SCORES);
    }

    #[test]
    fn a_write_during_a_stopped_lone_moves_upgrade_leaves_no_wrong_index() {
        write_after_every_stop_of_an_upgrade_from(FIRST_WITHOUT_LONE_MOVES);
    }

    fn write_after_every_stop_of_an_upgrade_from(format: usize) {
        let aged = Aged::of(format);
        for stopped_at in 0.. {
            let path = aged.copy(&format!("{stopped_at}.kdb"));
            let looks = Arc::new(AtomicUsize::new(0));
            let stop = move || looks.fetch_add(1, Ordering::SeqCst) >= stopped_at;
            let finished = schema::upgrade(&path, stop).unwrap();
            write_without_ending_the_upgrade(&path);
            schema::upgrade(&path, || false).unwrap();
            let when = format!("format {format}, stopped at look {stopped_at}");
            check_against_one_built_afresh(&path, &when);
            import::remove_files(&path);
            if finished {
                break;
            }
        }
        for steps in 1..=3 {
            let path = aged.copy(&format!("steps-{steps}.kdb"));
            let mut db = Connection::open(&path).unwrap();
            schema::migrate(&db).unwrap();
            if steps == 1 {
                write_without_ending_the_upgrade(&path);
            }
            deep::ensure(&db, &path).unwrap();
            if steps == 2 {
                write_without_ending_the_upgrade(&path);
            }
            interest::ensure(&db).unwrap();
            if steps == 3 {
                write_without_ending_the_upgrade(&path);
            }
            lone::pack(&mut db).unwrap();
            drop(db);
            let when = format!("format {format}, written after step {steps}");
            check_against_one_built_afresh(&path, &when);
        }
    }

    #[tokio::test]
    async fn an_upgrade_a_failed_write_ended_begins_again_on_the_next_read() {
        let profile = tempfile::tempdir().unwrap();
        let (games, _, id, turn) = queued(profile.path()).await;
        games.status().await.unwrap();
        let from = DatabaseSource::Imported;
        let into = Some(id.clone());
        let missing = "/nowhere/games.pgn".to_string();
        let added = games.import(missing, PgnPacking::Plain, into, None, from);
        assert!(soon(added).await.is_err());
        let path = file_of(profile.path(), &id);
        assert!(!is_current(&path));
        drop(turn);
        games.status().await.unwrap();
        games.inner.upgrades.finished(&id).await;
        assert!(is_current(&path));
        games.close().await;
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
    async fn a_renames_own_files_are_not_swept_while_it_brings_the_file_up_to_date() {
        let profile = tempfile::tempdir().unwrap();
        let (games, _, id, _turn) = queued(profile.path()).await;
        let games = Arc::new(games);
        let other = Connection::open(file_of(profile.path(), &id)).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let rename = crate::tasks::spawn({
            let (games, id) = (Arc::clone(&games), id.clone());
            async move { games.rename(&id, "Renamed".into()).await }
        });
        soon(async {
            while !games.inner.upgrades.held_by_a_writer(&id) {
                tokio::task::yield_now().await;
            }
        })
        .await;
        let runs = profile.path().join("databases").join(".deep-runs");
        std::fs::create_dir(&runs).unwrap();
        games.status().await.unwrap();
        assert!(runs.is_dir());
        other.execute_batch("ROLLBACK").unwrap();
        let status = soon(rename).await.unwrap().unwrap();
        assert_eq!(status.databases[0].name, "Renamed");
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
