use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension as _, params};

use super::deep::{self, DeepBuilder};
use super::import::{self, Count, Filled, Names, Target, Watch};
use super::prepare::{self, Ready};
use super::tree::TreeBuilder;
use super::{FEW_ROWS, edit, recount, schema, search};
use crate::store::own_games::{self, Key, Source, Version};
use crate::store::sql::{self, Sql as _, batched};
use kchess_contracts::error::{CoreError, Result};

const WRITTEN_AS: &str = "own-games 3";
const GAMES_PER_COMMIT: u64 = 5_000;
const TREE_ROWS: usize = 229_376;
pub(super) const MOST_CHANGED: usize = recount::FEW_GAMES;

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
    text INTEGER NOT NULL,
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
    text: i64,
    first: i64,
    games: i64,
    skipped: i64,
}

impl Kept {
    fn put(&self, db: &Connection) -> Result<()> {
        db.prepare_cached(
            "INSERT OR REPLACE INTO own_sources VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )
        .sql()?
        .execute(params![
            self.key.played,
            self.key.account,
            self.key.id,
            self.version.at,
            self.version.mark,
            self.text,
            self.first,
            self.games,
            self.skipped,
        ])
        .sql()?;
        Ok(())
    }

    fn of(db: &Connection, key: &Key) -> Result<Option<Kept>> {
        db.prepare_cached(
            "SELECT at, mark, text, first, games, skipped FROM own_sources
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
                text: row.get(2)?,
                first: row.get(3)?,
                games: row.get(4)?,
                skipped: row.get(5)?,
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
                text: own_games::digest(&source.text),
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

pub(super) fn can_follow(file: &Path) -> Result<bool> {
    follows(&schema::open_read(file)?)
}

fn follows(db: &Connection) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'own_sources_in_order')
           AND (SELECT file FROM imports WHERE finished_at IS NOT NULL ORDER BY id DESC LIMIT 1)
             IS ?1",
        [WRITTEN_AS],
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

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Followed {
    Same,
    Changed { games: u64 },
    NoRoom,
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
    let mut moved: Vec<Kept> = Vec::new();
    for (key, source) in changed {
        let kept = Kept::of(&db, &key)?;
        match (kept, source) {
            (Some(kept), Some(source)) if kept.text == own_games::digest(&source.text) => {
                if kept.version != source.version {
                    moved.push(Kept {
                        version: source.version,
                        ..kept
                    });
                }
            }
            (kept, source) => {
                gone.extend(kept);
                read.extend(source);
            }
        }
    }
    if gone.is_empty() && read.is_empty() && moved.is_empty() {
        return Ok(Followed::Same);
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
    let mut room = true;
    let followed = sql::transaction(&db, || {
        let mut out_of_order = false;
        for source in &moved {
            source.put(&db)?;
        }
        for source in &moved {
            out_of_order |= source.games > 0 && !in_its_place(&db, source)?;
        }
        if out_of_order {
            room = false;
            return Err(stopped());
        }
        let touched = gone.iter().chain(new.iter().map(|new| &new.kept));
        if touched.map(|source| source.games).sum::<i64>() == 0 {
            replace_sources(&db, import, &gone, &new)?;
            return Ok(Followed::Same);
        }
        let ids: Vec<i64> = gone
            .iter()
            .flat_map(|source| source.first..source.first + source.games)
            .collect();
        if !ids.is_empty() {
            edit::remove_within(&db, dir, &ids, TREE_ROWS, watch)?;
        }
        for source in &gone {
            forget(&db, &source.key)?;
        }
        if !place(&db, &mut new)? {
            room = false;
            return Err(stopped());
        }
        add(&db, dir, import, &new, watch)?;
        replace_sources(&db, import, &gone, &new)?;
        let games: i64 = db
            .query_row("SELECT games FROM imports WHERE id = ?1", [import], |row| {
                row.get(0)
            })
            .sql()?;
        db.execute(
            "UPDATE meta SET updated_at = ?1 WHERE id = 1",
            [crate::time::now_ms()],
        )
        .sql()?;
        if watch.cancelled() {
            return Err(stopped());
        }
        Ok(Followed::Changed {
            games: games.max(0) as u64,
        })
    });
    if room { followed } else { Ok(Followed::NoRoom) }
}

fn forget(db: &Connection, key: &Key) -> Result<()> {
    db.prepare_cached("DELETE FROM own_sources WHERE played = ?1 AND account = ?2 AND id = ?3")
        .sql()?
        .execute(params![key.played, key.account, key.id])
        .sql()?;
    Ok(())
}

fn replace_sources(db: &Connection, import: i64, gone: &[Kept], new: &[Parsed]) -> Result<()> {
    let skipped = |sources: &mut dyn Iterator<Item = &Kept>| -> i64 {
        sources.map(|source| source.skipped).sum()
    };
    for source in gone {
        forget(db, &source.key)?;
    }
    for source in new {
        source.kept.put(db)?;
    }
    let more = skipped(&mut new.iter().map(|new| &new.kept)) - skipped(&mut gone.iter());
    db.execute(
        "UPDATE imports SET skipped = skipped + ?2 WHERE id = ?1",
        [import, more],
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
    let mut added = 0;
    for Parsed { kept, games } in new {
        for (id, ready) in (kept.first..).zip(games) {
            let stats =
                import::insert_game(db, (import, Some(id)), ready, &mut players, &mut events)?;
            ready.passed.index(&mut tree, &mut deep, id, &stats)?;
            added += 1;
        }
    }
    if added == 0 {
        return Ok(());
    }
    tree.write(db, true, &|| watch.cancelled())?;
    deep.write(db, &|| watch.cancelled())?;
    db.execute(
        "UPDATE imports SET games = games + ?2 WHERE id = ?1",
        [import, added],
    )
    .sql()?;
    Ok(())
}

fn before(db: &Connection, source: &Kept) -> Result<Option<i64>> {
    neighbour(
        db,
        source,
        "SELECT first + games - 1 FROM own_sources
         WHERE games > 0 AND (played, at, account, id) < (?1, ?2, ?3, ?4)
         ORDER BY played DESC, at DESC, account DESC, id DESC LIMIT 1",
    )
}

fn after(db: &Connection, source: &Kept) -> Result<Option<i64>> {
    neighbour(
        db,
        source,
        "SELECT first FROM own_sources
         WHERE games > 0 AND (played, at, account, id) > (?1, ?2, ?3, ?4)
         ORDER BY played, at, account, id LIMIT 1",
    )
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

fn in_its_place(db: &Connection, source: &Kept) -> Result<bool> {
    let last = source.first + source.games - 1;
    Ok(
        before(db, source)?.is_none_or(|before| before < source.first)
            && after(db, source)?.is_none_or(|after| last < after),
    )
}

fn place(db: &Connection, new: &mut [Parsed]) -> Result<bool> {
    new.sort_unstable_by(|a, b| {
        let order = |parsed: &Parsed| (parsed.kept.key.played, parsed.kept.version.at);
        order(a)
            .cmp(&order(b))
            .then_with(|| a.kept.key.cmp(&b.kept.key))
    });
    let mut placed: Vec<(Option<i64>, &mut Kept)> = Vec::with_capacity(new.len());
    for parsed in new.iter_mut().filter(|parsed| parsed.kept.games > 0) {
        placed.push((after(db, &parsed.kept)?, &mut parsed.kept));
    }
    for together in placed.chunk_by_mut(|a, b| a.0 == b.0) {
        let Some((next, first)) = together.first() else {
            continue;
        };
        let (previous, next) = (before(db, first)?, *next);
        let games: i64 = together.iter().map(|(_, kept)| kept.games).sum();
        let gaps = together.len() as i64 + 1;
        let step = |room: i64| (room / gaps).min(ID_STEP - 1);
        let (mut at, step) = match (previous, next) {
            (Some(previous), Some(next)) => (previous, step(next - previous - 1 - games)),
            (Some(previous), None) => (previous, ID_STEP - 1),
            (None, Some(next)) => {
                let step = step(next - 1 - games);
                (next - games - gaps * step - 1, step)
            }
            (None, None) => (ROOM_FOR_EARLIER_GAMES, ID_STEP - 1),
        };
        let fits = next.is_none_or(|next| next - at > games);
        for (_, kept) in together {
            kept.first = at + 1 + step;
            at = kept.first + kept.games - 1;
        }
        if !fits || step < 0 || u32::try_from(at).is_err() {
            return Ok(false);
        }
    }
    Ok(true)
}
