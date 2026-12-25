use std::collections::HashMap;
use std::collections::hash_map::Entry;

use rusqlite::{Connection, OptionalExtension as _};

use super::buckets::{Buckets, Table};
use crate::store::sql::{self, Sql as _};
use kchess_contracts::error::Result;
use kchess_domain::gamedb;

const REPLAYED_GAMES: usize = 100_000;

fn listed_as(key: u64) -> u32 {
    (key >> 32) as u32
}

fn indexed_plies(db: &Connection) -> Result<usize> {
    let depth: Option<i64> = db
        .prepare_cached("SELECT index_depth FROM meta WHERE id = 1")
        .sql()?
        .query_row([], |row| row.get(0))
        .optional()
        .sql()?;
    Ok(depth
        .and_then(|depth| usize::try_from(depth).ok())
        .unwrap_or(0))
}

type Played = Vec<(u64, u16)>;

fn played(db: &Connection, game: i64, plies: usize) -> Result<Played> {
    let kept: Option<(Option<String>, Vec<u8>)> = db
        .prepare_cached("SELECT fen, moves FROM games WHERE id = ?1")
        .sql()?
        .query_row([game], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()
        .sql()?;
    let mut played = Vec::new();
    if let Some((fen, code)) = kept
        && let Some(start) = gamedb::start_of(fen.as_deref())
    {
        let code = code.get(..plies).unwrap_or(&code);
        played.reserve_exact(code.len());
        gamedb::walk_line(&start, code, |pos, m| {
            played.push((gamedb::position_key(pos), gamedb::pack_move(m)));
            true
        });
    }
    Ok(played)
}

fn has_packed_table(db: &Connection) -> Result<bool> {
    db.prepare_cached("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'lone_games')")
        .sql()?
        .query_row([], |row| row.get(0))
        .sql()
}

fn unpacked_moves(db: &Connection, key: u64) -> Result<Vec<(u16, i64)>> {
    db.prepare_cached("SELECT mv, game FROM lone WHERE key = ?1")
        .sql()?
        .query_map([key as i64], |row| Ok((row.get(0)?, row.get(1)?)))
        .sql()?
        .collect::<rusqlite::Result<_>>()
        .sql()
}

pub(super) fn moves(db: &Connection, key: u64) -> Result<Vec<(u16, i64)>> {
    let mut moves = unpacked_moves(db, key)?;
    if !moves.is_empty() || !has_packed_table(db)? {
        return Ok(moves);
    }
    let games = Table::LoneGames.games(db, listed_as(key))?;
    if games.is_empty() {
        return Ok(moves);
    }
    let plies = indexed_plies(db)?;
    for game in games {
        let mut played = played(db, game, plies)?;
        played.retain(|(at, _)| *at == key);
        played.sort_unstable();
        played.dedup();
        moves.extend(played.into_iter().map(|(_, mv)| (mv, game)));
    }
    Ok(moves)
}

pub(super) struct Writer<'a> {
    db: &'a Connection,
    buckets: Buckets<'a>,
    plies: usize,
    replayed: HashMap<i64, Played>,
}

impl<'a> Writer<'a> {
    pub(super) fn new(db: &'a Connection) -> Result<Writer<'a>> {
        Ok(Writer {
            db,
            buckets: Buckets::new(db, Table::LoneGames),
            plies: indexed_plies(db)?,
            replayed: HashMap::new(),
        })
    }

    pub(super) fn earlier(&mut self, key: u64, mv: u16) -> Result<Option<i64>> {
        for game in self.buckets.earlier(listed_as(key))? {
            if self.replayed(game)?.contains(&(key, mv)) {
                return Ok(Some(game));
            }
        }
        Ok(None)
    }

    fn replayed(&mut self, game: i64) -> Result<&Played> {
        if self.replayed.len() >= REPLAYED_GAMES {
            self.replayed.clear();
        }
        match self.replayed.entry(game) {
            Entry::Occupied(known) => Ok(known.into_mut()),
            Entry::Vacant(room) => Ok(room.insert(played(self.db, game, self.plies)?)),
        }
    }

    pub(super) fn add(&mut self, key: u64, game: u32) -> Result<()> {
        self.buckets.add(listed_as(key), game)
    }

    pub(super) fn remove(&mut self, key: u64, game: u32) -> Result<bool> {
        self.buckets.remove(listed_as(key), game)
    }

    pub(super) fn finish(self) -> Result<()> {
        self.buckets.finish()
    }
}

pub(super) fn packed(db: &Connection) -> Result<bool> {
    db.query_row("SELECT NOT EXISTS (SELECT 1 FROM lone)", [], |row| {
        row.get(0)
    })
    .sql()
}

pub(super) fn pack(db: &Connection) -> Result<()> {
    if packed(db)? {
        return Ok(());
    }
    sql::transaction(db, || {
        let mut buckets = Buckets::new(db, Table::LoneGames);
        let mut select = db
            .prepare("SELECT key, game FROM lone ORDER BY key")
            .sql()?;
        let mut rows = select.query([]).sql()?;
        while let Some(row) = rows.next().sql()? {
            let key = row.get::<_, i64>(0).sql()? as u64;
            if let Ok(game) = u32::try_from(row.get::<_, i64>(1).sql()?) {
                buckets.add(listed_as(key), game)?;
            }
        }
        buckets.finish()?;
        db.execute_batch("DELETE FROM lone").sql()
    })?;
    db.execute_batch("VACUUM").ok();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{GAMES, random_line};
    use super::super::{edit, interest, schema, tree, write_database};
    use super::*;
    use kchess_testkit::random;

    fn positions(db: &Connection) -> Vec<(u64, u16, i64)> {
        let plies = indexed_plies(db).unwrap();
        let mut select = db
            .prepare("SELECT id, fen, moves FROM games WHERE result IS NOT NULL")
            .unwrap();
        let games: Vec<(i64, Option<String>, Vec<u8>)> = select
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .map(|row| row.unwrap())
            .collect();
        let mut played = Vec::new();
        for (id, fen, code) in games {
            let start = gamedb::start_of(fen.as_deref()).unwrap();
            gamedb::walk_line(&start, code.get(..plies).unwrap_or(&code), |pos, m| {
                played.push((gamedb::position_key(pos), gamedb::pack_move(m), id));
                true
            });
        }
        played.sort_unstable();
        played
    }

    fn answers(path: &std::path::Path) -> Vec<Vec<tree::TreeMove>> {
        let db = schema::open_read(path).unwrap();
        let mut keys: Vec<u64> = positions(&db).into_iter().map(|(key, ..)| key).collect();
        keys.dedup();
        keys.into_iter()
            .map(|key| tree::moves(&db, key).unwrap())
            .collect()
    }

    #[test]
    fn a_file_an_earlier_release_wrote_answers_alike_before_and_after_it_is_packed() {
        random::check(3, |rng| {
            let profile = tempfile::tempdir().unwrap();
            let mut pgn = GAMES.to_string();
            for game in 0..20 {
                pgn += &format!("[White \"P{game}\"]\n[Black \"Q\"]\n[Result \"1-0\"]\n\n");
                pgn += &random_line(rng, 50, 30);
                pgn += " 1-0\n\n";
            }
            let id = write_database(profile.path(), "Old", &pgn).unwrap();
            let path = profile.path().join("databases").join(format!("{id}.kdb"));
            let packed_answers = answers(&path);
            assert!(packed_answers.iter().all(|moves| !moves.is_empty()));
            {
                let db = Connection::open(&path).unwrap();
                let mut counted: std::collections::HashMap<(u64, u16), Vec<i64>> =
                    std::collections::HashMap::new();
                for (key, mv, game) in positions(&db) {
                    counted.entry((key, mv)).or_default().push(game);
                }
                for ((key, mv), games) in counted {
                    if let [game] = games[..] {
                        db.execute(
                            "INSERT INTO lone VALUES (?1, ?2, ?3)",
                            rusqlite::params![key as i64, mv, game],
                        )
                        .unwrap();
                    }
                }
                db.execute_batch(
                    "DROP TABLE lone_games;
                     DROP TRIGGER interest_of_a_deleted_game;
                     DROP TABLE interest;
                     ALTER TABLE meta DROP COLUMN interest_built;
                     PRAGMA user_version = 5;",
                )
                .unwrap();
            }
            assert_eq!(answers(&path), packed_answers, "read as it is");
            schema::upgrade(&path).unwrap();
            let db = schema::open_read(&path).unwrap();
            assert!(packed(&db).unwrap());
            assert!(interest::built(&db).unwrap());
            drop(db);
            assert_eq!(answers(&path), packed_answers, "read once packed");
            let folder = path.parent().unwrap();
            let quiet = &mut crate::gamedb::Quiet;
            for game in [1, 4, 9] {
                edit::remove(&path, folder, &[game], 4_096, quiet).unwrap();
            }
            let left = answers(&path);
            let db = schema::open_write(&path).unwrap();
            let rebuild = || edit::reindex(&db, folder, schema::INDEX_DEPTH, 4_096, quiet);
            sql::transaction(&db, rebuild).unwrap();
            assert_eq!(answers(&path), left, "after removals and rebuilt");
        });
    }
}
