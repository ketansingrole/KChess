use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension as _, params};

use super::deep::{self, DeepBuilder};
use super::import::{self, Count, Filled, Names, Target, Watch};
use super::prepare::{self, Ready};
use super::tree::TreeBuilder;
use super::{FEW_ROWS, edit, recount, schema, search};
use crate::store::own_games::{Key, Source, Version};
use crate::store::sql::{self, Sql as _, batched};
use kchess_contracts::error::{CoreError, Result};

const WRITTEN_AS: &str = "own-games 3";
const GAMES_PER_COMMIT: u64 = 5_000;
const TREE_ROWS: usize = 229_376;
pub(super) const MOST_CHANGED: usize = recount::FEW_GAMES;

const WRITTEN_AFRESH_EVERY_MS: i64 = 7 * 24 * 60 * 60 * 1_000;

const ID_STEP: i64 = 16;
const ROOM_FOR_EARLIER_GAMES: i64 = 1 << 20;
const LAST_ID_TO_COUNT_ON_FROM: i64 = 1 << 31;
const LEAST_ROOM_BEFORE_PLAYED: i64 = 1_024 * ID_STEP;

const TABLES: &str = "
  CREATE TABLE IF NOT EXISTS own_sources (
    played INTEGER NOT NULL,
    account TEXT NOT NULL,
    id TEXT NOT NULL,
    at INTEGER NOT NULL,
    mark INTEGER NOT NULL,
    first INTEGER NOT NULL,
    games INTEGER NOT NULL,
    skipped INTEGER NOT NULL,
    PRIMARY KEY (played, account, id)
  ) WITHOUT ROWID;
  CREATE INDEX IF NOT EXISTS own_sources_in_order
    ON own_sources (played, at, account, id, first, games) WHERE games > 0;";

#[derive(Clone, Debug)]
struct Kept {
    key: Key,
    version: Version,
    first: i64,
    games: i64,
    skipped: i64,
}

impl Kept {
    fn put(&self, db: &Connection) -> Result<()> {
        db.prepare_cached(
            "INSERT OR REPLACE INTO own_sources VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .sql()?
        .execute(params![
            self.key.played,
            self.key.account,
            self.key.id,
            self.version.at,
            self.version.mark,
            self.first,
            self.games,
            self.skipped,
        ])
        .sql()?;
        Ok(())
    }

    fn of(db: &Connection, key: &Key) -> Result<Option<Kept>> {
        db.prepare_cached(
            "SELECT at, mark, first, games, skipped FROM own_sources
             WHERE played = ?1 AND account = ?2 AND id = ?3",
        )
        .sql()?
        .query_row(params![key.played, key.account, key.id], |row| {
            Ok(Kept {
                key: key.clone(),
                version: Version {
                    at: row.get(0)?,
                    mark: row.get(1)?,
                },
                first: row.get(2)?,
                games: row.get(3)?,
                skipped: row.get(4)?,
            })
        })
        .optional()
        .sql()
    }
}

struct Parsed {
    kept: Kept,
    games: Vec<Ready>,
}

impl Parsed {
    fn of(source: Source, depth: u32) -> Parsed {
        let mut games = Vec::new();
        let mut skipped = 0;
        for ready in prepare::games_of(&source.text, depth) {
            match ready {
                Some(ready) => games.push(ready),
                None => skipped += 1,
            }
        }
        Parsed {
            kept: Kept {
                key: source.key,
                version: source.version,
                first: 0,
                games: games.len() as i64,
                skipped,
            },
            games,
        }
    }
}

fn weighed<E>(source: std::result::Result<Source, E>) -> std::result::Result<(Source, u64), E> {
    source.map(|source| {
        let bytes = source.text.len() as u64;
        (source, bytes)
    })
}

pub(super) fn versions(file: &Path) -> Result<Option<HashMap<Key, Version>>> {
    let db = schema::open_read(file)?;
    if !follows(&db)? {
        return Ok(None);
    }
    let mut select = db
        .prepare("SELECT played, account, id, at, mark FROM own_sources")
        .sql()?;
    select
        .query_map([], |row| {
            let key = Key {
                played: row.get(0)?,
                account: row.get(1)?,
                id: row.get(2)?,
            };
            let version = Version {
                at: row.get(3)?,
                mark: row.get(4)?,
            };
            Ok((key, version))
        })
        .sql()?
        .collect::<rusqlite::Result<_>>()
        .sql()
        .map(Some)
}

fn follows(db: &Connection) -> Result<bool> {
    let now = crate::time::now_ms();
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'own_sources_in_order')
           AND (SELECT file IS ?1 AND started_at BETWEEN ?2 AND ?3 FROM imports
             WHERE finished_at IS NOT NULL ORDER BY id DESC LIMIT 1) IS 1",
        params![WRITTEN_AS, now - WRITTEN_AFRESH_EVERY_MS, now],
        |row| row.get(0),
    )
    .sql()
}

pub(super) fn write_afresh(
    target: &Target,
    dir: &Path,
    watch: &mut dyn Watch,
    sources: impl Iterator<Item = Result<Source>> + Send,
) -> Result<Count> {
    import::write_into(
        target,
        Some(WRITTEN_AS),
        dir,
        watch,
        |db, import, depth, watch| {
            let mut tree = TreeBuilder::new(dir, TREE_ROWS)?;
            let mut deep = DeepBuilder::new(dir, deep::CAPACITY)?;
            let (mut players, mut events) = (Names::players(), Names::events());
            let mut count = Count::default();
            let mut kept: Vec<Kept> = Vec::new();
            let start = first_id(db)?;
            let mut next = start;
            batched(db, GAMES_PER_COMMIT, |batches| {
                prepare::in_order(
                    sources.map(weighed),
                    |source| Parsed::of(source, depth),
                    |parsed| {
                        let Parsed {
                            kept: mut source,
                            games,
                        } = parsed;
                        let turns_to_played = source.key.played
                            && kept.last().is_some_and(|before| !before.key.played);
                        if turns_to_played {
                            next += LEAST_ROOM_BEFORE_PLAYED.max((next - start) / 4);
                        }
                        source.first = next;
                        next += ID_STEP.max(source.games + 1);
                        for (id, ready) in (source.first..).zip(&games) {
                            batches.write(|| {
                                let stats = import::insert_game(
                                    db,
                                    (import, Some(id)),
                                    ready,
                                    &mut players,
                                    &mut events,
                                )?;
                                ready.passed.index(&mut tree, &mut deep, id, &stats)
                            })?;
                        }
                        count.games += source.games as u64;
                        count.skipped += source.skipped as u64;
                        kept.push(source);
                        if kept.len().is_multiple_of(1_000) && watch.cancelled() {
                            return Err(stopped());
                        }
                        Ok(())
                    },
                )
            })?;
            Ok(Filled {
                count,
                tree,
                deep,
                with_it: Some(Box::new(move |db| {
                    db.execute_batch(TABLES).sql()?;
                    db.execute("DELETE FROM own_sources", []).sql()?;
                    kept.sort_unstable_by(|a, b| a.key.cmp(&b.key));
                    kept.iter().try_for_each(|source| source.put(db))
                })),
            })
        },
    )
}

fn stopped() -> CoreError {
    CoreError::new(kchess_contracts::said::IMPORT_CANCELLED)
}

fn first_id(db: &Connection) -> Result<i64> {
    let last: i64 = db
        .query_row("SELECT COALESCE(MAX(id), 0) FROM games", [], |row| {
            row.get(0)
        })
        .sql()?;
    Ok(if last < LAST_ID_TO_COUNT_ON_FROM {
        last + ROOM_FOR_EARLIER_GAMES
    } else {
        ROOM_FOR_EARLIER_GAMES
    })
}

pub(super) enum Followed {
    Changed { games: u64 },
    Unable,
}

pub(super) fn follow(
    file: &Path,
    dir: &Path,
    changed: Vec<(Key, Option<Source>)>,
    watch: &mut dyn Watch,
) -> Result<Followed> {
    let db = schema::open_write(file)?;
    let import = search::visible(&db)?;
    let depth: u32 = db
        .query_row("SELECT index_depth FROM meta WHERE id = 1", [], |row| {
            row.get(0)
        })
        .sql()?;
    let mut gone: Vec<Kept> = Vec::new();
    let mut read: Vec<Source> = Vec::new();
    for (key, source) in changed {
        gone.extend(Kept::of(&db, &key)?);
        read.extend(source);
    }
    let mut new: Vec<Parsed> = Vec::with_capacity(read.len());
    prepare::in_order(
        read.into_iter().map(Ok::<_, CoreError>).map(weighed),
        |source| Parsed::of(source, depth),
        |parsed| {
            new.push(parsed);
            Ok(())
        },
    )?;
    let mut able = true;
    let followed = sql::transaction(&db, || {
        take_out(&db, dir, import, &gone, watch)?;
        able = place(&db, &mut new)? && {
            add(&db, dir, import, &new, watch)?;
            adds_up(&db, import)?
        };
        if !able || watch.cancelled() {
            return Err(stopped());
        }
        db.execute(
            "UPDATE meta SET updated_at = ?1 WHERE id = 1",
            [crate::time::now_ms()],
        )
        .sql()?;
        let games: i64 = db
            .query_row("SELECT COUNT(*) FROM games", [], |row| row.get(0))
            .sql()?;
        Ok(Followed::Changed {
            games: games.max(0) as u64,
        })
    });
    if able { followed } else { Ok(Followed::Unable) }
}

fn take_out(
    db: &Connection,
    dir: &Path,
    import: i64,
    gone: &[Kept],
    watch: &mut dyn Watch,
) -> Result<()> {
    let ids: Vec<i64> = gone
        .iter()
        .flat_map(|source| source.first..source.first + source.games)
        .collect();
    if !ids.is_empty() {
        edit::remove_within(db, dir, &ids, TREE_ROWS, watch)?;
    }
    let mut forget = db
        .prepare("DELETE FROM own_sources WHERE played = ?1 AND account = ?2 AND id = ?3")
        .sql()?;
    for Kept { key, .. } in gone {
        forget
            .execute(params![key.played, key.account, key.id])
            .sql()?;
    }
    let skipped: i64 = gone.iter().map(|source| source.skipped).sum();
    db.execute(
        "UPDATE imports SET skipped = skipped - ?2 WHERE id = ?1",
        [import, skipped],
    )
    .sql()?;
    Ok(())
}

fn add(
    db: &Connection,
    dir: &Path,
    import: i64,
    new: &[Parsed],
    watch: &mut dyn Watch,
) -> Result<()> {
    let mut tree = TreeBuilder::new(dir, FEW_ROWS)?;
    let mut deep = DeepBuilder::new(dir, deep::CAPACITY)?;
    let (mut players, mut events) = (Names::players(), Names::events());
    let (mut added, mut skipped) = (0, 0);
    for Parsed { kept, games } in new {
        for (id, ready) in (kept.first..).zip(games) {
            let stats =
                import::insert_game(db, (import, Some(id)), ready, &mut players, &mut events)?;
            ready.passed.index(&mut tree, &mut deep, id, &stats)?;
        }
        added += kept.games;
        skipped += kept.skipped;
    }
    tree.write(db, true, &|| watch.cancelled())?;
    deep.write(db, &|| watch.cancelled())?;
    db.execute(
        "UPDATE imports SET games = games + ?2, skipped = skipped + ?3 WHERE id = ?1",
        [import, added, skipped],
    )
    .sql()?;
    Ok(())
}

fn adds_up(db: &Connection, import: i64) -> Result<bool> {
    db.query_row(
        "SELECT (SELECT COUNT(*) FROM games) = games
             AND (SELECT TOTAL(games) FROM own_sources WHERE games > 0) = games
           FROM imports WHERE id = ?1",
        [import],
        |row| row.get(0),
    )
    .sql()
}

fn neighbour(db: &Connection, source: &Kept, sql: &str) -> Result<Option<i64>> {
    let Key {
        played,
        account,
        id,
    } = &source.key;
    db.prepare_cached(sql)
        .sql()?
        .query_row(params![played, source.version.at, account, id], |row| {
            row.get(0)
        })
        .optional()
        .sql()
}

fn place(db: &Connection, new: &mut [Parsed]) -> Result<bool> {
    new.sort_by_cached_key(|parsed| {
        let Kept { key, version, .. } = &parsed.kept;
        (key.played, version.at, key.clone())
    });
    for Parsed { kept, .. } in new {
        if kept.games > 0 {
            let before = neighbour(
                db,
                kept,
                "SELECT first + games - 1 FROM own_sources
                 WHERE games > 0 AND (played, at, account, id) < (?1, ?2, ?3, ?4)
                 ORDER BY played DESC, at DESC, account DESC, id DESC LIMIT 1",
            )?;
            let after = neighbour(
                db,
                kept,
                "SELECT first FROM own_sources
                 WHERE games > 0 AND (played, at, account, id) > (?1, ?2, ?3, ?4)
                 ORDER BY played, at, account, id LIMIT 1",
            )?;
            kept.first = match (before, after) {
                (Some(before), Some(after)) => before + ID_STEP.min((after - before) / 2),
                (Some(before), None) => before + ID_STEP,
                (None, Some(after)) => after - ID_STEP - kept.games,
                (None, None) => ROOM_FOR_EARLIER_GAMES,
            };
            let last = kept.first + kept.games - 1;
            if kept.first <= before.unwrap_or(0)
                || after.is_some_and(|after| after <= last)
                || u32::try_from(last).is_err()
            {
                return Ok(false);
            }
        }
        kept.put(db)?;
    }
    Ok(true)
}
