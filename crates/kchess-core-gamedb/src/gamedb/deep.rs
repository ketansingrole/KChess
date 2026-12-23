use std::io::{Read, Write};

use rusqlite::{Connection, OptionalExtension as _};
use shakmaty::variant::VariantPosition;

use super::buckets::{Buckets, Table};
use crate::store::sql::Sql as _;
use kchess_contracts::error::{CoreError, Result};
use kchess_domain::gamedb;

pub(crate) const CAPACITY: usize = 8 << 20;
const BUILD_CAPACITY: usize = 16 << 20;

fn io(error: std::io::Error) -> CoreError {
    CoreError::caused_by(
        kchess_contracts::said::COULD_NOT_WRITE_THE_POSITION_INDEX,
        error,
    )
}

fn entry(key: u32, game: u32) -> u64 {
    u64::from(key) << 32 | u64::from(game)
}

pub(crate) fn structures(
    start: &VariantPosition,
    code: &[u8],
    depth: usize,
    mut each: impl FnMut(u32),
) -> bool {
    let mut last = None;
    let mut ply = 0;
    gamedb::walk_line(start, code, |pos, _| {
        if ply >= depth {
            let key = gamedb::structure_key(pos);
            if last != Some(key) {
                last = Some(key);
                each(key);
            }
        }
        ply += 1;
        true
    })
}

pub(crate) struct DeepBuilder {
    entries: Vec<u64>,
    capacity: usize,
    runs: super::runs::Runs,
}

impl DeepBuilder {
    pub(crate) fn new(parent: &std::path::Path, capacity: usize) -> Result<DeepBuilder> {
        Ok(DeepBuilder {
            entries: Vec::new(),
            capacity: capacity.max(1),
            runs: super::runs::Runs::new(parent, ".deep-", io)?,
        })
    }

    pub(crate) fn add(&mut self, key: u32, game: i64) -> Result<()> {
        let Ok(game) = u32::try_from(game) else {
            return Ok(());
        };
        self.entries.push(entry(key, game));
        if self.entries.len() >= self.capacity {
            self.spill()?;
        }
        Ok(())
    }

    fn spill(&mut self) -> Result<()> {
        self.entries.sort_unstable();
        let entries = &self.entries;
        self.runs.spill(|out| {
            for value in entries {
                out.write_all(&value.to_le_bytes())?;
            }
            Ok(())
        })?;
        self.entries.clear();
        Ok(())
    }

    fn merged(mut self, mut each: impl FnMut(u64) -> Result<()>) -> Result<()> {
        if self.runs.is_empty() {
            self.entries.sort_unstable();
            for &value in &self.entries {
                each(value)?;
            }
            return Ok(());
        }
        if !self.entries.is_empty() {
            self.spill()?;
        }
        self.entries = Vec::new();
        self.runs.merge(
            |reader| {
                let mut bytes = [0u8; 8];
                match reader.read_exact(&mut bytes) {
                    Ok(()) => Ok(Some(u64::from_le_bytes(bytes))),
                    Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => Ok(None),
                    Err(error) => Err(error),
                }
            },
            each,
        )
    }

    pub(crate) fn write(self, db: &Connection, cancelled: &dyn Fn() -> bool) -> Result<()> {
        debug_assert!(!db.is_autocommit(), "an index written row by row");
        let mut buckets = Buckets::new(db, Table::Deep);
        let mut written = 0u64;
        self.merged(|value| {
            if written.is_multiple_of(1 << 20) && cancelled() {
                return Err(CoreError::new(kchess_contracts::said::IMPORT_CANCELLED));
            }
            written += 1;
            buckets.add((value >> 32) as u32, value as u32)
        })?;
        buckets.finish()
    }
}

pub fn games(db: &Connection, key: u32) -> Result<Vec<i64>> {
    Table::Deep.games(db, key)
}

pub(crate) fn built(db: &Connection) -> Result<bool> {
    let has_column: bool = db
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('meta') WHERE name = 'deep_built')",
            [],
            |row| row.get(0),
        )
        .sql()?;
    if !has_column {
        return Ok(false);
    }
    db.query_row("SELECT deep_built FROM meta WHERE id = 1", [], |row| {
        row.get::<_, Option<bool>>(0)
    })
    .optional()
    .sql()
    .map(|built| built.flatten().unwrap_or(false))
}

pub(crate) fn ensure(db: &Connection, path: &std::path::Path) -> Result<()> {
    if built(db)? {
        return Ok(());
    }
    let depth: i64 = db
        .query_row("SELECT index_depth FROM meta WHERE id = 1", [], |row| {
            row.get(0)
        })
        .optional()
        .sql()?
        .unwrap_or(0);
    let depth = usize::try_from(depth).unwrap_or(0);
    let parent = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let mut builder = DeepBuilder::new(parent, BUILD_CAPACITY)?;
    let workers = kchess_host::env::cores();
    type Read = Vec<(i64, Option<String>, Vec<u8>)>;
    let (send, games) = std::sync::mpsc::sync_channel::<Read>(workers * 2);
    let games = std::sync::Mutex::new(games);
    let (answer, answers) = std::sync::mpsc::channel::<Vec<(u32, i64)>>();
    std::thread::scope(|scope| -> Result<()> {
        let (send, answer) = (send, answer);
        for _ in 0..workers {
            let (games, answer) = (&games, answer.clone());
            scope.spawn(move || {
                loop {
                    let next = crate::tasks::lock(games).recv();
                    let Ok(read) = next else {
                        break;
                    };
                    let mut found = Vec::new();
                    for (id, fen, code) in read {
                        if let Some(start) = gamedb::start_of(fen.as_deref()) {
                            structures(&start, &code, depth, |key| found.push((key, id)));
                        }
                    }
                    if answer.send(found).is_err() {
                        break;
                    }
                }
            });
        }
        drop(answer);
        let mut select = db
            .prepare("SELECT id, fen, moves FROM games WHERE result IS NOT NULL")
            .sql()?;
        let mut rows = select.query([]).sql()?;
        let mut read: Read = Vec::with_capacity(1024);
        let take = |builder: &mut DeepBuilder| -> Result<()> {
            for found in answers.try_iter() {
                for (key, id) in found {
                    builder.add(key, id)?;
                }
            }
            Ok(())
        };
        while let Some(row) = rows.next().sql()? {
            read.push((row.get(0).sql()?, row.get(1).sql()?, row.get(2).sql()?));
            if read.len() == 1024 {
                if send.send(std::mem::take(&mut read)).is_err() {
                    break;
                }
                take(&mut builder)?;
            }
        }
        if !read.is_empty() {
            send.send(read).ok();
        }
        drop(send);
        for found in answers.iter() {
            for (key, id) in found {
                builder.add(key, id)?;
            }
        }
        Ok(())
    })?;
    crate::store::sql::transaction(db, || {
        builder.write(db, &|| false)?;
        db.execute("UPDATE meta SET deep_built = 1 WHERE id = 1", [])
            .sql()?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::super::buckets::LOW_BITS;
    use super::*;
    use kchess_contracts::types::DatabaseSource;
    use kchess_testkit::random;

    fn buckets(db: &Connection) -> Vec<(i64, Vec<u8>)> {
        let mut select = db
            .prepare("SELECT bucket, entries FROM deep ORDER BY bucket")
            .unwrap();
        select
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(|row| row.unwrap())
            .collect()
    }

    #[test]
    fn runs_and_additions_merge_to_what_one_builder_holds() {
        random::check(4, |rng| {
            let dir = tempfile::tempdir().unwrap();
            let entries: Vec<(u32, i64)> = (0..2_000)
                .map(|_| {
                    let key = (rng.below(4) as u32) << LOW_BITS | rng.below(50) as u32;
                    (key, 1 + rng.below(500) as i64)
                })
                .collect();
            let written = |parts: &[&[(u32, i64)]], capacity: usize, name: &str| {
                let db = super::super::schema::create(
                    &dir.path().join(name),
                    "D",
                    DatabaseSource::Imported,
                    None,
                    0,
                )
                .unwrap();
                for part in parts {
                    let mut builder = DeepBuilder::new(dir.path(), capacity).unwrap();
                    for &(key, game) in *part {
                        builder.add(key, game).unwrap();
                    }
                    crate::store::sql::transaction(&db, || builder.write(&db, &|| false)).unwrap();
                }
                db
            };
            let split = rng.below(entries.len());
            let one = written(&[&entries], 1 << 20, "one.kdb");
            let runs = written(&[&entries], 1 + rng.below(40), "runs.kdb");
            let added = written(
                &[&entries[..split], &entries[split..]],
                1 + rng.below(40),
                "added.kdb",
            );
            assert_eq!(buckets(&runs), buckets(&one));
            assert_eq!(buckets(&added), buckets(&one));
            for &(key, game) in &entries {
                let found = games(&one, key).unwrap();
                assert!(found.contains(&game), "{key} {game}");
                assert!(found.windows(2).all(|pair| pair[0] <= pair[1]));
            }
            assert!(games(&one, 99 << LOW_BITS).unwrap().is_empty());
        });
    }
}
