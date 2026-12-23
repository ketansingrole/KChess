use std::cmp::Reverse;
use std::collections::HashMap;
use std::io::{Read, Write};

use rusqlite::{Connection, OptionalExtension as _, params};

use crate::store::sql::Sql as _;
use kchess_contracts::error::{CoreError, Result};
use kchess_domain::result::GameResult;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub white: u32,
    pub draws: u32,
    pub black: u32,
    pub elo_sum: u64,
    pub elo_n: u32,
    pub best_game: i64,
    pub best_elo: u16,
    pub last_game: i64,
    pub last_date: u32,
}

impl Stats {
    pub(crate) fn of(game: i64, outcome: GameResult, rating: Option<u16>, date: u32) -> Stats {
        let mut stats = Stats {
            best_game: game,
            best_elo: rating.unwrap_or(0),
            last_game: game,
            last_date: date,
            ..Stats::default()
        };
        match outcome {
            GameResult::WhiteWins => stats.white = 1,
            GameResult::BlackWins => stats.black = 1,
            GameResult::Draw => stats.draws = 1,
            GameResult::Unknown => {}
        }
        if let Some(rating) = rating {
            stats.elo_sum = u64::from(rating);
            stats.elo_n = 1;
        }
        stats
    }

    pub(crate) fn add(&mut self, other: &Stats) {
        self.white += other.white;
        self.draws += other.draws;
        self.black += other.black;
        self.elo_sum += other.elo_sum;
        self.elo_n += other.elo_n;
        if (other.best_elo, Reverse(other.best_game)) > (self.best_elo, Reverse(self.best_game)) {
            self.best_elo = other.best_elo;
            self.best_game = other.best_game;
        }
        if (other.last_date, other.last_game) > (self.last_date, self.last_game) {
            self.last_date = other.last_date;
            self.last_game = other.last_game;
        }
    }

    pub(crate) fn games(&self) -> u64 {
        u64::from(self.white) + u64::from(self.draws) + u64::from(self.black)
    }
}

const RECORD: usize = 8 + 2 + 4 * 3 + 8 + 4 + 8 + 2 + 8 + 4;

fn write_record(out: &mut impl Write, key: u64, mv: u16, s: &Stats) -> std::io::Result<()> {
    let mut bytes = [0u8; RECORD];
    let mut at = 0;
    let mut put = |part: &[u8]| {
        if let Some(slot) = bytes.get_mut(at..at + part.len()) {
            slot.copy_from_slice(part);
        }
        at += part.len();
    };
    put(&key.to_le_bytes());
    put(&mv.to_le_bytes());
    put(&s.white.to_le_bytes());
    put(&s.draws.to_le_bytes());
    put(&s.black.to_le_bytes());
    put(&s.elo_sum.to_le_bytes());
    put(&s.elo_n.to_le_bytes());
    put(&s.best_game.to_le_bytes());
    put(&s.best_elo.to_le_bytes());
    put(&s.last_game.to_le_bytes());
    put(&s.last_date.to_le_bytes());
    out.write_all(&bytes)
}

fn read_record(input: &mut impl Read) -> std::io::Result<Option<(u64, u16, Stats)>> {
    let mut bytes = [0u8; RECORD];
    match input.read_exact(&mut bytes) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let mut at = 0;
    let mut take = |n: usize| {
        let part = bytes.get(at..at + n).unwrap_or_default();
        at += n;
        part
    };
    let u16_of = |b: &[u8]| u16::from_le_bytes(b.try_into().unwrap_or_default());
    let u32_of = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap_or_default());
    let u64_of = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap_or_default());
    let key = u64_of(take(8));
    let mv = u16_of(take(2));
    let stats = Stats {
        white: u32_of(take(4)),
        draws: u32_of(take(4)),
        black: u32_of(take(4)),
        elo_sum: u64_of(take(8)),
        elo_n: u32_of(take(4)),
        best_game: u64_of(take(8)) as i64,
        best_elo: u16_of(take(2)),
        last_game: u64_of(take(8)) as i64,
        last_date: u32_of(take(4)),
    };
    Ok(Some((key, mv, stats)))
}

pub(crate) struct TreeBuilder {
    rows: HashMap<(u64, u16), Stats>,
    capacity: usize,
    runs: super::runs::Runs,
}

fn io(error: std::io::Error) -> CoreError {
    CoreError::caused_by(
        kchess_contracts::said::COULD_NOT_WRITE_THE_OPENING_TREE,
        error,
    )
}

impl TreeBuilder {
    pub(crate) fn new(parent: &std::path::Path, capacity: usize) -> Result<TreeBuilder> {
        Ok(TreeBuilder {
            rows: HashMap::with_capacity(capacity),
            capacity: capacity.max(1),
            runs: super::runs::Runs::new(parent, ".tree-", io)?,
        })
    }

    pub(crate) fn add(&mut self, key: u64, mv: u16, stats: &Stats) -> Result<()> {
        self.rows
            .entry((key, mv))
            .and_modify(|row| row.add(stats))
            .or_insert(*stats);
        if self.rows.len() >= self.capacity {
            self.spill()?;
        }
        Ok(())
    }

    fn sorted(rows: &HashMap<(u64, u16), Stats>) -> Vec<(&(u64, u16), &Stats)> {
        let mut rows: Vec<_> = rows.iter().collect();
        rows.sort_unstable_by_key(|(at, _)| **at);
        rows
    }

    fn spill(&mut self) -> Result<()> {
        let rows = Self::sorted(&self.rows);
        self.runs.spill(|out| {
            for ((key, mv), stats) in rows {
                write_record(out, *key, *mv, stats)?;
            }
            Ok(())
        })?;
        self.rows.clear();
        Ok(())
    }

    fn merged(mut self, mut each: impl FnMut(u64, u16, &Stats) -> Result<()>) -> Result<()> {
        if self.runs.is_empty() {
            for (&(key, mv), stats) in Self::sorted(&self.rows) {
                each(key, mv, stats)?;
            }
            return Ok(());
        }
        if !self.rows.is_empty() {
            self.spill()?;
        }
        self.rows = HashMap::new();
        let mut current: Option<((u64, u16), Stats)> = None;
        self.runs.merge(
            |reader| Ok(read_record(reader)?.map(|(key, mv, stats)| ((key, mv), Unordered(stats)))),
            |(at, Unordered(stats))| {
                match &mut current {
                    Some((open, sum)) if *open == at => sum.add(&stats),
                    _ => {
                        if let Some(((key, mv), sum)) = current.replace((at, stats)) {
                            each(key, mv, &sum)?;
                        }
                    }
                }
                Ok(())
            },
        )?;
        if let Some(((key, mv), sum)) = current {
            each(key, mv, &sum)?;
        }
        Ok(())
    }

    pub(crate) fn write(
        self,
        db: &Connection,
        adding: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64> {
        debug_assert!(!db.is_autocommit(), "a tree written row by row");
        let mut written = 0u64;
        self.merged(|key, mv, s| {
            if written.is_multiple_of(65_536) && cancelled() {
                return Err(CoreError::new(kchess_contracts::said::IMPORT_CANCELLED));
            }
            written += 1;
            if !adding {
                return insert(db, key, mv, s);
            }
            let earlier: Option<i64> = db
                .prepare_cached("DELETE FROM lone WHERE key = ?1 AND mv = ?2 RETURNING game")
                .sql()?
                .query_row(params![key as i64, mv], |row| row.get(0))
                .optional()
                .sql()?;
            if let Some(game) = earlier {
                let mut sum = game_stats(db, game)?;
                sum.add(s);
                return insert(db, key, mv, &sum);
            }
            let added = db
                .prepare_cached(
                    "UPDATE tree SET
                       white = white + ?3, draws = draws + ?4, black = black + ?5,
                       elo_sum = elo_sum + ?6, elo_n = elo_n + ?7,
                       best_game = CASE WHEN ?9 > best_elo THEN ?8 ELSE best_game END,
                       best_elo = MAX(best_elo, ?9),
                       last_game = CASE WHEN ?11 >= last_date THEN ?10 ELSE last_game END,
                       last_date = MAX(last_date, ?11)
                     WHERE key = ?1 AND mv = ?2",
                )
                .sql()?
                .execute(row(key, mv, s))
                .sql()?;
            if added == 0 {
                insert(db, key, mv, s)?;
            }
            Ok(())
        })?;
        Ok(written)
    }
}

fn row(key: u64, mv: u16, s: &Stats) -> impl rusqlite::Params {
    (
        key as i64,
        mv,
        s.white,
        s.draws,
        s.black,
        s.elo_sum as i64,
        s.elo_n,
        s.best_game,
        s.best_elo,
        s.last_game,
        s.last_date,
    )
}

fn insert(db: &Connection, key: u64, mv: u16, s: &Stats) -> Result<()> {
    if s.games() == 1 {
        db.prepare_cached("INSERT INTO lone VALUES (?1, ?2, ?3)")
            .sql()?
            .execute(params![key as i64, mv, s.best_game])
            .sql()?;
    } else {
        db.prepare_cached("INSERT INTO tree VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)")
            .sql()?
            .execute(row(key, mv, s))
            .sql()?;
    }
    Ok(())
}

fn game_stats(db: &Connection, game: i64) -> Result<Stats> {
    db.prepare_cached("SELECT result, rating, date_key FROM games WHERE id = ?1")
        .sql()?
        .query_row([game], |row| {
            Ok(lone_stats(game, row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .sql()
}

fn lone_stats(game: i64, result: Option<i64>, rating: Option<i64>, date: i64) -> Stats {
    Stats::of(
        game,
        GameResult::from_score(result),
        rating.and_then(|r| u16::try_from(r).ok()),
        u32::try_from(date).unwrap_or(0),
    )
}

#[derive(Clone, Copy, Debug)]
struct Unordered(Stats);

impl PartialEq for Unordered {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for Unordered {}
impl PartialOrd for Unordered {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Unordered {
    fn cmp(&self, _: &Self) -> std::cmp::Ordering {
        std::cmp::Ordering::Equal
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TreeMove {
    pub mv: u16,
    pub stats: Stats,
}

pub(crate) fn moves(db: &Connection, key: u64) -> Result<Vec<TreeMove>> {
    let mut query = db
        .prepare_cached(
            "SELECT mv, white, draws, black, elo_sum, elo_n, best_game, best_elo, last_game,
                    last_date
             FROM tree WHERE key = ?1",
        )
        .sql()?;
    let mut moves = query
        .query_map([key as i64], |row| {
            Ok(TreeMove {
                mv: row.get(0)?,
                stats: Stats {
                    white: row.get(1)?,
                    draws: row.get(2)?,
                    black: row.get(3)?,
                    elo_sum: row.get::<_, i64>(4)? as u64,
                    elo_n: row.get(5)?,
                    best_game: row.get(6)?,
                    best_elo: row.get(7)?,
                    last_game: row.get(8)?,
                    last_date: row.get(9)?,
                },
            })
        })
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()?;
    let mut lone = db
        .prepare_cached(
            "SELECT l.mv, l.game, g.result, g.rating, g.date_key
             FROM lone l JOIN games g ON g.id = l.game WHERE l.key = ?1",
        )
        .sql()?;
    let lone = lone
        .query_map([key as i64], |row| {
            Ok(TreeMove {
                mv: row.get(0)?,
                stats: lone_stats(row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?),
            })
        })
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()?;
    moves.extend(lone);
    moves.sort_by_key(|m| (Reverse(m.stats.games()), m.mv));
    Ok(moves)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamedb::schema;
    use kchess_contracts::types::DatabaseSource;
    use kchess_testkit::random;

    fn database(dir: &std::path::Path) -> Connection {
        schema::create(&dir.join("t.kdb"), "T", DatabaseSource::Imported, None, 0).unwrap()
    }

    fn all(db: &Connection) -> HashMap<(u64, u16), Stats> {
        let mut rows = HashMap::new();
        let mut query = db
            .prepare("SELECT key FROM tree UNION SELECT key FROM lone")
            .unwrap();
        let keys: Vec<i64> = query
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(|k| k.unwrap())
            .collect();
        for key in keys {
            for m in moves(db, key as u64).unwrap() {
                rows.insert((key as u64, m.mv), m.stats);
            }
        }
        rows
    }

    #[test]
    fn runs_and_a_second_import_sum_to_what_one_map_holds() {
        random::check(20, |rng| {
            let dir = tempfile::tempdir().unwrap();
            let db = database(dir.path());
            let entries: Vec<(u64, u16, Stats)> = (0..400)
                .map(|game| {
                    let outcome = *rng
                        .pick(&[
                            GameResult::WhiteWins,
                            GameResult::Draw,
                            GameResult::BlackWins,
                        ])
                        .unwrap();
                    let rating = rng.chance(70).then(|| 1500 + rng.below(1300) as u16);
                    let date = 20000101 + rng.below(9000) as u32;
                    db.execute(
                        "INSERT INTO games (id, import_id, white, black, date_key, rating, result,
                           plies, moves) VALUES (?1, 1, 1, 1, ?2, ?3, ?4, 0, x'')",
                        params![game, date, rating, outcome.score()],
                    )
                    .unwrap();
                    let stats = Stats::of(game, outcome, rating, date);
                    (rng.below(40) as u64, rng.below(5) as u16, stats)
                })
                .collect();
            let mut expected: HashMap<(u64, u16), Stats> = HashMap::new();
            for (key, mv, stats) in &entries {
                expected
                    .entry((*key, *mv))
                    .and_modify(|row| row.add(stats))
                    .or_insert(*stats);
            }
            let (first, second) = entries.split_at(150);
            let mut builder = TreeBuilder::new(dir.path(), 1 + rng.below(30)).unwrap();
            for (key, mv, stats) in first {
                builder.add(*key, *mv, stats).unwrap();
            }
            crate::store::sql::transaction(&db, || builder.write(&db, false, &|| false)).unwrap();
            let mut builder = TreeBuilder::new(dir.path(), 1 + rng.below(30)).unwrap();
            for (key, mv, stats) in second {
                builder.add(*key, *mv, stats).unwrap();
            }
            crate::store::sql::transaction(&db, || builder.write(&db, true, &|| false)).unwrap();
            let rows = all(&db);
            assert_eq!(rows.len(), expected.len());
            for (at, stats) in &expected {
                let row = rows[at];
                assert_eq!(
                    (row.white, row.draws, row.black, row.elo_sum, row.elo_n),
                    (
                        stats.white,
                        stats.draws,
                        stats.black,
                        stats.elo_sum,
                        stats.elo_n
                    )
                );
                assert_eq!(
                    (row.best_game, row.best_elo, row.last_game, row.last_date),
                    (
                        stats.best_game,
                        stats.best_elo,
                        stats.last_game,
                        stats.last_date
                    )
                );
            }
        });
    }
}
