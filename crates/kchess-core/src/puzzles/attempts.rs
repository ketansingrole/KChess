use kchess_contracts::types::{
    Puzzle, PuzzleAttempt, PuzzleAttemptInputFields, PuzzleCard, PuzzleProgress,
    PuzzleProgressQueryFields, PuzzleTotals, PuzzleWrongMove,
};
use rusqlite::{Connection, Row, params};

use crate::store::sql::Sql as _;
use kchess_contracts::error::Result;
use kchess_domain::variant::Variant;

use kchess_domain::trainer::puzzle_progress::{
    Outcome, Verdict, classify, day_streak, moves, review_card,
};

pub(crate) fn create_schema(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS puzzle_attempts (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  day TEXT NOT NULL,
  puzzle_id TEXT NOT NULL,
  fen TEXT NOT NULL,
  last_move TEXT,
  solution TEXT NOT NULL,
  rating INTEGER NOT NULL,
  themes TEXT NOT NULL,
  game_id TEXT,
  mode TEXT NOT NULL,
  retry INTEGER NOT NULL,
  outcome TEXT NOT NULL,
  hinted INTEGER NOT NULL,
  found INTEGER NOT NULL,
  total INTEGER NOT NULL,
  tried INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_puzzle_attempts_day ON puzzle_attempts(day);",
    )
    .sql()?;
    let has_wrong_moves = db
        .prepare("SELECT 1 FROM pragma_table_info('puzzle_attempts') WHERE name = 'wrong_moves'")
        .and_then(|mut statement| statement.exists([]))
        .sql()?;
    if !has_wrong_moves {
        db.execute_batch(
            "ALTER TABLE puzzle_attempts ADD COLUMN wrong_moves TEXT NOT NULL DEFAULT ''",
        )
        .sql()?;
    }
    let has_save_key = db
        .prepare("SELECT 1 FROM pragma_table_info('puzzle_attempts') WHERE name = 'save_key'")
        .and_then(|mut statement| statement.exists([]))
        .sql()?;
    if !has_save_key {
        db.execute_batch("ALTER TABLE puzzle_attempts ADD COLUMN save_key TEXT")
            .sql()?;
    }
    db.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_puzzle_attempts_puzzle ON puzzle_attempts(puzzle_id);
         CREATE UNIQUE INDEX IF NOT EXISTS idx_puzzle_attempts_save_key
           ON puzzle_attempts(save_key) WHERE save_key IS NOT NULL;",
    )
    .sql()?;
    db.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_puzzle_attempts_first
           ON puzzle_attempts(retry, day, outcome, found, tried);
         CREATE INDEX IF NOT EXISTS idx_puzzle_attempts_outcome
           ON puzzle_attempts(outcome, puzzle_id);",
    )
    .sql()?;
    Ok(())
}

pub(crate) const RECENT: u32 = 10;

pub(crate) fn record(
    db: &Connection,
    attempt: &PuzzleAttemptInputFields,
    at_epoch_ms: i64,
) -> Result<()> {
    let verdict = Verdict {
        win: attempt.win,
        revealed: attempt.revealed,
        hinted: attempt.hinted,
        found: attempt.found,
        wrong: attempt.wrong,
        total: attempt.total,
    };
    let outcome = classify(&verdict);
    let (found, tried) = moves(outcome, &verdict);
    let puzzle = &attempt.puzzle;
    let wrong_moves: Vec<String> = attempt
        .wrong_moves
        .iter()
        .flatten()
        .map(|entry| format!("{}:{}", entry.index, entry.uci))
        .collect();
    db.execute(
        "INSERT INTO puzzle_attempts (at, day, puzzle_id, fen, last_move, solution, rating, themes,
            game_id, mode, retry, outcome, hinted, found, total, tried, wrong_moves, save_key)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
         ON CONFLICT DO NOTHING",
        params![
            at_epoch_ms,
            attempt.day,
            puzzle.id,
            puzzle.fen,
            puzzle.last_move,
            puzzle.solution.join(" "),
            puzzle.rating as i64,
            puzzle.themes.join(" "),
            puzzle.game_id,
            attempt.mode.as_str(),
            attempt.retry,
            outcome.name(),
            attempt.hinted,
            found,
            attempt.total.max(found),
            tried,
            wrong_moves.join(" "),
            attempt.key,
        ],
    )
    .sql()?;
    Ok(())
}

fn words(text: &str) -> Vec<&str> {
    text.split(' ').filter(|word| !word.is_empty()).collect()
}

fn attempt_from(row: &Row<'_>) -> rusqlite::Result<PuzzleAttempt> {
    let solution: String = row.get("solution")?;
    let themes: String = row.get("themes")?;
    let owned = |text: &str| words(text).into_iter().map(str::to_owned).collect();
    let puzzle = Puzzle {
        id: row.get("puzzle_id")?,
        fen: row.get("fen")?,
        last_move: row.get("last_move")?,
        solution: owned(&solution),
        rating: row.get::<_, i64>("rating")? as f64,
        themes: owned(&themes),
        plays: None,
        game_id: row.get("game_id")?,
        variant: Variant::Standard,
    };
    let wrong_moves: String = row.get("wrong_moves")?;
    let wrong_moves: Vec<PuzzleWrongMove> = words(&wrong_moves)
        .into_iter()
        .filter_map(|word| {
            let (index, uci) = word.split_once(':')?;
            Some(PuzzleWrongMove {
                index: index.parse().ok()?,
                uci: uci.to_owned(),
            })
        })
        .collect();
    let found: u32 = row.get("found")?;
    Ok(PuzzleAttempt {
        id: row.get("id")?,
        at: row.get("at")?,
        day: row.get("day")?,
        puzzle,
        mode: word_column(row, "mode")?,
        retry: row.get("retry")?,
        outcome: word_column(row, "outcome")?,
        hinted: row.get("hinted")?,
        found,
        wrong: row.get::<_, u32>("tried")?.saturating_sub(found),
        total: row.get("total")?,
        wrong_moves: (!wrong_moves.is_empty()).then_some(wrong_moves),
    })
}

fn word_column<T: serde::de::DeserializeOwned>(row: &Row<'_>, column: &str) -> rusqlite::Result<T> {
    let word: String = row.get(column)?;
    serde_json::from_value(serde_json::Value::String(word)).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, error.into())
    })
}

const DAY_TOTALS: &str = "SELECT outcome, COUNT(*), SUM(found), SUM(tried) FROM puzzle_attempts
     WHERE retry = 0 AND day = ?1 GROUP BY outcome";

const ALL_TOTALS: &str = "SELECT outcome, COUNT(*), SUM(found), SUM(tried) FROM puzzle_attempts
     WHERE retry = 0 GROUP BY outcome";

const SOLVED_DAYS: &str = "SELECT DISTINCT day FROM puzzle_attempts
     WHERE retry = 0 AND outcome IN ('solved', 'hinted')";

const MISSED_PUZZLES: &str = "SELECT * FROM puzzle_attempts WHERE puzzle_id IN
       (SELECT puzzle_id FROM puzzle_attempts WHERE outcome IN ('partial', 'missed', 'revealed'))
     ORDER BY puzzle_id, at, id";

fn totals(db: &Connection, day: Option<&str>) -> Result<PuzzleTotals> {
    let mut statement = db
        .prepare(if day.is_some() {
            DAY_TOTALS
        } else {
            ALL_TOTALS
        })
        .sql()?;
    let rows = statement
        .query_map(rusqlite::params_from_iter(day), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .sql()?;
    let (mut attempts, mut found, mut tried) = (0, 0, 0);
    let mut by = [0i64; 5];
    for row in rows {
        let (outcome, count, moves_found, moves_tried) = row.sql()?;
        let Some(outcome) = Outcome::parse(&outcome) else {
            continue;
        };
        by[outcome as usize] += count;
        attempts += count;
        found += moves_found;
        tried += moves_tried;
    }
    Ok(PuzzleTotals {
        attempts,
        solved: by[Outcome::Solved as usize],
        hinted: by[Outcome::Hinted as usize],
        partial: by[Outcome::Partial as usize],
        missed: by[Outcome::Missed as usize],
        revealed: by[Outcome::Revealed as usize],
        moves_found: found,
        moves_tried: tried,
    })
}

pub(crate) fn progress(
    db: &Connection,
    query: &PuzzleProgressQueryFields,
) -> Result<PuzzleProgress> {
    let mut statement = db
        .prepare("SELECT * FROM puzzle_attempts ORDER BY id DESC LIMIT ?1")
        .sql()?;
    let recent = statement
        .query_map(params![query.limit], attempt_from)
        .sql()?
        .collect::<rusqlite::Result<Vec<PuzzleAttempt>>>()
        .sql()?;
    let mut statement = db.prepare(SOLVED_DAYS).sql()?;
    let days = statement
        .query_map([], |row| row.get::<_, String>(0))
        .sql()?
        .collect::<rusqlite::Result<Vec<String>>>()
        .sql()?;
    let streak = day_streak(days.iter().map(String::as_str), &query.today);
    Ok(PuzzleProgress {
        recent,
        day_streak: streak.current,
        best_day_streak: streak.best,
        today: totals(db, Some(&query.today))?,
        all: totals(db, None)?,
    })
}

pub(crate) fn schedule(db: &Connection) -> Result<Vec<PuzzleCard>> {
    let mut statement = db.prepare(MISSED_PUZZLES).sql()?;
    let rows = statement
        .query_map([], |row| {
            let outcome: String = row.get("outcome")?;
            Ok((attempt_from(row)?, outcome))
        })
        .sql()?;
    let mut puzzles: Vec<(Puzzle, Vec<(Outcome, f64)>)> = Vec::new();
    for row in rows {
        let (attempt, outcome) = row.sql()?;
        let Some(outcome) = Outcome::parse(&outcome) else {
            continue;
        };
        let answer = (outcome, attempt.at as f64);
        match puzzles.last_mut() {
            Some((puzzle, answers)) if puzzle.id == attempt.puzzle.id => {
                *puzzle = attempt.puzzle;
                answers.push(answer);
            }
            _ => puzzles.push((attempt.puzzle, vec![answer])),
        }
    }
    let mut cards: Vec<PuzzleCard> = puzzles
        .into_iter()
        .filter_map(|(puzzle, answers)| {
            Some(PuzzleCard {
                puzzle,
                card: review_card(answers)?,
            })
        })
        .collect();
    cards.sort_by(|a, b| a.card.due.total_cmp(&b.card.due));
    Ok(cards)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kchess_contracts::types::PuzzleTrainMode;
    use serde_json::{Value, json};

    fn attempt(
        day: &str,
        win: bool,
        found: u32,
        revealed: bool,
        retry: bool,
    ) -> PuzzleAttemptInputFields {
        PuzzleAttemptInputFields {
            puzzle: Puzzle {
                id: "abc12".into(),
                fen: "6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1".into(),
                last_move: Some("e7e8".into()),
                solution: vec!["d1d8".into()],
                rating: 1500.0,
                themes: vec!["mateIn1".into(), "short".into()],
                plays: None,
                game_id: None,
                variant: Variant::Standard,
            },
            mode: PuzzleTrainMode::Practice,
            retry,
            win,
            revealed,
            hinted: false,
            found,
            wrong: u32::from(!win && !revealed),
            total: 3,
            day: day.into(),
            wrong_moves: None,
            key: None,
        }
    }

    fn setup() -> Connection {
        let db = Connection::open_in_memory().expect("memory db");
        create_schema(&db).expect("schema");
        db
    }

    fn query(today: &str) -> PuzzleProgressQueryFields {
        PuzzleProgressQueryFields {
            today: today.into(),
            limit: 10,
        }
    }

    fn progress_at(db: &Connection, today: &str) -> Value {
        serde_json::to_value(progress(db, &query(today)).expect("progress")).expect("json")
    }

    #[test]
    fn keeps_what_was_played_at_each_wrong_first_try() {
        let db = setup();
        let mut missed = attempt("2026-10-19", false, 1, false, false);
        missed.wrong_moves = Some(vec![
            PuzzleWrongMove {
                index: 0,
                uci: "d1d7".into(),
            },
            PuzzleWrongMove {
                index: 2,
                uci: "g1h1".into(),
            },
        ]);
        record(&db, &missed, 1).expect("record");
        record(&db, &attempt("2026-10-19", true, 3, false, false), 2).expect("record");
        let recent = progress_at(&db, "2026-10-19")["recent"].clone();
        assert!(recent[0].get("wrongMoves").is_none());
        assert_eq!(
            recent[1]["wrongMoves"],
            json!([{ "index": 0, "uci": "d1d7" }, { "index": 2, "uci": "g1h1" }])
        );
    }

    #[test]
    fn adds_the_wrong_moves_to_a_log_from_before_them() {
        let db = Connection::open_in_memory().expect("memory db");
        db.execute_batch(
            "CREATE TABLE puzzle_attempts (id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL,
               day TEXT NOT NULL, puzzle_id TEXT NOT NULL, fen TEXT NOT NULL, last_move TEXT,
               solution TEXT NOT NULL, rating INTEGER NOT NULL, themes TEXT NOT NULL, game_id TEXT,
               mode TEXT NOT NULL, retry INTEGER NOT NULL, outcome TEXT NOT NULL,
               hinted INTEGER NOT NULL, found INTEGER NOT NULL, total INTEGER NOT NULL,
               tried INTEGER NOT NULL);
             INSERT INTO puzzle_attempts (at, day, puzzle_id, fen, solution, rating, themes, mode,
               retry, outcome, hinted, found, total, tried)
             VALUES (1, '2026-10-19', 'abc12', '6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1', 'd1d8',
               1500, 'mateIn1', 'practice', 0, 'missed', 0, 0, 1, 1);",
        )
        .expect("earlier log");
        create_schema(&db).expect("migrated");
        create_schema(&db).expect("migrated again");
        let recent = progress_at(&db, "2026-10-19")["recent"].clone();
        assert_eq!(recent[0]["outcome"], "missed");
        assert!(recent[0].get("wrongMoves").is_none());
    }

    #[test]
    fn the_schema_is_appended_to_an_earlier_database() {
        let db = Connection::open_in_memory().expect("memory db");
        db.execute_batch("CREATE TABLE puzzles (id TEXT PRIMARY KEY);")
            .expect("old schema");
        create_schema(&db).expect("migrated");
        record(&db, &attempt("2026-10-19", true, 3, false, false), 1).expect("record");
        create_schema(&db).expect("migrated again");
        assert_eq!(progress_at(&db, "2026-10-19")["all"]["attempts"], 1);
    }

    #[test]
    fn an_attempt_saved_again_under_its_key_counts_once() {
        let db = setup();
        let keyed = PuzzleAttemptInputFields {
            key: Some("k-1".into()),
            ..attempt("2026-10-19", true, 3, false, false)
        };
        record(&db, &keyed, 1).expect("record");
        record(&db, &keyed, 2).expect("record again");
        record(&db, &attempt("2026-10-19", false, 0, false, false), 3).expect("record");
        record(&db, &attempt("2026-10-19", false, 0, false, false), 4).expect("record");
        let all = progress_at(&db, "2026-10-19")["all"].clone();
        assert_eq!(all["attempts"], 3);
    }

    #[test]
    fn a_log_from_before_save_keys_takes_them() {
        let db = Connection::open_in_memory().expect("memory db");
        db.execute_batch(
            "CREATE TABLE puzzle_attempts (id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL,
               day TEXT NOT NULL, puzzle_id TEXT NOT NULL, fen TEXT NOT NULL, last_move TEXT,
               solution TEXT NOT NULL, rating INTEGER NOT NULL, themes TEXT NOT NULL, game_id TEXT,
               mode TEXT NOT NULL, retry INTEGER NOT NULL, outcome TEXT NOT NULL,
               hinted INTEGER NOT NULL, found INTEGER NOT NULL, total INTEGER NOT NULL,
               tried INTEGER NOT NULL, wrong_moves TEXT NOT NULL DEFAULT '');",
        )
        .expect("earlier log");
        create_schema(&db).expect("migrated");
        create_schema(&db).expect("migrated again");
        let keyed = PuzzleAttemptInputFields {
            key: Some("k-2".into()),
            ..attempt("2026-10-19", true, 3, false, false)
        };
        record(&db, &keyed, 1).expect("record");
        record(&db, &keyed, 2).expect("record again");
        assert_eq!(progress_at(&db, "2026-10-19")["all"]["attempts"], 1);
    }

    #[test]
    fn missed_puzzles_come_back_by_their_attempts() {
        const DAY: i64 = 86_400_000;
        let t = 1_800_000_000_000_i64;
        let db = setup();
        let played = |id: &str, rating: f64, win: bool, retry: bool, at: i64| {
            let mut attempt = attempt("2026-12-01", win, u32::from(win) * 3, false, retry);
            attempt.puzzle.id = id.into();
            attempt.puzzle.rating = rating;
            record(&db, &attempt, at).expect("record");
        };
        played("later", 1500.0, false, false, t);
        played("later", 1510.0, true, true, t + DAY);
        played("sooner", 1600.0, false, false, t + 60_000);
        played("solved", 1700.0, true, false, t);
        played("solved", 1700.0, true, true, t + DAY);
        let cards: Vec<(String, f64, i64, u32)> = schedule(&db)
            .expect("schedule")
            .into_iter()
            .map(|card| {
                let rating = card.puzzle.rating as i64;
                (card.puzzle.id, card.card.due, rating, card.card.reps)
            })
            .collect();
        assert_eq!(
            cards,
            [
                ("sooner".into(), (t + 60_000 + DAY) as f64, 1600, 0),
                ("later".into(), (t + 3 * DAY) as f64, 1510, 1),
            ]
        );
    }
}
