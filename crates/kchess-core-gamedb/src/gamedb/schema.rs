use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension as _};

use super::{deep, interest, lone};
use crate::store::sql::{self, Sql as _};
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{DatabaseInfo, DatabaseSource, PlayerGames};

pub(crate) const EXTENSION: &str = "kdb";

pub(crate) const INDEX_DEPTH: u32 = 40;

const STEPS_BETWEEN_LOOKS: std::ffi::c_int = 1000;

const MIGRATIONS: &[&str] = &[
    r#"CREATE TABLE meta (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    name TEXT NOT NULL,
    source TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    index_depth INTEGER NOT NULL,
    attribution TEXT
  );
  CREATE TABLE imports (
    id INTEGER PRIMARY KEY,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    games INTEGER NOT NULL DEFAULT 0,
    skipped INTEGER NOT NULL DEFAULT 0,
    file TEXT
  );
  CREATE TABLE players (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    norm TEXT NOT NULL
  );
  CREATE TABLE events (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    norm TEXT NOT NULL
  );
  CREATE TABLE games (
    id INTEGER PRIMARY KEY,
    import_id INTEGER NOT NULL,
    white INTEGER NOT NULL,
    black INTEGER NOT NULL,
    event INTEGER,
    site TEXT,
    date TEXT,
    date_key INTEGER NOT NULL,
    year INTEGER,
    round TEXT,
    white_elo INTEGER,
    black_elo INTEGER,
    rating INTEGER,
    low_elo INTEGER,
    result INTEGER,
    eco TEXT,
    opening TEXT,
    fen TEXT,
    plies INTEGER NOT NULL,
    moves BLOB NOT NULL,
    extra BLOB
  );
  CREATE TABLE tree (
    key INTEGER NOT NULL,
    mv INTEGER NOT NULL,
    white INTEGER NOT NULL,
    draws INTEGER NOT NULL,
    black INTEGER NOT NULL,
    elo_sum INTEGER NOT NULL,
    elo_n INTEGER NOT NULL,
    best_game INTEGER NOT NULL,
    best_elo INTEGER NOT NULL,
    last_game INTEGER NOT NULL,
    last_date INTEGER NOT NULL,
    PRIMARY KEY (key, mv)
  ) WITHOUT ROWID;
  CREATE TABLE lone (
    key INTEGER NOT NULL,
    mv INTEGER NOT NULL,
    game INTEGER NOT NULL,
    PRIMARY KEY (key, mv)
  ) WITHOUT ROWID;"#,
    "CREATE INDEX IF NOT EXISTS games_replay
       ON games (id, import_id, year, low_elo, result, rating, date_key, fen, moves);",
    r#"CREATE TABLE player_words (
    word TEXT NOT NULL,
    id INTEGER NOT NULL,
    PRIMARY KEY (word, id)
  ) WITHOUT ROWID;
  CREATE TABLE event_words (
    word TEXT NOT NULL,
    id INTEGER NOT NULL,
    PRIMARY KEY (word, id)
  ) WITHOUT ROWID;
  WITH RECURSIVE split (id, word, rest) AS (
    SELECT id, '', norm || ' ' FROM players
    UNION ALL
    SELECT id, substr(rest, 1, instr(rest, ' ') - 1), substr(rest, instr(rest, ' ') + 1)
    FROM split WHERE rest <> ''
  )
  INSERT OR IGNORE INTO player_words (word, id) SELECT word, id FROM split WHERE word <> '';
  WITH RECURSIVE split (id, word, rest) AS (
    SELECT id, '', norm || ' ' FROM events
    UNION ALL
    SELECT id, substr(rest, 1, instr(rest, ' ') - 1), substr(rest, instr(rest, ' ') + 1)
    FROM split WHERE rest <> ''
  )
  INSERT OR IGNORE INTO event_words (word, id) SELECT word, id FROM split WHERE word <> '';"#,
    "CREATE TABLE deep (bucket INTEGER PRIMARY KEY, entries BLOB NOT NULL);
     ALTER TABLE meta ADD COLUMN deep_built INTEGER NOT NULL DEFAULT 0;",
    "ALTER TABLE meta ADD COLUMN player TEXT;",
    "CREATE TABLE interest (game INTEGER PRIMARY KEY, score INTEGER NOT NULL);
     CREATE TRIGGER interest_of_a_deleted_game AFTER DELETE ON games
       BEGIN DELETE FROM interest WHERE game = old.id; END;
     ALTER TABLE meta ADD COLUMN interest_built INTEGER NOT NULL DEFAULT 0;",
    "CREATE TABLE lone_games (bucket INTEGER PRIMARY KEY, entries BLOB NOT NULL);",
];

pub(crate) const INDEXES: &str = "
  CREATE INDEX IF NOT EXISTS games_white ON games (white, date_key);
  CREATE INDEX IF NOT EXISTS games_black ON games (black, date_key);
  CREATE INDEX IF NOT EXISTS games_event ON games (event, date_key);
  CREATE INDEX IF NOT EXISTS games_date ON games (date_key);
  CREATE INDEX IF NOT EXISTS games_rating ON games (rating);
  CREATE INDEX IF NOT EXISTS games_low_elo ON games (low_elo);
  CREATE INDEX IF NOT EXISTS games_eco ON games (eco);
  CREATE INDEX IF NOT EXISTS games_import ON games (import_id);
  CREATE INDEX IF NOT EXISTS interest_score ON interest (score, game);";

pub(crate) fn migrate(db: &Connection) -> Result<()> {
    sql::migrate(db, MIGRATIONS, &NEWER)
}

const NEWER: kchess_contracts::said::Said =
    kchess_contracts::said::THIS_DATABASE_WAS_WRITTEN_BY_A_NEWER;

fn opened(path: &Path, flags: OpenFlags) -> Result<Connection> {
    let db = Connection::open_with_flags(path, flags).map_err(|e| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_OPEN_THE_GAME_DATABASE, e)
    })?;
    db.execute_batch("PRAGMA busy_timeout = 5000;").sql()?;
    Ok(db)
}

#[doc(hidden)]
pub fn open_read(path: &Path) -> Result<Connection> {
    let db = opened(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    if sql::schema_version(&db)? > MIGRATIONS.len() {
        return Err(CoreError::new(NEWER));
    }
    Ok(db)
}

#[doc(hidden)]
pub fn upgrade(path: &Path, stop: impl Fn() -> bool + Clone + Send + 'static) -> Result<bool> {
    if is_current(&open_read(path)?)? || stop() {
        return Ok(false);
    }
    let mut db = writable(path)?;
    db.progress_handler(STEPS_BETWEEN_LOOKS, Some(stop.clone()))
        .sql()?;
    match bring_up_to_date(&mut db, path) {
        Ok(()) => Ok(true),
        Err(_) if stop() => Ok(false),
        Err(error) => Err(error),
    }
}

pub(super) fn is_current(db: &Connection) -> Result<bool> {
    Ok(sql::schema_version(db)? == MIGRATIONS.len()
        && deep::built(db)?
        && lone::packed(db)?
        && interest::built(db)?)
}

pub(crate) fn open_write(path: &Path) -> Result<Connection> {
    let mut db = writable(path)?;
    bring_up_to_date(&mut db, path)?;
    Ok(db)
}

fn writable(path: &Path) -> Result<Connection> {
    let db = opened(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")
        .sql()?;
    Ok(db)
}

fn bring_up_to_date(db: &mut Connection, path: &Path) -> Result<()> {
    if is_current(db)? {
        return Ok(());
    }
    let brought = take_every_step(db, path);
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").ok();
    brought
}

fn take_every_step(db: &mut Connection, path: &Path) -> Result<()> {
    migrate(db)?;
    deep::ensure(db, path)?;
    interest::ensure(db)?;
    lone::pack(db)
}

pub(crate) fn create(
    path: &Path,
    name: &str,
    source: DatabaseSource,
    attribution: Option<&str>,
    now: i64,
) -> Result<Connection> {
    let db = opened(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.execute_batch(
        "PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF; PRAGMA page_size = 8192;",
    )
    .sql()?;
    migrate(&db)?;
    db.execute(
        "INSERT INTO meta (id, name, source, created_at, updated_at, index_depth, attribution,
            deep_built, interest_built)
         VALUES (1, ?1, ?2, ?3, ?3, ?4, ?5, 1, 1)",
        rusqlite::params![name, source_text(source), now, INDEX_DEPTH, attribution],
    )
    .sql()?;
    Ok(db)
}

pub(super) fn index_depth(db: &Connection) -> Result<u32> {
    db.prepare_cached("SELECT index_depth FROM meta WHERE id = 1")
        .sql()?
        .query_row([], |row| row.get(0))
        .sql()
}

pub(super) fn drop_unfinished(db: &Connection) -> Result<()> {
    let unfinished: bool = db
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM imports WHERE finished_at IS NULL)",
            [],
            |row| row.get(0),
        )
        .sql()?;
    if !unfinished {
        return Ok(());
    }
    db.execute_batch(
        "DELETE FROM games WHERE import_id IN
           (SELECT id FROM imports WHERE finished_at IS NULL);
         DELETE FROM imports WHERE finished_at IS NULL;",
    )
    .sql()
}

pub(super) fn clear_orphans(db: &Connection) -> Result<()> {
    db.execute_batch(
        "DELETE FROM players WHERE id NOT IN
           (SELECT white FROM games UNION SELECT black FROM games);
         DELETE FROM player_words WHERE id NOT IN (SELECT id FROM players);
         DELETE FROM events WHERE id NOT IN
           (SELECT event FROM games WHERE event IS NOT NULL);
         DELETE FROM event_words WHERE id NOT IN (SELECT id FROM events);",
    )
    .sql()
}

pub(super) fn clear_indexes_and_orphans(db: &Connection) -> Result<()> {
    clear_orphans(db)?;
    db.execute_batch("DELETE FROM tree; DELETE FROM lone_games; DELETE FROM deep;")
        .sql()
}

pub(crate) fn done(db: &Connection, step: &str) -> Result<bool> {
    let has_column: bool = db
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('meta') WHERE name = ?1)",
            [step],
            |row| row.get(0),
        )
        .sql()?;
    if !has_column {
        return Ok(false);
    }
    db.query_row(
        &format!("SELECT {step} FROM meta WHERE id = 1"),
        [],
        |row| row.get::<_, Option<bool>>(0),
    )
    .optional()
    .sql()
    .map(|built| built.flatten().unwrap_or(false))
}

pub(crate) fn replay_indexed(db: &Connection) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master
         WHERE type = 'index' AND name = 'games_replay')",
        [],
        |row| row.get(0),
    )
    .sql()
}

pub(crate) fn finish(db: &Connection) -> Result<()> {
    db.execute_batch(INDEXES).sql()?;
    db.execute_batch("ANALYZE; PRAGMA journal_mode = WAL;")
        .sql()
}

pub(crate) fn source_text(source: DatabaseSource) -> &'static str {
    match source {
        DatabaseSource::Imported => "imported",
        DatabaseSource::Own => "own",
        DatabaseSource::Master => "master",
        DatabaseSource::Player => "player",
        DatabaseSource::Lichess => "lichess",
        DatabaseSource::Tcec => "tcec",
    }
}

fn source_of(text: &str) -> DatabaseSource {
    match text {
        "own" => DatabaseSource::Own,
        "master" => DatabaseSource::Master,
        "player" => DatabaseSource::Player,
        "lichess" => DatabaseSource::Lichess,
        "tcec" => DatabaseSource::Tcec,
        _ => DatabaseSource::Imported,
    }
}

fn player_column(db: &Connection) -> Result<&'static str> {
    let present: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('meta') WHERE name = 'player'",
            [],
            |row| row.get(0),
        )
        .sql()?;
    Ok(if present > 0 { "player" } else { "NULL" })
}

pub(crate) fn set_player(db: &Connection, player: &PlayerGames) -> Result<()> {
    let text = serde_json::to_string(player).map_err(|e| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_RECORD_THE_PLAYERS_DOWNLOAD,
            e,
        )
    })?;
    db.execute("UPDATE meta SET player = ?1 WHERE id = 1", [text])
        .sql()?;
    Ok(())
}

pub(crate) fn finished_games(db: &Connection) -> Result<u64> {
    db.prepare_cached("SELECT COALESCE(SUM(games), 0) FROM imports WHERE finished_at IS NOT NULL")
        .sql()?
        .query_row([], |row| row.get(0))
        .sql()
        .map(|games: i64| u64::try_from(games).unwrap_or(0))
}

pub(crate) fn info(db: &Connection, id: &str, bytes: u64) -> Result<Option<DatabaseInfo>> {
    let meta = db
        .query_row(
            &format!(
                "SELECT name, source, updated_at, index_depth, attribution, {player}
                 FROM meta WHERE id = 1",
                player = player_column(db)?
            ),
            [],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, u32>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                ))
            },
        )
        .optional()
        .sql()?;
    let Some((name, source, updated_at, index_depth, attribution, player)) = meta else {
        return Ok(None);
    };
    let player = player.and_then(|text| serde_json::from_str::<PlayerGames>(&text).ok());
    let games = finished_games(db)?;
    let source = source_of(&source);
    let lichess_rating = match source {
        DatabaseSource::Lichess => super::lichess::rating_of(id),
        _ => None,
    };
    Ok(Some(DatabaseInfo {
        id: id.to_string(),
        name,
        source,
        games,
        bytes,
        updated_at,
        index_depth,
        attribution,
        player,
        lichess_rating,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIPPED: &[u64] = &[
        0xa2cce8d319ed292f,
        0x982072161fa4a5a7,
        0x2f920fa97018cfae,
        0x9777480882d2892a,
        0xe4516956e687eeec,
        0x381148de648548da,
        0x7af18f39b1d49efd,
    ];

    #[test]
    fn shipped_migrations_are_never_edited() {
        kchess_testkit::migrations::assert_shipped(SHIPPED, MIGRATIONS);
    }

    #[test]
    fn a_new_file_is_migrated_and_listed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.kdb");
        let db = create(&path, "Mine", DatabaseSource::Imported, None, 5).unwrap();
        finish(&db).unwrap();
        drop(db);
        let db = open_read(&path).unwrap();
        let info = info(&db, "a", 10).unwrap().unwrap();
        assert_eq!(
            (info.name.as_str(), info.games, info.index_depth),
            ("Mine", 0, INDEX_DEPTH)
        );
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
    }

    #[test]
    fn a_file_from_a_newer_release_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.kdb");
        create(&path, "Mine", DatabaseSource::Imported, None, 5).unwrap();
        Connection::open(&path)
            .unwrap()
            .execute_batch("PRAGMA user_version = 99")
            .unwrap();
        assert!(
            open_read(&path)
                .unwrap_err()
                .message
                .contains("newer KChess")
        );
        assert!(
            open_write(&path)
                .unwrap_err()
                .message
                .contains("newer KChess")
        );
    }
}
