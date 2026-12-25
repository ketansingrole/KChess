use crate::time::now_ms;
use std::collections::HashSet;

use kchess_contracts::types::{
    LocalLadderQueryFields, LocalPuzzleQueryFields, Puzzle, PuzzleDbStatus,
};
use rusqlite::{Connection, OptionalExtension, Row, Statement, ToSql, params};
use serde::{Deserialize, Serialize};

use crate::store::sql::{Sql as _, transaction};
use kchess_contracts::error::{CoreError, ErrorKind, Result};
use kchess_domain::variant::Variant;
use kchess_domain::{position, rules};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DbPuzzle {
    pub id: String,
    pub fen: String,
    pub moves: String,
    pub rating: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plays: Option<f64>,
    pub themes: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub openings: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub game_id: String,
}

const COLUMNS: &str =
    "SELECT id, fen, moves, rating, plays, themes, openings, game_id FROM puzzles";
const ANGLES: &str = "(' ' || themes || ' ' || openings || ' ')";

pub(crate) fn create_schema(db: &Connection) -> Result<()> {
    db.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000;
CREATE TABLE IF NOT EXISTS puzzles (id TEXT PRIMARY KEY, fen TEXT NOT NULL, moves TEXT NOT NULL, rating INTEGER NOT NULL, plays INTEGER NOT NULL DEFAULT 0, themes TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS idx_puzzles_rating ON puzzles(rating);
CREATE TABLE IF NOT EXISTS puzzle_meta (id INTEGER PRIMARY KEY CHECK(id = 1), importedAt INTEGER NOT NULL, count INTEGER NOT NULL, bytes INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS worker_meta (id INTEGER PRIMARY KEY CHECK(id = 1));",
    )
    .sql()?;
    let has_openings = db
        .prepare("SELECT 1 FROM pragma_table_info('puzzles') WHERE name = 'openings'")
        .and_then(|mut statement| statement.exists([]))
        .sql()?;
    if !has_openings {
        db.execute_batch("ALTER TABLE puzzles ADD COLUMN openings TEXT NOT NULL DEFAULT ''")
            .sql()?;
    }
    let has_game = db
        .prepare("SELECT 1 FROM pragma_table_info('puzzles') WHERE name = 'game_id'")
        .and_then(|mut statement| statement.exists([]))
        .sql()?;
    if !has_game {
        db.execute_batch("ALTER TABLE puzzles ADD COLUMN game_id TEXT NOT NULL DEFAULT ''")
            .sql()?;
    }
    Ok(())
}

pub(crate) fn read_status(db: &Connection, busy: bool) -> Result<PuzzleDbStatus> {
    struct Meta {
        imported_at: i64,
        count: i64,
    }
    let mut statement = db
        .prepare("SELECT importedAt, count FROM puzzle_meta WHERE id = 1")
        .sql()?;
    let meta = statement
        .query_row([], |row| {
            Ok(Meta {
                imported_at: row.get(0)?,
                count: row.get(1)?,
            })
        })
        .optional()
        .sql()?;
    let installed = meta.as_ref().is_some_and(|meta| meta.count > 0);
    Ok(PuzzleDbStatus {
        installed,
        count: meta.as_ref().map_or(0, |meta| meta.count),
        bytes: if installed { file_bytes(db)? } else { 0 },
        imported_at: meta.as_ref().map(|meta| meta.imported_at),
        busy,
    })
}

pub(crate) fn store_sample(
    db: &Connection,
    rows: &[DbPuzzle],
    cancelled: &dyn Fn() -> bool,
) -> Result<usize> {
    let mut insert = db
        .prepare(
            "INSERT OR IGNORE INTO puzzles (id, fen, moves, rating, plays, themes, openings, game_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .sql()?;
    transaction(db, || write_sample(db, &mut insert, rows, cancelled))
}

fn write_sample(
    db: &Connection,
    insert: &mut Statement<'_>,
    rows: &[DbPuzzle],
    cancelled: &dyn Fn() -> bool,
) -> Result<usize> {
    db.execute_batch("DELETE FROM puzzles").sql()?;
    let mut count: usize = 0;
    for row in rows {
        if puzzle_from_db(row).is_none() {
            continue;
        }
        if cancelled() {
            return Err(CoreError::new(
                kchess_contracts::said::PUZZLE_IMPORT_CANCELLED,
            ));
        }
        let changes = insert
            .execute(params![
                row.id,
                row.fen,
                row.moves,
                row.rating,
                row.plays.unwrap_or(0.0),
                row.themes,
                row.openings,
                row.game_id
            ])
            .sql()?;
        count += changes;
    }
    if count == 0 {
        return Err(CoreError::new(
            kchess_contracts::said::THE_DOWNLOADED_FILE_HELD_NO_USABLE_PUZZLES,
        ));
    }
    if cancelled() {
        return Err(CoreError::new(
            kchess_contracts::said::PUZZLE_IMPORT_CANCELLED,
        ));
    }
    db.execute(
        "INSERT OR REPLACE INTO puzzle_meta (id, importedAt, count) VALUES (1, ?, ?)",
        params![now_ms(), i64::try_from(count).unwrap_or(i64::MAX)],
    )
    .sql()?;
    Ok(count)
}

fn file_bytes(db: &Connection) -> Result<i64> {
    db.query_row(
        "SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()",
        [],
        |row| row.get(0),
    )
    .sql()
}

pub(crate) fn clear_stored(db: &Connection) -> Result<()> {
    transaction(db, || {
        db.execute_batch("DELETE FROM puzzles; DELETE FROM puzzle_meta;")
            .sql()
    })
}

pub(crate) fn compact(db: &Connection) -> Result<()> {
    db.execute_batch("VACUUM").sql()
}

fn require_installed(db: &Connection) -> Result<()> {
    let mut statement = db
        .prepare("SELECT count FROM puzzle_meta WHERE id = 1 AND count > 0")
        .sql()?;
    let found = statement.query_row([], |_| Ok(())).optional().sql()?;
    found.ok_or_else(|| {
        CoreError::new(kchess_contracts::said::THE_PUZZLE_DATABASE_ISNT_DOWNLOADED_YET_DOWNLOAD)
            .with_kind(ErrorKind::NoPuzzleDatabase)
    })
}

fn puzzle_from_db(row: &DbPuzzle) -> Option<Puzzle> {
    let mut tokens = row.moves.split(' ').filter(|token| !token.is_empty());
    let first = tokens.next()?;
    let solution: Vec<String> = tokens.map(str::to_string).collect();
    let start = rules::standard_from_fen(&row.fen)?;
    let normalized = rules::make_fen(&start);
    let position = rules::standard_from_fen(&normalized)?;
    let played = position::play_uci(&position, first)?;
    if solution.is_empty() {
        return None;
    }
    Some(Puzzle {
        id: row.id.clone(),
        fen: played.position.fen,
        last_move: Some(first.to_string()),
        solution,
        rating: row.rating,
        themes: row
            .themes
            .split(' ')
            .filter(|theme| !theme.is_empty())
            .map(str::to_string)
            .collect(),
        plays: row.plays,
        game_id: Some(row.game_id.clone()).filter(|id| !id.is_empty()),
        variant: Variant::Standard,
    })
}

fn to_puzzles(rows: &[DbPuzzle]) -> Vec<Puzzle> {
    rows.iter().filter_map(puzzle_from_db).collect()
}

fn read_row(row: &Row<'_>) -> rusqlite::Result<DbPuzzle> {
    Ok(DbPuzzle {
        id: row.get(0)?,
        fen: row.get(1)?,
        moves: row.get(2)?,
        rating: row.get(3)?,
        plays: Some(row.get(4)?),
        themes: row.get(5)?,
        openings: row.get(6)?,
        game_id: row.get(7)?,
    })
}

fn fetch(db: &Connection, sql: &str, params: &[&dyn ToSql]) -> Result<Vec<DbPuzzle>> {
    let mut statement = db.prepare(sql).sql()?;
    let rows = statement.query_map(params, read_row).sql()?;
    rows.collect::<rusqlite::Result<Vec<_>>>().sql()
}

fn take_random(ids: &mut Vec<i64>, random: &mut dyn FnMut() -> f64) -> Option<i64> {
    let last = ids.len().checked_sub(1)?;
    let drawn = (random() * ids.len() as f64).floor().max(0.0) as usize;
    Some(ids.swap_remove(drawn.min(last)))
}

fn has_theme(row: &DbPuzzle, theme: &str) -> bool {
    format!(" {} {} ", row.themes, row.openings).contains(&format!(" {theme} "))
}

fn pick_window(
    db: &Connection,
    min: f64,
    max: f64,
    used: &HashSet<String>,
    random: &mut dyn FnMut() -> f64,
) -> Result<Vec<Puzzle>> {
    if min > max {
        return Ok(Vec::new());
    }
    let pivot = min + random() * (max - min);
    let rows = fetch(
        db,
        &format!("{COLUMNS} WHERE rating BETWEEN ? AND ? AND rating >= ? LIMIT 8"),
        params![min, max, pivot],
    )?;
    let extra = if rows.len() < 8 {
        let below = fetch(
            db,
            &format!("{COLUMNS} WHERE rating BETWEEN ? AND ? AND rating < ? LIMIT 8"),
            params![min, max, pivot],
        )?;
        below
            .into_iter()
            .filter(|row| !rows.iter().any(|other| other.id == row.id))
            .collect()
    } else {
        Vec::new()
    };
    let mut combined = rows;
    combined.extend(extra);
    Ok(to_puzzles(&combined)
        .into_iter()
        .filter(|puzzle| !used.contains(&puzzle.id))
        .collect())
}

pub(crate) fn query_puzzles(
    db: &Connection,
    query: &LocalPuzzleQueryFields,
    random: &mut dyn FnMut() -> f64,
) -> Result<Vec<Puzzle>> {
    require_installed(db)?;
    let min = query.min_rating.map_or(0.0, f64::from);
    let max = query.max_rating.map_or(4000.0, f64::from);
    let count = query.count as usize;
    if count == 0 {
        return Ok(Vec::new());
    }
    let theme = query
        .theme
        .as_deref()
        .filter(|theme| !theme.is_empty() && *theme != "mix");
    let snapshot = db.unchecked_transaction().sql()?;
    let mut in_range = snapshot
        .prepare("SELECT rowid FROM puzzles WHERE rating BETWEEN ? AND ?")
        .and_then(|mut statement| {
            statement
                .query_map([min, max], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<i64>>>()
        })
        .sql()?;
    let mut by_rowid = snapshot
        .prepare(&format!(
            "{COLUMNS} WHERE rowid = ?1 AND (?2 IS NULL OR {ANGLES} LIKE '% ' || ?2 || ' %')"
        ))
        .sql()?;
    let mut picked: Vec<DbPuzzle> = Vec::new();
    while picked.len() < count
        && let Some(rowid) = take_random(&mut in_range, random)
    {
        let row = by_rowid
            .query_row(params![rowid, theme], read_row)
            .optional()
            .sql()?;
        picked.extend(row.filter(|row| theme.is_none_or(|theme| has_theme(row, theme))));
    }
    Ok(to_puzzles(&picked))
}

fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

pub(crate) fn query_ladder(
    db: &Connection,
    query: &LocalLadderQueryFields,
    random: &mut dyn FnMut() -> f64,
) -> Result<Vec<Puzzle>> {
    require_installed(db)?;
    let mut used: HashSet<String> = HashSet::new();
    let mut ladder: Vec<Puzzle> = Vec::new();
    let (from, to, count) = (
        f64::from(query.from),
        f64::from(query.to),
        f64::from(query.count),
    );
    let mut step = 0.0_f64;
    while step < count {
        let target = js_round(from + ((to - from) * step) / (count - 1.0).max(1.0));
        for reach in [30.0, 80.0, 200.0, 500.0] {
            let pick = pick_window(db, target - reach, target + reach, &used, random)?
                .into_iter()
                .find(|puzzle| !used.contains(&puzzle.id));
            if let Some(pick) = pick {
                used.insert(pick.id.clone());
                ladder.push(pick);
                break;
            }
        }
        step += 1.0;
    }
    Ok(ladder)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    fn seeded(seed: u64) -> impl FnMut() -> f64 {
        let mut state = seed;
        move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 11) as f64 / 9_007_199_254_740_992.0
        }
    }

    fn row(id: &str, rating: f64, themes: &str) -> DbPuzzle {
        DbPuzzle {
            id: id.to_string(),
            fen: FEN.to_string(),
            moves: "e2e4 e7e5 g1f3".to_string(),
            rating,
            plays: Some(10.0),
            themes: themes.to_string(),
            openings: String::new(),
            game_id: String::new(),
        }
    }

    fn setup(count: usize) -> Connection {
        let db = Connection::open_in_memory().expect("in-memory database");
        db.execute_batch(
            "CREATE TABLE puzzles (id TEXT PRIMARY KEY, fen TEXT NOT NULL, moves TEXT NOT NULL, rating INTEGER NOT NULL, plays INTEGER NOT NULL DEFAULT 0, themes TEXT NOT NULL, openings TEXT NOT NULL DEFAULT '', game_id TEXT NOT NULL DEFAULT ''); CREATE INDEX idx_puzzles_rating ON puzzles(rating); CREATE TABLE puzzle_meta (id INTEGER PRIMARY KEY CHECK(id = 1), importedAt INTEGER NOT NULL, count INTEGER NOT NULL, bytes INTEGER NOT NULL DEFAULT 0);",
        )
        .expect("test schema");
        let themes = ["mate", "fork", "pin", "mate mateIn2", "fork pin"];
        let rows: Vec<DbPuzzle> = (0..count)
            .map(|i| {
                row(
                    &format!("p{i:05}"),
                    (800 + ((i * 37) % 1600)) as f64,
                    themes[i % themes.len()],
                )
            })
            .collect();
        store_sample(&db, &rows, &|| false).expect("store sample");
        db
    }

    #[test]
    fn keeps_each_puzzles_source_game_and_adds_its_column_to_an_earlier_database() {
        let db = Connection::open_in_memory().expect("memory db");
        db.execute_batch(
            "CREATE TABLE puzzles (id TEXT PRIMARY KEY, fen TEXT NOT NULL, moves TEXT NOT NULL, rating INTEGER NOT NULL, plays INTEGER NOT NULL DEFAULT 0, themes TEXT NOT NULL, openings TEXT NOT NULL DEFAULT ''); INSERT INTO puzzles (id, fen, moves, rating, plays, themes) VALUES ('old', '6k1/5ppp/8/8/8/8/5PPP/3R2K1 b - - 0 1', 'g8h8 d1d8', 1500, 10, 'mateIn1');",
        )
        .expect("earlier database");
        create_schema(&db).expect("migrated");
        create_schema(&db).expect("migrated again");
        let old = &to_puzzles(&fetch(&db, COLUMNS, &[]).expect("rows"))[0];
        assert_eq!(old.game_id, None);
        let mut from_game = row("new01", 1500.0, "fork");
        from_game.game_id = "787zsVup".into();
        store_sample(&db, &[from_game], &|| false).expect("stored");
        let stored = &to_puzzles(&fetch(&db, COLUMNS, &[]).expect("rows"))[0];
        assert_eq!(stored.game_id.as_deref(), Some("787zsVup"));
    }

    #[test]
    fn adds_the_openings_column_to_an_earlier_database() {
        let db = Connection::open_in_memory().expect("in-memory database");
        db.execute_batch(
            "CREATE TABLE puzzles (id TEXT PRIMARY KEY, fen TEXT NOT NULL, moves TEXT NOT NULL, rating INTEGER NOT NULL, plays INTEGER NOT NULL DEFAULT 0, themes TEXT NOT NULL); INSERT INTO puzzles VALUES ('old', 'x', 'e2e4', 1500, 0, 'fork');",
        )
        .expect("earlier schema");
        create_schema(&db).expect("migrated");
        create_schema(&db).expect("migrated again");
        let openings: String = db
            .query_row("SELECT openings FROM puzzles WHERE id = 'old'", [], |row| {
                row.get(0)
            })
            .expect("old row");
        assert_eq!(openings, "");
    }

    #[test]
    fn an_opening_key_selects_puzzles_like_a_theme() {
        let db = Connection::open_in_memory().expect("in-memory database");
        create_schema(&db).expect("schema");
        let mut rows: Vec<DbPuzzle> = (0..30)
            .map(|i| row(&format!("q{i:03}"), 1500.0, "fork"))
            .collect();
        for row in rows.iter_mut().take(5) {
            row.openings = "Kings_Gambit_Accepted Kings_Gambit_Accepted_Abbazia_Defense".into();
        }
        rows[5].openings = "Kings_Gambit_Accepted_Other".into();
        store_sample(&db, &rows, &|| false).expect("store sample");
        let mut random = seeded(4);
        let puzzles = query_puzzles(
            &db,
            &LocalPuzzleQueryFields {
                theme: Some("Kings_Gambit_Accepted".into()),
                min_rating: None,
                max_rating: None,
                count: 20,
            },
            &mut random,
        )
        .expect("query");
        let mut ids: Vec<&str> = puzzles.iter().map(|p| p.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(ids, ["q000", "q001", "q002", "q003", "q004"]);
        assert_eq!(puzzles[0].themes, ["fork"]);
    }

    #[test]
    fn returns_the_requested_count_within_the_rating_range() {
        let db = setup(500);
        let mut random = seeded(1);
        let puzzles = query_puzzles(
            &db,
            &LocalPuzzleQueryFields {
                theme: None,
                min_rating: Some(1000),
                max_rating: Some(1500),
                count: 20,
            },
            &mut random,
        )
        .expect("query");
        assert_eq!(puzzles.len(), 20);
        for puzzle in &puzzles {
            assert!(puzzle.rating >= 1000.0);
            assert!(puzzle.rating <= 1500.0);
        }
        let ids: HashSet<&str> = puzzles.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids.len(), 20);
    }

    #[test]
    fn a_wide_range_yields_puzzles_from_all_of_it_and_none_twice() {
        let db = Connection::open_in_memory().expect("in-memory database");
        create_schema(&db).expect("schema");
        let rows: Vec<DbPuzzle> = (0..12_000)
            .map(|i| row(&format!("w{i:05}"), 1000.0 + f64::from(i / 10), "fork"))
            .collect();
        store_sample(&db, &rows, &|| false).expect("store sample");
        for theme in [None, Some("fork")] {
            let puzzles = query_puzzles(
                &db,
                &LocalPuzzleQueryFields {
                    theme: theme.map(str::to_string),
                    min_rating: Some(1000),
                    max_rating: Some(2199),
                    count: 400,
                },
                &mut seeded(6),
            )
            .expect("query");
            let ids: HashSet<&str> = puzzles.iter().map(|p| p.id.as_str()).collect();
            assert_eq!(ids.len(), 400);
            for third in 0..3 {
                let from = 1000.0 + 400.0 * f64::from(third);
                let share = puzzles
                    .iter()
                    .filter(|p| p.rating >= from && p.rating < from + 400.0)
                    .count();
                assert!(share > 90, "{share} of 400 from {from}, theme {theme:?}");
            }
        }
    }

    #[test]
    fn asking_for_more_than_the_range_holds_returns_each_match_once() {
        let db = setup(500);
        for (theme, matches) in [(None, 500), (Some("mateIn2"), 100)] {
            let puzzles = query_puzzles(
                &db,
                &LocalPuzzleQueryFields {
                    theme: theme.map(str::to_string),
                    min_rating: None,
                    max_rating: None,
                    count: 1000,
                },
                &mut seeded(7),
            )
            .expect("query");
            let ids: HashSet<&str> = puzzles.iter().map(|p| p.id.as_str()).collect();
            assert_eq!((puzzles.len(), ids.len()), (matches, matches));
        }
    }

    #[test]
    fn matches_whole_theme_tokens_not_substrings() {
        let db = setup(500);
        let mut random = seeded(2);
        let puzzles = query_puzzles(
            &db,
            &LocalPuzzleQueryFields {
                theme: Some("mate".to_string()),
                min_rating: Some(0),
                max_rating: Some(4000),
                count: 30,
            },
            &mut random,
        )
        .expect("query");
        assert!(!puzzles.is_empty());
        for puzzle in &puzzles {
            assert!(puzzle.themes.iter().any(|theme| theme == "mate"));
        }
        let none = query_puzzles(
            &db,
            &LocalPuzzleQueryFields {
                theme: Some("mateIn".to_string()),
                min_rating: Some(0),
                max_rating: Some(4000),
                count: 10,
            },
            &mut random,
        )
        .expect("query");
        assert!(none.is_empty());
    }

    #[test]
    fn query_before_install_is_refused_with_the_app_message_and_its_kind() {
        let db = Connection::open_in_memory().expect("in-memory database");
        create_schema(&db).expect("schema");
        let mut random = seeded(4);
        let error = query_puzzles(
            &db,
            &LocalPuzzleQueryFields {
                theme: None,
                min_rating: None,
                max_rating: None,
                count: 1,
            },
            &mut random,
        )
        .expect_err("not installed");
        assert_eq!(
            error.message,
            "The puzzle database isn't downloaded yet. Download it to train offline."
        );
        assert_eq!(error.kind, Some(ErrorKind::NoPuzzleDatabase));
    }

    #[test]
    fn store_sample_drops_unplayable_rows_and_reports_the_files_size() {
        let db = Connection::open_in_memory().expect("in-memory database");
        create_schema(&db).expect("schema");
        let mut bad_move = row("bad", 1200.0, "mate");
        bad_move.moves = "e2e5 e7e5".to_string();
        let mut no_solution = row("short", 1200.0, "mate");
        no_solution.moves = "e2e4".to_string();
        let good = row("good", 1200.0, "mate");
        let count = store_sample(&db, &[bad_move, no_solution, good], &|| false).expect("store");
        assert_eq!(count, 1);
        let status = read_status(&db, false).expect("status");
        assert!(status.installed);
        assert_eq!(status.count, 1);
        let pages: i64 = db
            .query_row("PRAGMA page_count", [], |row| row.get(0))
            .expect("pages");
        let page: i64 = db
            .query_row("PRAGMA page_size", [], |row| row.get(0))
            .expect("page size");
        assert!(pages > 1);
        assert_eq!(status.bytes, pages * page);
    }

    #[test]
    fn a_ladder_steps_evenly_from_its_first_rating_to_its_last() {
        let db = Connection::open_in_memory().expect("in-memory database");
        create_schema(&db).expect("schema");
        let steps = [1000.0, 1200.0, 1400.0, 1600.0, 1800.0, 2000.0];
        let rows: Vec<DbPuzzle> = (0..21)
            .map(|i| 1000.0 + f64::from(i) * 50.0)
            .chain((0..60).map(|i| 100.0 + f64::from(i) * 10.0))
            .enumerate()
            .map(|(i, rating)| row(&format!("r{i:03}"), rating, "fork"))
            .collect();
        store_sample(&db, &rows, &|| false).expect("store sample");
        for seed in 0..8 {
            let mut random = seeded(seed);
            let ladder = query_ladder(
                &db,
                &LocalLadderQueryFields {
                    from: 1000,
                    to: 2000,
                    count: 6,
                },
                &mut random,
            )
            .expect("ladder");
            let ratings: Vec<f64> = ladder.iter().map(|p| p.rating).collect();
            assert_eq!(ratings, steps, "seed {seed}");
        }
    }

    #[test]
    fn store_sample_keeps_the_old_puzzles_when_cancelled() {
        let db = setup(50);
        let before = read_status(&db, false).expect("status").count;
        let rows: Vec<DbPuzzle> = (0..10)
            .map(|i| row(&format!("new{i}"), 1200.0, "mate"))
            .collect();
        let error = store_sample(&db, &rows, &|| true).expect_err("cancelled");
        assert_eq!(error.message, "Puzzle import cancelled.");
        assert_eq!(read_status(&db, false).expect("status").count, before);
    }
}
