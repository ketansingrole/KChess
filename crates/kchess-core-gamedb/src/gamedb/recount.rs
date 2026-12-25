use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension as _, params};

use super::buckets::{Buckets, Table};
use super::explore::Reachable;
use super::import::{Count, Watch};
use super::lone;
use super::prepare::Passed;
use super::replayed::{self, Played};
use super::tree::{self, Stats};
use crate::store::sql::Sql as _;
use kchess_contracts::error::{CoreError, Result};
use kchess_domain::gamedb;
use kchess_domain::result::GameResult;

pub(super) const FEW_GAMES: usize = 1_000;

pub(super) struct Gone {
    id: i64,
    fen: Option<String>,
    code: Vec<u8>,
    passed: Passed,
}

pub(super) fn gone(db: &Connection, ids: &[i64], depth: u32) -> Result<Vec<Gone>> {
    let mut select = db
        .prepare("SELECT result, fen, moves FROM games WHERE id = ?1")
        .sql()?;
    let mut gone = Vec::with_capacity(ids.len());
    for &id in ids {
        let found = select
            .query_row([id], |row| {
                Ok((row.get(0)?, row.get::<_, Option<String>>(1)?, row.get(2)?))
            })
            .optional()
            .sql()?;
        if let Some((result, fen, code)) = found {
            let code: Vec<u8> = code;
            let outcome = GameResult::from_score(result);
            gone.push(Gone {
                id,
                passed: Passed::of(outcome, fen.as_deref(), &code, depth),
                fen,
                code,
            });
        }
    }
    Ok(gone)
}

struct Shared {
    rows: HashMap<(u64, u16), usize>,
    furthest: Vec<Reachable>,
    depth: usize,
}

impl Shared {
    fn of(db: &Connection, gone: &[Gone], depth: u32) -> Result<Shared> {
        let mut held = db
            .prepare("SELECT 1 FROM tree WHERE key = ?1 AND mv = ?2")
            .sql()?;
        let mut shared = Shared {
            rows: HashMap::new(),
            furthest: Vec::new(),
            depth: usize::try_from(depth).unwrap_or(usize::MAX),
        };
        for game in gone {
            let mut last = None;
            for (ply, &(key, mv)) in game.passed.moves.iter().enumerate() {
                if shared.rows.contains_key(&(key, mv)) {
                    last = Some(ply);
                } else if held.exists(params![key as i64, mv]).sql()? {
                    shared.rows.insert((key, mv), shared.rows.len());
                    last = Some(ply);
                }
            }
            let start = gamedb::start_of(game.fen.as_deref());
            if let (Some(last), Some(start)) = (last, start) {
                let mut ply = 0;
                gamedb::walk_line(&start, &game.code, |pos, _| {
                    if ply == last {
                        shared.furthest.push(Reachable::of(pos));
                    }
                    ply += 1;
                    ply <= last
                });
            }
        }
        Ok(shared)
    }

    fn played(&self, game: &Played) -> Vec<usize> {
        let mut played = Vec::new();
        let Some(start) = gamedb::start_of(game.fen.as_deref()) else {
            return played;
        };
        let code = game.moves.get(..self.depth).unwrap_or(&game.moves);
        gamedb::walk_line(&start, code, |pos, m| {
            let at = (gamedb::position_key(pos), gamedb::pack_move(m));
            played.extend(self.rows.get(&at));
            self.furthest.iter().any(|last| last.can_follow(pos))
        });
        played
    }

    fn counted(&self, db: &Connection, watch: &mut dyn Watch) -> Result<Vec<Option<Stats>>> {
        let mut counts = vec![None; self.rows.len()];
        let mut read = Count::default();
        replayed::each(
            db,
            "g.result IS NOT NULL",
            |game| {
                let stats = Stats::of(game.id, game.outcome, game.rating, game.date);
                (stats, self.played(game))
            },
            |(stats, played)| {
                for row in played {
                    match &mut counts[row] {
                        Some(sum) => Stats::add(sum, &stats),
                        empty => *empty = Some(stats),
                    }
                }
                read.games += 1;
                if read.games.is_multiple_of(5_000) {
                    if watch.cancelled() {
                        return Err(CoreError::aborted(kchess_contracts::said::CANCELLED_2));
                    }
                    watch.indexing(read);
                }
                Ok(())
            },
        )?;
        Ok(counts)
    }
}

pub(super) fn without(
    db: &Connection,
    gone: &[Gone],
    depth: u32,
    watch: &mut dyn Watch,
) -> Result<()> {
    forget(db, gone)?;
    let shared = Shared::of(db, gone, depth)?;
    if shared.rows.is_empty() {
        return Ok(());
    }
    let counts = shared.counted(db, watch)?;
    if watch.cancelled() {
        return Err(CoreError::aborted(kchess_contracts::said::CANCELLED_2));
    }
    let mut rows: Vec<_> = shared.rows.into_iter().collect();
    rows.sort_unstable();
    let mut lone = lone::Writer::new(db)?;
    let mut delete = db
        .prepare("DELETE FROM tree WHERE key = ?1 AND mv = ?2")
        .sql()?;
    for ((key, mv), row) in rows {
        delete.execute(params![key as i64, mv]).sql()?;
        if let Some(stats) = &counts[row] {
            tree::insert(db, &mut lone, key, mv, stats)?;
        }
    }
    lone.finish()
}

fn forget(db: &Connection, gone: &[Gone]) -> Result<()> {
    let mut played = Vec::new();
    let mut structures = Vec::new();
    for game in gone {
        let Ok(id) = u32::try_from(game.id) else {
            continue;
        };
        played.extend(game.passed.moves.iter().map(|&(key, _)| (key, id)));
        structures.extend(game.passed.structures.iter().map(|&key| (key, id)));
    }
    played.sort_unstable();
    played.dedup();
    structures.sort_unstable();
    let mut lone = lone::Writer::new(db)?;
    for (key, id) in played {
        lone.remove(key, id)?;
    }
    lone.finish()?;
    let mut deep = Buckets::new(db, Table::Deep);
    for (key, id) in structures {
        deep.remove(key, id)?;
    }
    deep.finish()
}

#[cfg(test)]
mod tests {
    use super::super::import::{self, Target};
    use super::super::tests::random_line;
    use super::super::{FEW_ROWS, edit, schema, tree, write_database};
    use super::*;
    use kchess_contracts::check::PgnPacking;
    use kchess_testkit::random::{self, Rng};
    use rusqlite::types::Value;
    use shakmaty::Position as _;
    use shakmaty::variant::VariantPosition;
    use std::path::PathBuf;

    #[derive(Default)]
    struct Quiet {
        cancelled: bool,
    }

    impl Watch for Quiet {
        fn reading(&mut self, _: Count) {}
        fn indexing(&mut self, _: Count) {}
        fn cancelled(&self) -> bool {
            self.cancelled
        }
    }

    const STARTS: &[&str] = &[
        "r3k2r/pppq1ppp/2npbn2/4p3/4P3/2NPBN2/PPPQ1PPP/R3K2R w KQkq - 0 8",
        "8/5k2/3p4/1p1Pp2p/pP2Pp1P/P4P1K/8/8 b - - 0 50",
    ];
    const SHUFFLES: &[&str] = &[
        "1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3 Nf6 4. Ng1 Ng8 5. Nf3 d5",
        "1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3 Nf6 4. Nc3 Nc6",
        "1. Nc3 Nf6 2. Nf3 Nc6",
        "1. Nf3 Nc6 2. Nc3 Nf6",
    ];

    fn random_game(rng: &mut Rng) -> String {
        let fen = rng.chance(10).then(|| *rng.pick(STARTS).unwrap());
        let moves = match (fen, rng.below(10)) {
            (Some(fen), _) => {
                let start = gamedb::start_of(Some(fen)).unwrap();
                line_from(rng, start, 70)
            }
            (None, 0..=2) => (*rng.pick(SHUFFLES).unwrap()).to_string(),
            (None, 3..=5) => random_line(rng, 8, 2),
            (None, 6..=8) => random_line(rng, 80, 2),
            (None, _) => random_line(rng, 60, 30),
        };
        let result = *rng.pick(&["1-0", "0-1", "1/2-1/2", "1-0", "*"]).unwrap();
        let mut headers = vec![
            ("White", format!("P {}", rng.below(12))),
            ("Black", format!("Q {}", rng.below(12))),
            ("Result", result.to_string()),
        ];
        if rng.chance(70) {
            headers.push(("Event", format!("Open {}", rng.below(8))));
        }
        if rng.chance(70) {
            headers.push((
                "Date",
                format!("20{:02}.01.0{}", rng.below(4), 1 + rng.below(3)),
            ));
        }
        if rng.chance(70) {
            headers.push(("WhiteElo", (2000 + 100 * rng.below(4)).to_string()));
        }
        if let Some(fen) = fen {
            headers.push(("SetUp", "1".to_string()));
            headers.push(("FEN", fen.to_string()));
        }
        let headers: String = headers
            .iter()
            .map(|(name, value)| format!("[{name} \"{value}\"]\n"))
            .collect();
        format!("{headers}\n{moves} {result}\n\n")
    }

    fn line_from(rng: &mut Rng, mut pos: VariantPosition, plies: usize) -> String {
        let mut text = if pos.turn().is_black() { "50... " } else { "" }.to_string();
        for _ in 0..rng.below(plies) {
            let mut legal = pos.legal_moves();
            legal.truncate(2);
            let Some(m) = rng.pick(&legal).copied() else {
                break;
            };
            text += &kchess_domain::rules::san_and_play(&mut pos, m);
            text += " ";
        }
        text
    }

    fn random_pgn(rng: &mut Rng, games: usize) -> String {
        let mut text = Vec::new();
        for _ in 0..games {
            let again = rng.chance(10).then(|| rng.pick(&text).cloned()).flatten();
            text.push(again.unwrap_or_else(|| random_game(rng)));
        }
        text.concat()
    }

    struct Profile {
        _folder: tempfile::TempDir,
        dir: PathBuf,
        file: PathBuf,
    }

    impl Profile {
        fn new(pgn: &str) -> Profile {
            let folder = tempfile::tempdir().unwrap();
            let id = write_database(folder.path(), "D", pgn).unwrap();
            let dir = folder.path().join("databases");
            Profile {
                file: dir.join(format!("{id}.kdb")),
                _folder: folder,
                dir,
            }
        }

        fn take_in(&self, pgn: String, replacing: Option<i64>, watch: &mut Quiet) -> Result<Count> {
            let file = self.file.clone();
            let target = match replacing {
                Some(old) => Target::Swap { file, old },
                None => Target::Existing { file },
            };
            let input = import::Input {
                total_bytes: pgn.len() as u64,
                reader: std::io::Cursor::new(pgn.into_bytes()),
                packing: PgnPacking::Plain,
                label: None,
                keep: None,
                entry: None,
            };
            import::read_into(input, &target, &self.dir, FEW_ROWS, watch)
        }

        fn remove(&self, ids: &[i64], watch: &mut Quiet) -> Result<u64> {
            edit::remove(&self.file, &self.dir, ids, FEW_ROWS, watch)
        }

        fn db(&self) -> Connection {
            schema::open_write(&self.file).unwrap()
        }
    }

    const TABLES: &[&str] = &[
        "games",
        "imports",
        "players",
        "player_words",
        "events",
        "event_words",
        "interest",
        "tree",
        "deep",
        "lone_games",
    ];

    type Rows = Vec<Vec<Value>>;

    fn rows(db: &Connection, table: &str) -> Rows {
        let mut select = db
            .prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2"))
            .unwrap();
        let columns = select.column_count();
        select
            .query_map([], |row| (0..columns).map(|at| row.get(at)).collect())
            .unwrap()
            .map(|row| row.unwrap())
            .collect()
    }

    fn contents(db: &Connection) -> Vec<(&'static str, Rows)> {
        TABLES
            .iter()
            .map(|table| (*table, rows(db, table)))
            .collect()
    }

    fn games_and_keys(db: &Connection) -> (Vec<i64>, Vec<u64>) {
        let mut select = db.prepare("SELECT id FROM games").unwrap();
        let ids: Vec<i64> = select
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(|id| id.unwrap())
            .collect();
        let mut keys: Vec<u64> = gone(db, &ids, schema::INDEX_DEPTH)
            .unwrap()
            .iter()
            .flat_map(|game| game.passed.moves.iter().map(|(key, _)| *key))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        (ids, keys)
    }

    fn answers(db: &Connection, keys: &[u64]) -> Vec<Vec<tree::TreeMove>> {
        keys.iter()
            .map(|key| tree::moves(db, *key).unwrap())
            .collect()
    }

    fn assert_as_rebuilt(at: &Profile, added_to: bool, step: &str) {
        let db = at.db();
        let orphans: i64 = db
            .query_row(
                "SELECT (SELECT COUNT(*) FROM players WHERE id NOT IN
                           (SELECT white FROM games UNION SELECT black FROM games))
                      + (SELECT COUNT(*) FROM events WHERE id NOT IN
                           (SELECT event FROM games WHERE event IS NOT NULL))
                      + (SELECT COUNT(*) FROM player_words WHERE id NOT IN (SELECT id FROM players))
                      + (SELECT COUNT(*) FROM event_words WHERE id NOT IN (SELECT id FROM events))",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(orphans, 0, "{step}: names no game has");
        let (_, keys) = games_and_keys(&db);
        let kept = (contents(&db), answers(&db, &keys));
        db.execute_batch("BEGIN IMMEDIATE").unwrap();
        edit::reindex(
            &db,
            &at.dir,
            schema::INDEX_DEPTH,
            FEW_ROWS,
            &mut Quiet::default(),
        )
        .unwrap();
        let rebuilt = (contents(&db), answers(&db, &keys));
        db.execute_batch("ROLLBACK").unwrap();
        assert!(kept.1 == rebuilt.1, "{step}: a lookup answers otherwise");
        for ((table, kept), (_, rebuilt)) in kept.0.iter().zip(&rebuilt.0) {
            if *table != "lone_games" || !added_to {
                assert!(kept == rebuilt, "{step}: {table} differs from a rebuild");
            }
        }
    }

    #[test]
    fn games_removed_added_and_replaced_leave_what_a_rebuild_would() {
        random::check(6, |rng| {
            let at = Profile::new(&random_pgn(rng, 60));
            let mut added_to = false;
            for step in 0..10 {
                let (ids, _) = games_and_keys(&at.db());
                let chosen = |rng: &mut Rng| *rng.pick(&ids).unwrap();
                let quiet = &mut Quiet::default();
                let step = match step % 5 {
                    0 => {
                        let one = chosen(rng);
                        assert_eq!(at.remove(&[one], quiet).unwrap(), 1);
                        format!("step {step}, game {one} removed")
                    }
                    3 => {
                        let one = chosen(rng);
                        let many = vec![one; FEW_GAMES + 1];
                        assert_eq!(at.remove(&many, quiet).unwrap(), 1);
                        added_to = false;
                        format!("step {step}, game {one} removed by a rebuild")
                    }
                    1 => {
                        let some: Vec<i64> = (0..5).map(|_| chosen(rng)).collect();
                        at.remove(&some, quiet).unwrap();
                        format!("step {step}, games {some:?} removed")
                    }
                    2 => {
                        let games = 1 + rng.below(20);
                        at.take_in(random_pgn(rng, games), None, quiet).unwrap();
                        added_to = true;
                        format!("step {step}, {games} games added")
                    }
                    _ => {
                        let old = if rng.chance(30) {
                            *ids.last().unwrap()
                        } else {
                            chosen(rng)
                        };
                        at.take_in(random_game(rng), Some(old), quiet).unwrap();
                        added_to = true;
                        format!("step {step}, game {old} replaced")
                    }
                };
                assert_as_rebuilt(&at, added_to, &step);
            }
        });
    }

    #[test]
    fn every_game_removed_in_turn_leaves_an_empty_index() {
        let at = Profile::new(&random_pgn(&mut Rng::new(7), 12));
        let (ids, _) = games_and_keys(&at.db());
        for id in ids {
            at.remove(&[id], &mut Quiet::default()).unwrap();
            assert_as_rebuilt(&at, false, &format!("game {id} removed"));
        }
        for (table, rows) in contents(&at.db()) {
            assert!(table == "imports" || rows.is_empty(), "{table}");
        }
    }

    #[test]
    fn removing_one_game_writes_only_the_rows_it_touched() {
        let at = Profile::new(&random_pgn(&mut Rng::new(3), 400));
        let db = at.db();
        let indexed: usize = ["tree", "lone_games", "deep"]
            .iter()
            .map(|table| rows(&db, table).len())
            .sum();
        let written = |ids: &[i64]| {
            let before = db.total_changes();
            edit::remove_within(&db, &at.dir, ids, FEW_ROWS, &mut Quiet::default()).unwrap();
            db.total_changes() - before
        };
        for id in [10, 200, 390] {
            db.execute_batch("BEGIN IMMEDIATE").unwrap();
            let written = written(&[id]);
            db.execute_batch("COMMIT").unwrap();
            assert!(written < 300 && indexed > 3_000, "{written} of {indexed}");
        }
    }

    #[test]
    fn a_removal_or_a_replacement_stopped_part_way_changes_nothing() {
        let rng = &mut Rng::new(5);
        let games: Vec<String> = (0..40).map(|_| random_game(rng)).collect();
        let longest = games.iter().max_by_key(|game| game.len()).unwrap();
        let at = Profile::new(&games.concat());
        let before = contents(&at.db());
        let as_it_was = |why: &str| {
            for ((table, now), (_, before)) in contents(&at.db()).iter().zip(&before) {
                assert!(now == before, "{why}: {table}");
            }
        };
        let stop = &mut Quiet { cancelled: true };
        at.remove(&[1], stop).unwrap_err();
        as_it_was("a cancelled removal");
        let quiet = &mut Quiet::default();
        for (removing, replacing) in [
            ("INSERT ON tree", "INSERT ON tree"),
            ("DELETE ON tree", "DELETE ON tree"),
            ("DELETE ON deep", "INSERT ON deep"),
        ] {
            let trigger = |write: &str| {
                format!(
                    "CREATE TRIGGER held BEFORE {write}
                     BEGIN SELECT RAISE(ABORT, 'held'); END;"
                )
            };
            at.db().execute_batch(&trigger(removing)).unwrap();
            let some: Vec<i64> = (1..=10).collect();
            at.remove(&some, quiet).unwrap_err();
            at.db().execute_batch("DROP TRIGGER held").unwrap();
            as_it_was(removing);
            at.db().execute_batch(&trigger(replacing)).unwrap();
            at.take_in(longest.clone(), Some(10), quiet).unwrap_err();
            at.db().execute_batch("DROP TRIGGER held").unwrap();
            as_it_was(replacing);
        }
    }
}
