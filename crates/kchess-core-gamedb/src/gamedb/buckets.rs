use rusqlite::{Connection, OptionalExtension as _, params};

use crate::store::sql::Sql as _;
use kchess_contracts::error::Result;

pub(super) const LOW_BITS: u32 = 16;
const ENTRY: usize = 2 + 4;

#[derive(Clone, Copy)]
pub(super) enum Table {
    Deep,
    LoneGames,
}

impl Table {
    fn select(self) -> &'static str {
        match self {
            Table::Deep => "SELECT entries FROM deep WHERE bucket = ?1",
            Table::LoneGames => "SELECT entries FROM lone_games WHERE bucket = ?1",
        }
    }

    fn replace(self) -> &'static str {
        match self {
            Table::Deep => "INSERT OR REPLACE INTO deep (bucket, entries) VALUES (?1, ?2)",
            Table::LoneGames => {
                "INSERT OR REPLACE INTO lone_games (bucket, entries) VALUES (?1, ?2)"
            }
        }
    }

    fn delete(self) -> &'static str {
        match self {
            Table::Deep => "DELETE FROM deep WHERE bucket = ?1",
            Table::LoneGames => "DELETE FROM lone_games WHERE bucket = ?1",
        }
    }

    fn bucket(self, db: &Connection, bucket: u32) -> Result<Vec<u8>> {
        let entries: Option<Vec<u8>> = db
            .prepare_cached(self.select())
            .sql()?
            .query_row([bucket], |row| row.get(0))
            .optional()
            .sql()?;
        Ok(entries.unwrap_or_default())
    }

    pub(super) fn games(self, db: &Connection, key: u32) -> Result<Vec<i64>> {
        Ok(listed(&self.bucket(db, key >> LOW_BITS)?, key))
    }
}

fn read_entry(bytes: &[u8; ENTRY]) -> (u16, u32) {
    let low = u16::from_le_bytes([bytes[0], bytes[1]]);
    let game = u32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]);
    (low, game)
}

fn listed(entries: &[u8], key: u32) -> Vec<i64> {
    let low = key as u16;
    let entries = entries.as_chunks::<ENTRY>().0;
    let first = entries.partition_point(|bytes| read_entry(bytes).0 < low);
    entries[first..]
        .iter()
        .map(read_entry)
        .take_while(|(at, _)| *at == low)
        .map(|(_, game)| i64::from(game))
        .collect()
}

pub(super) struct Buckets<'a> {
    db: &'a Connection,
    table: Table,
    open: Option<u32>,
    earlier: Vec<u8>,
    added: Vec<(u16, u32)>,
    removed: Vec<(u16, u32)>,
}

impl<'a> Buckets<'a> {
    pub(super) fn new(db: &'a Connection, table: Table) -> Buckets<'a> {
        Buckets {
            db,
            table,
            open: None,
            earlier: Vec::new(),
            added: Vec::new(),
            removed: Vec::new(),
        }
    }

    fn turn_to(&mut self, key: u32) -> Result<()> {
        let bucket = key >> LOW_BITS;
        if self.open != Some(bucket) {
            self.write_open()?;
            self.earlier = self.table.bucket(self.db, bucket)?;
            self.open = Some(bucket);
        }
        Ok(())
    }

    pub(super) fn earlier(&mut self, key: u32) -> Result<Vec<i64>> {
        self.turn_to(key)?;
        Ok(listed(&self.earlier, key))
    }

    pub(super) fn add(&mut self, key: u32, game: u32) -> Result<()> {
        self.turn_to(key)?;
        self.added.push((key as u16, game));
        Ok(())
    }

    pub(super) fn remove(&mut self, key: u32, game: u32) -> Result<bool> {
        self.turn_to(key)?;
        let entry = (key as u16, game);
        let earlier = self.earlier.as_chunks::<ENTRY>().0;
        let held = earlier.binary_search_by_key(&entry, read_entry).is_ok();
        if held {
            self.removed.push(entry);
        }
        Ok(held)
    }

    fn write_open(&mut self) -> Result<()> {
        let Some(bucket) = self.open.take() else {
            return Ok(());
        };
        if self.added.is_empty() && self.removed.is_empty() {
            return Ok(());
        }
        let earlier = self.earlier.as_chunks::<ENTRY>().0;
        let kept = earlier.iter().map(read_entry);
        self.added
            .extend(kept.filter(|entry| !self.removed.contains(entry)));
        self.removed.clear();
        if self.added.is_empty() {
            self.db
                .prepare_cached(self.table.delete())
                .sql()?
                .execute([bucket])
                .sql()?;
            return Ok(());
        }
        self.added.sort();
        self.added.dedup();
        let entries: Vec<u8> = self
            .added
            .drain(..)
            .flat_map(|(low, game)| {
                let ([a, b], [c, d, e, f]) = (low.to_le_bytes(), game.to_le_bytes());
                [a, b, c, d, e, f]
            })
            .collect();
        self.db
            .prepare_cached(self.table.replace())
            .sql()?
            .execute(params![bucket, entries])
            .sql()?;
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<()> {
        self.write_open()
    }
}
