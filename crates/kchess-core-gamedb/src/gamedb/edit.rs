use std::io::Write;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use rusqlite::{Connection, params};

use super::deep::{self, DeepBuilder};
use super::import::{self, Count, Watch};
use super::prepare::Passed;
use super::tree::{Stats, TreeBuilder};
use super::{explore, recount, schema, search};
use crate::store::sql::{Sql as _, transaction};
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::GameDbQueryFields;
use kchess_domain::gamedb;
use kchess_domain::result::GameResult;

pub enum Into {
    Existing(String),
    New(String),
}

pub enum Selection {
    Games(Vec<u64>),
    Search(Box<GameDbQueryFields>),
    Duplicates,
}

pub(crate) fn selected(
    db: &Connection,
    selection: &Selection,
    stop: &AtomicBool,
) -> Result<Vec<i64>> {
    match selection {
        Selection::Games(ids) => {
            let visible = search::visible(db)?;
            let mut exists = db
                .prepare_cached("SELECT 1 FROM games WHERE id = ?1 AND import_id <= ?2")
                .sql()?;
            let mut held = Vec::with_capacity(ids.len());
            for &id in ids {
                let id = i64::try_from(id).unwrap_or(i64::MAX);
                if exists.exists(params![id, visible]).sql()? {
                    held.push(id);
                }
            }
            Ok(held)
        }
        Selection::Search(query) if query.position.is_some() || super::scan::deep(query) => {
            explore::ids_at(db, query, stop)
        }
        Selection::Search(query) => search::ids(db, query),
        Selection::Duplicates => duplicates(db, stop),
    }
}

pub(crate) fn duplicates(db: &Connection, stop: &AtomicBool) -> Result<Vec<i64>> {
    let visible = search::visible(db)?;
    let mut games = db
        .prepare(
            "SELECT g.id FROM games g
             WHERE g.import_id <= ?1 AND EXISTS (
               SELECT 1 FROM games o
               WHERE o.white = g.white AND o.date_key = g.date_key AND o.id < g.id
                 AND o.import_id <= ?1 AND o.black = g.black AND o.result IS g.result
                 AND o.fen IS g.fen AND o.plies = g.plies AND o.moves = g.moves)
             ORDER BY g.id",
        )
        .sql()?;
    let mut rows = games.query([visible]).sql()?;
    let mut ids = Vec::new();
    let mut read = 0u64;
    while let Some(row) = rows.next().sql()? {
        ids.push(row.get(0).sql()?);
        read += 1;
        if read.is_multiple_of(10_000) && stop.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(CoreError::aborted(kchess_contracts::said::CANCELLED_2));
        }
    }
    Ok(ids)
}

pub(crate) fn write_pgn(
    db: &Connection,
    ids: &[i64],
    out: &mut impl Write,
    cancelled: &dyn Fn() -> bool,
) -> Result<u64> {
    let mut written = 0u64;
    for (index, &id) in ids.iter().enumerate() {
        if index % 1_000 == 0 && cancelled() {
            return Err(CoreError::aborted(kchess_contracts::said::CANCELLED_2));
        }
        let Some(stored) = search::stored(db, id as u64)? else {
            continue;
        };
        let Some(pgn) = gamedb::pgn_of(&stored) else {
            continue;
        };
        out.write_all(pgn.trim_end().as_bytes())
            .and_then(|()| out.write_all(b"\n\n"))
            .map_err(|cause| {
                CoreError::caused_by(kchess_contracts::said::COULD_NOT_WRITE_THE_GAMES, cause)
            })?;
        written += 1;
    }
    out.flush().map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_WRITE_THE_GAMES, cause)
    })?;
    Ok(written)
}

pub(crate) fn remove(
    file: &Path,
    dir: &Path,
    ids: &[i64],
    capacity: usize,
    watch: &mut dyn Watch,
) -> Result<u64> {
    let db = schema::open_write(file)?;
    transaction(&db, || remove_within(&db, dir, ids, capacity, watch))
}

pub(crate) fn swap(
    db: &Connection,
    dir: &Path,
    (import, count): (i64, Count),
    (tree, deep): (TreeBuilder, DeepBuilder),
    old: i64,
    watch: &mut dyn Watch,
) -> Result<()> {
    if count.games == 0 {
        return Err(CoreError::new(
            kchess_contracts::said::NO_GAME_COULD_BE_READ_FROM_THAT,
        ));
    }
    if watch.cancelled() {
        return Err(CoreError::aborted(kchess_contracts::said::CANCELLED_2));
    }
    transaction(db, || {
        tree.write(db, true, &|| watch.cancelled())?;
        deep.write(db, &|| watch.cancelled())?;
        import::mark_finished(db, import, count)?;
        remove_within(db, dir, &[old], super::TREE_ROWS, watch).map(drop)
    })
}

pub(super) fn remove_within(
    db: &Connection,
    dir: &Path,
    ids: &[i64],
    capacity: usize,
    watch: &mut dyn Watch,
) -> Result<u64> {
    let depth: u32 = db
        .query_row("SELECT index_depth FROM meta WHERE id = 1", [], |row| {
            row.get(0)
        })
        .sql()?;
    let mut removed = 0u64;
    db.execute_batch(
        "DELETE FROM games WHERE import_id IN
               (SELECT id FROM imports WHERE finished_at IS NULL);
             DELETE FROM imports WHERE finished_at IS NULL;",
    )
    .sql()?;
    let few = ids.len() <= recount::FEW_GAMES;
    let gone = if few {
        recount::gone(db, ids, depth)?
    } else {
        Vec::new()
    };
    {
        let mut uncount = db
            .prepare_cached(
                "UPDATE imports SET games = games - 1
                     WHERE games > 0 AND id = (SELECT import_id FROM games WHERE id = ?1)",
            )
            .sql()?;
        let mut delete = db.prepare_cached("DELETE FROM games WHERE id = ?1").sql()?;
        for &id in ids {
            uncount.execute([id]).sql()?;
            removed += delete.execute([id]).sql()? as u64;
        }
    }
    db.execute_batch(
        "DELETE FROM players WHERE id NOT IN
               (SELECT white FROM games UNION SELECT black FROM games);
             DELETE FROM player_words WHERE id NOT IN (SELECT id FROM players);
             DELETE FROM events WHERE id NOT IN
               (SELECT event FROM games WHERE event IS NOT NULL);
             DELETE FROM event_words WHERE id NOT IN (SELECT id FROM events);",
    )
    .sql()?;
    if few {
        recount::without(db, &gone, depth, watch)?;
    } else {
        reindex(db, dir, depth, capacity, watch)?;
    }
    db.execute(
        "UPDATE meta SET updated_at = ?1, deep_built = 1 WHERE id = 1",
        [crate::time::now_ms()],
    )
    .sql()?;
    Ok(removed)
}

pub(super) fn reindex(
    db: &Connection,
    dir: &Path,
    depth: u32,
    capacity: usize,
    watch: &mut dyn Watch,
) -> Result<()> {
    db.execute_batch("DELETE FROM tree; DELETE FROM lone_games; DELETE FROM deep;")
        .sql()?;
    let mut tree = TreeBuilder::new(dir, capacity)?;
    let mut deep = DeepBuilder::new(dir, deep::CAPACITY)?;
    let mut count = Count::default();
    {
        let mut games = db
            .prepare("SELECT id, result, rating, date_key, fen, moves FROM games ORDER BY id")
            .sql()?;
        let mut rows = games.query([]).sql()?;
        while let Some(row) = rows.next().sql()? {
            let fen: Option<String> = row.get(4).sql()?;
            let moves: Vec<u8> = row.get(5).sql()?;
            let rating: Option<i64> = row.get(2).sql()?;
            let date: i64 = row.get(3).sql()?;
            let id: i64 = row.get(0).sql()?;
            let outcome = GameResult::from_score(row.get(1).sql()?);
            let rating = rating.and_then(|rating| u16::try_from(rating).ok());
            let stats = Stats::of(id, outcome, rating, u32::try_from(date).unwrap_or(0));
            Passed::of(outcome, fen.as_deref(), &moves, depth)
                .index(&mut tree, &mut deep, id, &stats)?;
            count.games += 1;
            if count.games.is_multiple_of(5_000) {
                if watch.cancelled() {
                    return Err(CoreError::aborted(kchess_contracts::said::CANCELLED_2));
                }
                watch.indexing(count);
            }
        }
    }
    watch.indexing(count);
    tree.write(db, false, &|| watch.cancelled())?;
    deep.write(db, &|| watch.cancelled())?;
    Ok(())
}
