use rusqlite::Connection;

use super::sql;
use kchess_contracts::error::Result;

pub(crate) const MIGRATIONS: &[&str] = &[
    r#"
  CREATE TABLE IF NOT EXISTS settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    appearance TEXT NOT NULL,
    boardTheme TEXT NOT NULL,
    coordinates TEXT NOT NULL,
    soundEnabled INTEGER NOT NULL,
    soundVolume REAL NOT NULL,
    enginePath TEXT NOT NULL
  );
  CREATE TABLE IF NOT EXISTS accounts (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    connected INTEGER NOT NULL,
    lastSyncedAt INTEGER
  );
  CREATE TABLE IF NOT EXISTS games (
    account TEXT NOT NULL COLLATE NOCASE,
    id TEXT NOT NULL,
    createdAt INTEGER NOT NULL,
    lastMoveAt INTEGER NOT NULL,
    rated INTEGER NOT NULL,
    speed TEXT NOT NULL,
    perf TEXT NOT NULL,
    status TEXT NOT NULL,
    winner TEXT,
    color TEXT NOT NULL,
    opponent TEXT NOT NULL,
    opponentRating INTEGER,
    playerRating INTEGER,
    ratingDiff INTEGER,
    opening TEXT,
    moves TEXT NOT NULL,
    pgn TEXT,
    PRIMARY KEY (account, id)
  );
  CREATE INDEX IF NOT EXISTS idx_games_account_created ON games (account, createdAt DESC);
  CREATE INDEX IF NOT EXISTS idx_games_created ON games (createdAt DESC);
  CREATE TABLE IF NOT EXISTS tokens (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    encrypted TEXT NOT NULL
  );
  CREATE TABLE IF NOT EXISTS api_cache (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    fetchedAt INTEGER NOT NULL
  );
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN premove INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN promotion TEXT NOT NULL DEFAULT 'ask';
  ALTER TABLE settings ADD COLUMN showLegalMoves INTEGER NOT NULL DEFAULT 1;
  "#,
    r#"
  CREATE TABLE IF NOT EXISTS usage (
    account TEXT NOT NULL COLLATE NOCASE,
    kind TEXT NOT NULL,
    requests INTEGER NOT NULL DEFAULT 0,
    bytesIn INTEGER NOT NULL DEFAULT 0,
    since INTEGER NOT NULL,
    PRIMARY KEY (account, kind)
  );
  "#,
    r#"
  CREATE TABLE IF NOT EXISTS dismissed_friends (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    dismissedAt INTEGER NOT NULL
  );
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN pieceSet TEXT NOT NULL DEFAULT 'cburnett';
  ALTER TABLE settings ADD COLUMN pieceAnimation TEXT NOT NULL DEFAULT 'normal';
  ALTER TABLE settings ADD COLUMN notificationsEnabled INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN notifyWhen TEXT NOT NULL DEFAULT 'away';
  ALTER TABLE settings ADD COLUMN notifyOpponentMove INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN notifyLowTime INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN notifyGameEvents INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN notifyComputerMove INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN notifySound INTEGER NOT NULL DEFAULT 0;
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN notifyActive INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE settings ADD COLUMN notifyBackground INTEGER NOT NULL DEFAULT 1;
  UPDATE settings SET notifyActive = (notifyWhen = 'always');
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN colorTheme TEXT NOT NULL DEFAULT 'kchess';
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN lightTheme TEXT NOT NULL DEFAULT 'kchess';
  ALTER TABLE settings ADD COLUMN darkTheme TEXT NOT NULL DEFAULT 'kchess';
  UPDATE settings SET lightTheme = colorTheme, darkTheme = colorTheme;
  "#,
    r#"
  CREATE TABLE IF NOT EXISTS puzzles (
    id TEXT PRIMARY KEY,
    fen TEXT NOT NULL,
    moves TEXT NOT NULL,
    rating INTEGER NOT NULL,
    plays INTEGER NOT NULL DEFAULT 0,
    themes TEXT NOT NULL
  );
  CREATE INDEX IF NOT EXISTS idx_puzzles_rating ON puzzles (rating);
  CREATE TABLE IF NOT EXISTS puzzle_meta (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    importedAt INTEGER NOT NULL,
    count INTEGER NOT NULL
  );
  CREATE TABLE IF NOT EXISTS runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    variant TEXT NOT NULL DEFAULT '',
    score REAL NOT NULL,
    detail TEXT NOT NULL DEFAULT '{}',
    playedAt INTEGER NOT NULL
  );
  CREATE INDEX IF NOT EXISTS idx_runs_kind ON runs (kind, variant, playedAt DESC);
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN voicePushToTalk INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE settings ADD COLUMN voiceConfirmMoves INTEGER NOT NULL DEFAULT 1;
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN voiceHistory INTEGER NOT NULL DEFAULT 1;
  CREATE TABLE IF NOT EXISTS voice_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at INTEGER NOT NULL,
    source TEXT NOT NULL,
    heard TEXT NOT NULL,
    confidence REAL NOT NULL,
    words TEXT NOT NULL DEFAULT '[]',
    outcome TEXT NOT NULL,
    parsed TEXT,
    expected TEXT,
    fen TEXT,
    retryOf INTEGER
  );
  CREATE INDEX IF NOT EXISTS idx_voice_log_at ON voice_log (at DESC);
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN updateAutoCheck INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN updateAutoDownload INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN updateInstallOnQuit INTEGER NOT NULL DEFAULT 1;
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN engineLevels TEXT NOT NULL DEFAULT 'beginner,club,expert,fm,im,gm,max';
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN reviewAuto TEXT NOT NULL DEFAULT 'recent';
  ALTER TABLE settings ADD COLUMN reviewOnBattery INTEGER NOT NULL DEFAULT 0;
  CREATE TABLE IF NOT EXISTS reviews (
    key TEXT PRIMARY KEY,
    gameId TEXT,
    source TEXT NOT NULL,
    complete INTEGER NOT NULL,
    depth INTEGER NOT NULL,
    data TEXT NOT NULL,
    summary TEXT NOT NULL,
    updatedAt INTEGER NOT NULL
  );
  CREATE INDEX IF NOT EXISTS idx_reviews_game ON reviews (gameId);
  CREATE TABLE IF NOT EXISTS lichess_review_checks (
    id TEXT PRIMARY KEY,
    checkedAt INTEGER NOT NULL
  );
  "#,
    r#"
  ALTER TABLE puzzle_meta ADD COLUMN bytes INTEGER NOT NULL DEFAULT 0;
  UPDATE puzzle_meta SET bytes = COALESCE((SELECT SUM(LENGTH(id) + LENGTH(fen) + LENGTH(moves) + LENGTH(themes) + 24) FROM puzzles), 0);
  "#,
    r#"CREATE TABLE IF NOT EXISTS position_lookups (
    key TEXT PRIMARY KEY, data TEXT NOT NULL, fetchedAt INTEGER NOT NULL
  );"#,
    r#"CREATE TABLE pending_game_sync (
    account TEXT NOT NULL COLLATE NOCASE REFERENCES accounts(username) ON DELETE CASCADE,
    id TEXT NOT NULL,
    PRIMARY KEY (account, id)
  );
  INSERT INTO pending_game_sync (account, id)
    SELECT account, id FROM games WHERE status IN ('created', 'started')
      AND account IN (SELECT username FROM accounts);
  DELETE FROM games WHERE status IN ('created', 'started');
  UPDATE accounts SET lastSyncedAt = NULL;
  CREATE INDEX idx_games_page ON games (createdAt DESC, account, id);
  CREATE INDEX idx_games_account_page ON games (account COLLATE NOCASE, createdAt DESC, id);"#,
    r#"CREATE INDEX idx_games_result_page ON games (
    (CASE WHEN winner IS NULL THEN 'draw' WHEN winner = color THEN 'win' ELSE 'loss' END),
    createdAt DESC, account, id);
  CREATE INDEX idx_games_account_result_page ON games (account COLLATE NOCASE,
    (CASE WHEN winner IS NULL THEN 'draw' WHEN winner = color THEN 'win' ELSE 'loss' END),
    createdAt DESC, id);"#,
    r#"ALTER TABLE settings ADD COLUMN receiveChallenges INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN notifyChallenges INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN onlineChat INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN correspondencePoll INTEGER NOT NULL DEFAULT 5;
  ALTER TABLE settings ADD COLUMN zenMode INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE settings ADD COLUMN blindfold INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE settings ADD COLUMN cloudEval INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE settings ADD COLUMN showOpeningName INTEGER NOT NULL DEFAULT 1;"#,
    r#"CREATE TABLE game_reviews (
    gameId TEXT NOT NULL,
    reviewKey TEXT NOT NULL REFERENCES reviews(key) ON DELETE CASCADE,
    PRIMARY KEY (gameId, reviewKey)
  );
  CREATE INDEX idx_game_reviews_key ON game_reviews(reviewKey);
  INSERT INTO game_reviews SELECT gameId, key FROM reviews WHERE gameId IS NOT NULL;"#,
    r#"ALTER TABLE settings ADD COLUMN swipeNavigation INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN swipeIndicator INTEGER NOT NULL DEFAULT 1;"#,
    r#"CREATE TABLE documents (
    key TEXT PRIMARY KEY,
    body TEXT NOT NULL,
    updatedAt INTEGER NOT NULL
  );
  CREATE TABLE archived_games (
    id TEXT PRIMARY KEY,
    body TEXT NOT NULL,
    seq INTEGER NOT NULL
  );
  CREATE INDEX idx_archived_games_seq ON archived_games(seq);"#,
    r#"CREATE TABLE studies (
    id TEXT PRIMARY KEY,
    body TEXT NOT NULL,
    position INTEGER NOT NULL,
    textUnits INTEGER NOT NULL
  );
  CREATE INDEX idx_studies_position ON studies(position);"#,
    "ALTER TABLE settings ADD COLUMN puzzleAutoNext INTEGER NOT NULL DEFAULT 1;",
    "ALTER TABLE accounts ADD COLUMN syncedPlayTime INTEGER;",
    "ALTER TABLE settings ADD COLUMN confirmCorrespondence INTEGER NOT NULL DEFAULT 1;",
    "ALTER TABLE settings ADD COLUMN figurineNotation INTEGER NOT NULL DEFAULT 0;",
    r#"CREATE TABLE chesscom_accounts (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    addedAt INTEGER NOT NULL,
    lastSyncedAt INTEGER
  );
  CREATE TABLE chesscom_archives (
    username TEXT NOT NULL COLLATE NOCASE REFERENCES chesscom_accounts(username) ON DELETE CASCADE,
    month TEXT NOT NULL,
    etag TEXT,
    lastModified TEXT,
    complete INTEGER NOT NULL,
    PRIMARY KEY (username, month)
  );"#,
    r#"CREATE INDEX idx_games_summary ON games (account COLLATE NOCASE, opponent COLLATE NOCASE,
    color, winner, rated, opening);"#,
    r#"ALTER TABLE settings ADD COLUMN openAtLogin INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE settings ADD COLUMN closeAction TEXT NOT NULL DEFAULT 'default';
  ALTER TABLE settings ADD COLUMN showTrayIcon INTEGER NOT NULL DEFAULT 1;"#,
    r#"CREATE TABLE legacy_logins (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    connect INTEGER NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    scrub INTEGER NOT NULL DEFAULT 0
  );"#,
    r#"CREATE TABLE legacy_import (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    deferredAt INTEGER NOT NULL
  );"#,
    r#"ALTER TABLE settings ADD COLUMN updateShowNotes INTEGER NOT NULL DEFAULT 1;"#,
    r#"ALTER TABLE settings ADD COLUMN highlightMoves INTEGER NOT NULL DEFAULT 1;"#,
    r#"ALTER TABLE settings ADD COLUMN premoveQueue INTEGER NOT NULL DEFAULT 0;"#,
    r#"CREATE INDEX idx_archived_games_size ON archived_games(id, length(body));"#,
    r#"ALTER TABLE settings ADD COLUMN notifyFollowing INTEGER NOT NULL DEFAULT 1;"#,
    r#"ALTER TABLE accounts ADD COLUMN gameAlerts INTEGER NOT NULL DEFAULT 1;"#,
    r#"CREATE INDEX idx_games_id ON games (id, account);"#,
    r#"CREATE TABLE study_chapters (
    study TEXT NOT NULL REFERENCES studies(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    position INTEGER NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY (study, id)
  );
  CREATE TEMP TABLE split_studies AS
  SELECT id FROM studies
  WHERE json_valid(body) AND json_type(body, '$.chapters') = 'array'
    AND NOT EXISTS (
      SELECT 1 FROM json_each(body, '$.chapters') c WHERE json_type(c.value, '$.id') IS NOT 'text'
    );
  INSERT INTO study_chapters (study, id, position, body)
  SELECT study,
         CASE WHEN n = 1 THEN id ELSE id || '~' || position END,
         position,
         CASE WHEN n = 1 THEN body ELSE json_set(body, '$.id', id || '~' || position) END
  FROM (
    SELECT s.id AS study, json_extract(c.value, '$.id') AS id, CAST(c.key AS INTEGER) AS position,
           c.value AS body,
           ROW_NUMBER() OVER (
             PARTITION BY s.id, json_extract(c.value, '$.id') ORDER BY CAST(c.key AS INTEGER)
           ) AS n
    FROM studies s, json_each(s.body, '$.chapters') c
    WHERE s.id IN (SELECT id FROM split_studies)
  );
  UPDATE studies SET body = json_remove(body, '$.chapters')
  WHERE id IN (SELECT id FROM split_studies);
  DROP TABLE split_studies;"#,
    r#"ALTER TABLE settings ADD COLUMN reduceMotion INTEGER NOT NULL DEFAULT 0;"#,
    r#"ALTER TABLE settings ADD COLUMN confirmEveryMove INTEGER NOT NULL DEFAULT 0;"#,
    r#"ALTER TABLE runs ADD COLUMN saveKey TEXT;
  CREATE UNIQUE INDEX idx_runs_save_key ON runs (saveKey) WHERE saveKey IS NOT NULL;"#,
    "ALTER TABLE settings ADD COLUMN soundTheme TEXT NOT NULL DEFAULT 'standard';",
    "ALTER TABLE settings ADD COLUMN secondEnginePath TEXT NOT NULL DEFAULT '';",
    "ALTER TABLE settings ADD COLUMN speakMoves TEXT NOT NULL DEFAULT 'off';
  ALTER TABLE settings ADD COLUMN speechRate TEXT NOT NULL DEFAULT 'normal';
  ALTER TABLE settings ADD COLUMN speakResults INTEGER NOT NULL DEFAULT 1;",
    r#"CREATE TABLE puzzle_sets (
    id TEXT PRIMARY KEY,
    theme TEXT NOT NULL,
    minRating INTEGER,
    maxRating INTEGER,
    puzzles TEXT NOT NULL,
    size INTEGER NOT NULL,
    createdAt INTEGER NOT NULL
  );
  CREATE TABLE puzzle_set_answers (
    setId TEXT NOT NULL REFERENCES puzzle_sets(id) ON DELETE CASCADE,
    round INTEGER NOT NULL,
    place INTEGER NOT NULL,
    solved INTEGER NOT NULL,
    ms INTEGER NOT NULL,
    answeredAt INTEGER NOT NULL,
    PRIMARY KEY (setId, round, place)
  );"#,
];

pub fn migrate(db: &Connection) -> Result<()> {
    sql::migrate(
        db,
        MIGRATIONS,
        &kchess_contracts::said::THIS_PROFILE_WAS_USED_BY_A_NEWER,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fingerprint(sql: &str) -> u64 {
        sql.bytes()
            .filter(|byte| *byte != b'\r')
            .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
            })
    }

    const SHIPPED: &[u64] = &[
        0x463137cf835d74ce,
        0x1cbfe1100bba8756,
        0xb445d9aea18468e1,
        0x685bec30f714bbfb,
        0xc1d92e1ad9cab7c9,
        0x3f5f3ca15a815967,
        0x2565749277a5329b,
        0xee1d9b01e4d79942,
        0xc1c8f871f16a9afd,
        0x1955cd0544aa1509,
        0xd1c5e49f54df8f5a,
        0x246764cc92c3e03c,
        0xeb1a1f7ee56b0bca,
        0x6ba4839292c1caec,
        0xced261e8a7de8db9,
        0x960a57901e42fcfe,
        0x8fe0fa25c4a4b1ae,
        0x452ae0608254afb0,
        0x908b39294d410f1d,
        0xb694b9e40bdce963,
        0x7ed6ce184c96edca,
        0x6dc14ee45bdd81fc,
        0x7f244faee48830ed,
        0x00406b3ad5001e2c,
        0x30a150390b1dc004,
        0x55450be036e058fa,
        0x335dc70cc39ffb28,
        0x8ae9b388d9aca118,
        0x4bdda05b8a206cbb,
        0xe9d51ffce9698074,
        0xabf3c17a007a51db,
        0xc79f887ca39df026,
        0x90445b7a8694cea5,
        0xb4be01397a147860,
        0xe3b4b1a9fa1e8a9c,
        0x0e865b2611ba9d18,
        0x6e4b9b3aeb65d480,
        0xfb146ee484d7fbfa,
        0xf3d84c59377dec90,
        0xb3ffe71262824499,
        0x1a8ec6584822a2ef,
        0x6d5e4f15577060d1,
        0x68e96fa0cb6f5aef,
        0xc13050d33e04cf75,
        0x0bf0843eaffda2e5,
        0x9fb4bd22db5d6670,
        0x69ee9db7952f885,
    ];

    #[test]
    fn shipped_migrations_are_never_edited() {
        let now: Vec<u64> = MIGRATIONS.iter().map(|sql| fingerprint(sql)).collect();
        for (index, (shipped, now)) in SHIPPED.iter().zip(&now).enumerate() {
            assert_eq!(
                shipped, now,
                "migration {index} changed after it shipped: undo the edit and append a new \
                 migration instead (migrations are append-only)"
            );
        }
        assert!(
            SHIPPED.len() == now.len(),
            "add the new migrations' fingerprints to SHIPPED: {:#x?}",
            &now[SHIPPED.len().min(now.len())..]
        );
    }

    fn version(db: &Connection) -> i64 {
        db.query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn a_profile_migrated_by_a_newer_release_is_refused() {
        let db = Connection::open_in_memory().unwrap();
        migrate(&db).unwrap();
        let newer = MIGRATIONS.len() as i64 + 1;
        db.execute_batch(&format!("PRAGMA user_version = {newer}"))
            .unwrap();
        let refused = migrate(&db).unwrap_err();
        assert!(
            refused.message.contains("newer KChess"),
            "{}",
            refused.message
        );
        assert_eq!(version(&db), newer, "the newer schema is left as it was");
    }

    #[test]
    fn a_fresh_database_reaches_the_latest_version_and_migrating_again_changes_nothing() {
        let db = Connection::open_in_memory().unwrap();
        migrate(&db).unwrap();
        assert_eq!(version(&db), MIGRATIONS.len() as i64);
        let schema: String = db
            .query_row(
                "SELECT group_concat(sql, ';') FROM sqlite_master ORDER BY name",
                [],
                |row| row.get(0),
            )
            .unwrap();
        migrate(&db).unwrap();
        let again: String = db
            .query_row(
                "SELECT group_concat(sql, ';') FROM sqlite_master ORDER BY name",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(schema, again);
    }

    #[test]
    fn runs_saved_before_save_keys_are_kept_by_the_migration_and_by_running_it_again() {
        let db = Connection::open_in_memory().unwrap();
        let keyed = MIGRATIONS
            .iter()
            .position(|sql| sql.contains("ADD COLUMN saveKey"))
            .unwrap();
        for sql in &MIGRATIONS[..keyed] {
            db.execute_batch(sql).unwrap();
        }
        db.execute_batch(&format!("PRAGMA user_version = {keyed}"))
            .unwrap();
        for score in [12.0, 30.0] {
            db.execute(
                "INSERT INTO runs (kind, score, playedAt) VALUES ('storm', ?1, 1)",
                [score],
            )
            .unwrap();
        }
        let kept = |db: &Connection| -> Vec<(f64, Option<String>)> {
            db.prepare("SELECT score, saveKey FROM runs ORDER BY id")
                .unwrap()
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        migrate(&db).unwrap();
        assert_eq!(kept(&db), [(12.0, None), (30.0, None)]);
        migrate(&db).unwrap();
        assert_eq!(kept(&db), [(12.0, None), (30.0, None)]);
    }

    #[test]
    fn a_migration_that_fails_part_way_leaves_the_profile_at_the_version_before_it() {
        let db = Connection::open_in_memory().unwrap();
        let newer = &kchess_contracts::said::THIS_PROFILE_WAS_USED_BY_A_NEWER;
        let broken = [
            "CREATE TABLE kept (x INTEGER); INSERT INTO kept VALUES (1);",
            "CREATE TABLE half (y INTEGER); INSERT INTO missing VALUES (1);",
        ];
        assert!(sql::migrate(&db, &broken, newer).is_err());
        assert_eq!(version(&db), 1);
        let half: i64 = db
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'half'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(half, 0, "the failed step left nothing behind");
        let fixed = [broken[0], "CREATE TABLE half (y INTEGER);"];
        sql::migrate(&db, &fixed, newer).unwrap();
        assert_eq!(version(&db), 2);
        let rows: i64 = db
            .query_row("SELECT count(*) FROM kept", [], |row| row.get(0))
            .unwrap();
        assert_eq!(rows, 1, "the step that committed ran once");
    }

    #[test]
    fn a_study_s_chapters_become_rows_with_ids_of_their_own() {
        let db = Connection::open_in_memory().unwrap();
        let split = MIGRATIONS
            .iter()
            .position(|sql| sql.contains("CREATE TABLE study_chapters"))
            .unwrap();
        for sql in &MIGRATIONS[..split] {
            db.execute_batch(sql).unwrap();
        }
        db.execute_batch(&format!("PRAGMA user_version = {split}"))
            .unwrap();
        let twice = serde_json::json!({
            "id": "s1", "name": "Openings", "pgn": "1. e4 *", "updatedAt": 1,
            "chapters": [
                {"id": "c", "name": "Main", "pgn": "1. e4 *"},
                {"id": "c", "name": "Side", "pgn": "1. d4 *"},
                {"id": "d", "name": "Third", "pgn": "1. c4 *"},
            ],
        });
        for (id, body, position) in [
            ("s1", twice.to_string(), 0),
            ("s2", "{not json".to_string(), 1),
        ] {
            db.execute(
                "INSERT INTO studies (id, body, position, textUnits) VALUES (?1, ?2, ?3, 10)",
                rusqlite::params![id, body, position],
            )
            .unwrap();
        }
        migrate(&db).unwrap();
        let chapters: Vec<(String, i64, String)> = db
            .prepare(
                "SELECT id, position, json_extract(body, '$.name') FROM study_chapters
                 WHERE study = 's1' ORDER BY position",
            )
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            chapters,
            [
                ("c".into(), 0, "Main".into()),
                ("c~1".into(), 1, "Side".into()),
                ("d".into(), 2, "Third".into()),
            ]
        );
        let moved: Option<String> = db
            .query_row(
                "SELECT json_extract(body, '$.chapters') FROM studies WHERE id = 's1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(moved, None, "the study's row no longer holds its chapters");
        let damaged: String = db
            .query_row("SELECT body FROM studies WHERE id = 's2'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(damaged, "{not json");
        let refused = db.execute(
            "INSERT INTO study_chapters (study, id, position, body) VALUES ('s1', 'd', 3, '{}')",
            [],
        );
        assert!(refused.is_err());
    }

    #[test]
    fn appends_a_one_time_backfill_migration_without_losing_completed_games() {
        let db = Connection::open_in_memory().unwrap();
        let backfill = MIGRATIONS
            .iter()
            .position(|sql| sql.contains("CREATE TABLE pending_game_sync"))
            .unwrap();
        for sql in &MIGRATIONS[..backfill] {
            db.execute_batch(sql).unwrap();
        }
        db.execute_batch(&format!("PRAGMA user_version = {backfill}"))
            .unwrap();
        db.execute_batch(
            "INSERT INTO accounts (username, connected, lastSyncedAt) VALUES ('Alice', 1, 1000);",
        )
        .unwrap();
        for (id, status) in [("Pending1", "started"), ("Finished", "mate")] {
            db.execute(
                "INSERT INTO games (account, id, createdAt, lastMoveAt, rated, speed, perf, status, color, opponent, moves) VALUES ('Alice', ?1, 1, 1, 1, 'blitz', 'blitz', ?2, 'white', 'Bob', 'e4')",
                [id, status],
            )
            .unwrap();
        }
        migrate(&db).unwrap();
        let synced: Option<i64> = db
            .query_row("SELECT lastSyncedAt FROM accounts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(synced, None);
        let pending: String = db
            .query_row("SELECT id FROM pending_game_sync", [], |row| row.get(0))
            .unwrap();
        assert_eq!(pending, "Pending1");
        let finished: String = db
            .query_row("SELECT id FROM games", [], |row| row.get(0))
            .unwrap();
        assert_eq!(finished, "Finished");
        db.execute_batch("UPDATE accounts SET lastSyncedAt = 2000")
            .unwrap();
        migrate(&db).unwrap();
        let synced: Option<i64> = db
            .query_row("SELECT lastSyncedAt FROM accounts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(synced, Some(2000));
    }
}
