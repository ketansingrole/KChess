use kchess_contracts::types::{AccountStorage, Keyed, UsageCell, UsageReport};
use rusqlite::{Connection, params};

use super::StoreContext;
use super::games::EXPORTED_GAME_CACHE;
use super::sql::{Sql as _, transaction};
use crate::time::now_ms;
use kchess_contracts::error::Result;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UsageRow {
    pub account: String,
    pub kind: String,
    pub requests: i64,
    pub bytes_in: i64,
}

pub(crate) fn flush_usage(db: &Connection, rows: &[UsageRow]) -> Result<()> {
    transaction(db, || {
        let now = now_ms();
        for row in rows {
            db.execute(
                "INSERT INTO usage (account, kind, requests, bytesIn, since) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(account, kind) DO UPDATE SET requests = requests + excluded.requests, bytesIn = bytesIn + excluded.bytesIn",
                params![row.account, row.kind, row.requests, row.bytes_in, now],
            )
            .sql()?;
        }
        Ok(())
    })
}

pub(crate) fn reset_usage(db: &Connection) -> Result<()> {
    db.execute("DELETE FROM usage", []).sql()?;
    Ok(())
}

#[doc(hidden)]
pub fn usage_report(ctx: &StoreContext) -> Result<UsageReport> {
    let db = ctx.db;
    let mut report = UsageReport::default();

    let mut statement = db
        .prepare("SELECT account, kind, requests, bytesIn, since FROM usage")
        .sql()?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })
        .sql()?;
    for row in rows {
        let (account, kind, requests, bytes_in, started) = row.sql()?;
        let entry = report.accounts.entry(&account);
        *entry.by_kind.entry(&kind) = UsageCell { requests, bytes_in };
        entry.total.requests += requests;
        entry.total.bytes_in += bytes_in;
        let started = started as f64;
        report.since = Some(report.since.map_or(started, |since| since.min(started)));
    }
    Ok(report)
}

#[doc(hidden)]
pub fn accounts_storage(ctx: &StoreContext) -> Result<Keyed<AccountStorage>> {
    let mut storage = Keyed::<AccountStorage>::default();
    for (account, games, bytes) in game_storage(ctx)? {
        *storage.entry(&account.to_lowercase()) = AccountStorage {
            games,
            bytes,
            cache_bytes: 0,
        };
    }

    let mut statement = ctx
        .db
        .prepare("SELECT key, LENGTH(value) AS bytes FROM api_cache")
        .sql()?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .sql()?;
    for row in rows {
        let (key, bytes) = row.sql()?;
        let account = match key.split_once(':') {
            Some((account, _)) if !key.starts_with(EXPORTED_GAME_CACHE) => account,
            _ => "",
        };
        storage.entry(account).cache_bytes += bytes;
    }
    Ok(storage)
}

pub(crate) struct Measuring {
    began: super::Stamp,
    last_row: i64,
    totals: Vec<(String, i64, i64)>,
}

pub(crate) fn measure_some_games(
    ctx: &StoreContext,
    so_far: Option<Measuring>,
    mut enough: impl FnMut() -> bool,
) -> Result<Option<Measuring>> {
    if ctx.cache.storage(ctx.db).is_some() {
        return Ok(None);
    }
    let now = ctx.cache.changes.stamp(ctx.db, super::Area::Games);
    let mut measuring = so_far.unwrap_or_else(|| Measuring {
        began: now,
        last_row: i64::MIN,
        totals: Vec::new(),
    });
    let mut statement = ctx
        .db
        .prepare_cached(&format!(
            "SELECT rowid, account, {GAME_BYTES} FROM games NOT INDEXED
             WHERE rowid > ?1 ORDER BY rowid"
        ))
        .sql()?;
    let mut rows = statement.query([measuring.last_row]).sql()?;
    while let Some(row) = rows.next().sql()? {
        measuring.last_row = row.get(0).sql()?;
        let account = row.get_ref(1).sql()?.as_str().map_err(Into::into).sql()?;
        let bytes: i64 = row.get(2).sql()?;
        let known = measuring
            .totals
            .iter_mut()
            .find(|(name, ..)| name.eq_ignore_ascii_case(account));
        match known {
            Some((_, games, stored)) => {
                *games += 1;
                *stored += bytes;
            }
            None => {
                measuring.totals.push((account.to_string(), 1, bytes));
            }
        }
        if enough() {
            return Ok(Some(measuring));
        }
    }
    if measuring.began == now {
        ctx.cache.remember_storage(ctx.db, &measuring.totals);
    }
    Ok(None)
}

const GAME_BYTES: &str = "octet_length(id) + octet_length(status) + octet_length(speed)
    + octet_length(perf) + octet_length(opponent) + COALESCE(octet_length(opening), 0)
    + octet_length(moves) + COALESCE(octet_length(pgn), 0) + 64";

fn game_storage(ctx: &StoreContext) -> Result<Vec<(String, i64, i64)>> {
    if let Some(rows) = ctx.cache.storage(ctx.db) {
        return Ok(rows);
    }
    let mut statement = ctx
        .db
        .prepare(&format!(
            "SELECT account, COUNT(*) AS games, SUM({GAME_BYTES}) AS bytes
             FROM games GROUP BY account"
        ))
        .sql()?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .sql()?
        .collect::<std::result::Result<Vec<(String, i64, i64)>, _>>()
        .sql()?;
    ctx.cache.remember_storage(ctx.db, &rows);
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Database;

    fn add(ctx: &StoreContext, account: &str, id: usize, bytes: usize) {
        ctx.db
            .execute(
                "INSERT OR REPLACE INTO games (account, id, createdAt, lastMoveAt, rated, speed,
                   perf, status, color, opponent, moves, pgn)
                 VALUES (?1, ?2, ?3, ?3, 1, 'blitz', 'blitz', 'mate', 'white', 'Zoë', ?4, ?5)",
                params![
                    account,
                    format!("g{id}"),
                    (id * 7919 % 101) as i64,
                    "e4 ".repeat(bytes),
                    (!bytes.is_multiple_of(3)).then(|| "é".repeat(bytes * 40)),
                ],
            )
            .expect("a game");
    }

    fn profile() -> (tempfile::TempDir, Database) {
        let dir = tempfile::tempdir().expect("profile");
        let database = Database::new(
            crate::host::Config::new(dir.path().to_path_buf()),
            crate::test_host::TestHost::quiet(),
        );
        (dir, database)
    }

    fn in_one_go(ctx: &StoreContext) -> Result<Vec<(String, i64, i64)>> {
        ctx.cache.clear();
        game_storage(ctx).map(by_name)
    }

    fn by_name(mut totals: Vec<(String, i64, i64)>) -> Vec<(String, i64, i64)> {
        for (account, ..) in &mut totals {
            account.make_ascii_lowercase();
        }
        totals.sort();
        totals
    }

    #[test]
    fn games_measured_a_few_at_a_time_add_up_to_the_whole() {
        let (_dir, database) = profile();
        let mut random = 7_usize;
        for games in [0, 1, 2, 37, 160] {
            database
                .write(|ctx| {
                    for id in 0..games {
                        random =
                            random.wrapping_mul(1_103_515_245).wrapping_add(12_345) % (1 << 31);
                        add(
                            ctx,
                            ["alice", "Bob", "carol@chess.com", "ALICE"][random % 4],
                            id,
                            random % 90,
                        );
                    }
                    Ok(())
                })
                .expect("games");
            for a_turn in [1, 2, 7, 1000] {
                let whole = database.read(in_one_go).expect("the whole");
                database
                    .read(|ctx| {
                        ctx.cache.clear();
                        Ok(())
                    })
                    .expect("forgotten");
                let mut so_far = None;
                loop {
                    let mut read = 0;
                    so_far = database
                        .read(|ctx| {
                            measure_some_games(ctx, so_far, || {
                                read += 1;
                                read == a_turn
                            })
                        })
                        .expect("a turn");
                    assert!(read <= a_turn);
                    if so_far.is_none() {
                        break;
                    }
                }
                let kept = database
                    .read(|ctx| Ok(ctx.cache.storage(ctx.db)))
                    .expect("read");
                assert_eq!(
                    kept.map(by_name),
                    Some(whole),
                    "{games} games, {a_turn} a turn"
                );
            }
        }
    }

    #[test]
    fn games_changed_between_turns_are_measured_afresh() {
        type Change = fn(&StoreContext);
        let changes: [Change; 4] = [
            |ctx| add(ctx, "alice", 900, 50),
            |ctx| add(ctx, "alice", 0, 80),
            |ctx| {
                ctx.db
                    .execute("DELETE FROM games WHERE account = 'alice'", [])
                    .expect("deleted");
            },
            |ctx| {
                ctx.db.execute("DELETE FROM games", []).expect("emptied");
            },
        ];
        for (index, change) in changes.into_iter().enumerate() {
            let (_dir, database) = profile();
            database
                .write(|ctx| {
                    for id in 0..12 {
                        add(ctx, ["alice", "Bob"][id % 2], id, id);
                    }
                    Ok(())
                })
                .expect("games");
            let mut so_far = database
                .read(|ctx| measure_some_games(ctx, None, || true))
                .expect("the first turn");
            assert!(so_far.is_some());
            database
                .write(|ctx| {
                    change(ctx);
                    Ok(())
                })
                .expect("changed");
            while so_far.is_some() {
                so_far = database
                    .read(|ctx| measure_some_games(ctx, so_far, || true))
                    .expect("a turn");
            }
            let answered = database
                .read(|ctx| game_storage(ctx).map(by_name))
                .expect("the sizes");
            let whole = database.read(in_one_go).expect("the whole");
            assert_eq!(answered, whole, "change {index}");
        }
    }
}
