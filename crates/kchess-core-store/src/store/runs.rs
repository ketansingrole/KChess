use kchess_contracts::types::{
    Keyed, RunBest, RunCard, RunDetail, RunInput, RunKind, RunRecord, RunSaved, RunSummary,
};
use kchess_domain::training::repetition;
use rusqlite::{Connection, params};
use serde_json::{Map, Value};

use super::library::js_json;
use super::sql::Sql as _;
use crate::host::{Host, Level};
use crate::time::now_ms;
use kchess_contracts::error::{CoreError, Result};

const RECENT_RUNS_LISTED: i64 = 20;

pub fn run_summary(host: &dyn Host, db: &Connection, kind: RunKind) -> Result<RunSummary> {
    let mut best = Keyed::default();
    let mut statement = db
        .prepare(
            "SELECT variant, MAX(score) AS score,
               (SELECT r2.playedAt FROM runs r2 WHERE r2.kind = r.kind AND r2.variant = r.variant
                 ORDER BY r2.score DESC, r2.playedAt ASC LIMIT 1) AS playedAt
             FROM runs r WHERE kind = ?1 GROUP BY variant",
        )
        .sql()?;
    let rows = statement
        .query_map(params![kind.as_str()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, f64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .sql()?;
    for row in rows {
        let (variant, score, played_at) = row.sql()?;
        best.0.push((variant, RunBest { score, played_at }));
    }

    let mut recent = Vec::new();
    let mut statement = db
        .prepare("SELECT id, kind, variant, score, detail, playedAt FROM runs WHERE kind = ?1 ORDER BY playedAt DESC, id DESC LIMIT ?2")
        .sql()?;
    let rows = statement
        .query_map(params![kind.as_str(), RECENT_RUNS_LISTED], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })
        .sql()?;
    for row in rows {
        let (id, variant, score, detail, played_at) = row.sql()?;
        let detail = match serde_json::from_str::<Map<String, Value>>(&detail) {
            Ok(detail) => Keyed(
                detail
                    .into_iter()
                    .filter_map(|(key, value)| Some((key, serde_json::from_value(value).ok()?)))
                    .collect(),
            ),
            Err(cause) => {
                host.log(
                    Level::Debug,
                    "runs",
                    &format!("Run row has invalid detail JSON: {cause}"),
                );
                RunDetail::default()
            }
        };
        recent.push(RunRecord {
            id,
            kind,
            variant,
            score,
            detail,
            played_at,
        });
    }

    let total: i64 = db
        .query_row(
            "SELECT COUNT(*) AS n FROM runs WHERE kind = ?1",
            params![kind.as_str()],
            |row| row.get(0),
        )
        .sql()?;
    Ok(RunSummary {
        kind,
        best,
        recent,
        total,
    })
}

pub fn save_run(host: &dyn Host, db: &Connection, run: &RunInput) -> Result<RunSaved> {
    let (kind, variant, score) = (run.kind.as_str(), run.variant.as_str(), run.score);
    let detail = js_json(&serde_json::to_value(&run.detail).map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_SAVE_THE_RUN, cause)
    })?);
    let key = run.key.as_deref();
    let previous: Option<f64> = db
        .query_row(
            "SELECT MAX(score) AS score FROM runs
             WHERE kind = ?1 AND variant = ?2 AND (?3 IS NULL OR saveKey IS NOT ?3)",
            params![kind, variant, key],
            |row| row.get(0),
        )
        .sql()?;
    db.execute(
        "INSERT INTO runs (kind, variant, score, detail, playedAt, saveKey)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT DO NOTHING",
        params![kind, variant, score, detail, now_ms(), key],
    )
    .sql()?;
    let is_best = score > 0.0 && previous.is_none_or(|best| score > best);
    Ok(RunSaved {
        summary: run_summary(host, db, run.kind)?,
        is_best,
    })
}

pub fn run_schedule(db: &Connection, kind: RunKind) -> Result<Vec<RunCard>> {
    let mut statement = db
        .prepare(
            "SELECT variant, score, playedAt FROM runs
             WHERE kind = ?1 AND variant IN
               (SELECT variant FROM runs WHERE kind = ?1 AND score <= 0)
             ORDER BY variant, playedAt, id",
        )
        .sql()?;
    let rows = statement
        .query_map(params![kind.as_str()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, f64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .sql()?;
    let mut answers: Vec<(String, Vec<(bool, f64)>)> = Vec::new();
    for row in rows {
        let (variant, score, played_at) = row.sql()?;
        let answer = (score > 0.0, played_at as f64);
        match answers.last_mut() {
            Some((last, list)) if *last == variant => list.push(answer),
            _ => answers.push((variant, vec![answer])),
        }
    }
    let mut cards: Vec<RunCard> = answers
        .into_iter()
        .filter_map(|(variant, answers)| {
            Some(RunCard {
                variant,
                card: repetition::replay(answers)?,
            })
        })
        .collect();
    cards.sort_by(|a, b| a.card.due.total_cmp(&b.card.due));
    Ok(cards)
}

pub fn clear_runs(db: &Connection, kind: Option<RunKind>) -> Result<()> {
    match kind {
        Some(kind) => db.execute("DELETE FROM runs WHERE kind = ?1", params![kind.as_str()]),
        None => db.execute("DELETE FROM runs", []),
    }
    .map(|_| ())
    .sql()
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_host::TestHost;
    use serde_json::json;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::store::migrations::migrate(&db).unwrap();
        db
    }

    fn save(db: &Connection, host: &TestHost, mut sent: Value) -> Value {
        sent.as_object_mut()
            .unwrap()
            .entry("variant")
            .or_insert(json!(""));
        sent.as_object_mut()
            .unwrap()
            .entry("detail")
            .or_insert(json!({}));
        let run: RunInput = serde_json::from_value(sent).unwrap();
        serde_json::to_value(save_run(host, db, &run).unwrap()).unwrap()
    }

    fn summary(db: &Connection, host: &TestHost, kind: RunKind) -> Value {
        serde_json::to_value(run_summary(host, db, kind).unwrap()).unwrap()
    }

    #[test]
    fn a_saved_run_is_stored_as_before() {
        let db = database();
        let host = TestHost::default();
        save(
            &db,
            &host,
            json!({ "kind": "storm", "variant": "3min", "score": 21,
                    "detail": { "moves": 30, "accuracy": 87.5, "combo": 4, "hard": true } }),
        );
        let row: (String, String, f64, String) = db
            .query_row("SELECT kind, variant, score, detail FROM runs", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap();
        assert_eq!(
            row,
            (
                "storm".into(),
                "3min".into(),
                21.0,
                r#"{"moves":30,"accuracy":87.5,"combo":4,"hard":true}"#.into()
            )
        );
        assert_eq!(
            summary(&db, &host, RunKind::Storm)["recent"][0]["detail"],
            json!({ "moves": 30, "accuracy": 87.5, "combo": 4, "hard": true })
        );
    }

    fn rows(db: &Connection) -> i64 {
        db.query_row("SELECT COUNT(*) FROM runs", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn a_run_saved_again_under_its_key_is_kept_once_and_answers_the_same() {
        let db = database();
        let host = TestHost::default();
        save(&db, &host, json!({ "kind": "storm", "score": 10 }));
        let run = json!({ "kind": "storm", "score": 21, "key": "a1b2-c3" });
        let first = save(&db, &host, run.clone());
        let again = save(&db, &host, run);
        assert_eq!(rows(&db), 2);
        assert_eq!(first["isBest"], json!(true));
        assert_eq!(again, first);
    }

    #[test]
    fn runs_without_a_key_are_each_kept_and_a_new_key_is_a_new_run() {
        let db = database();
        let host = TestHost::default();
        save(&db, &host, json!({ "kind": "storm", "score": 5 }));
        save(&db, &host, json!({ "kind": "storm", "score": 5 }));
        save(
            &db,
            &host,
            json!({ "kind": "storm", "score": 7, "key": "one" }),
        );
        let other = save(
            &db,
            &host,
            json!({ "kind": "storm", "score": 7, "key": "two" }),
        );
        assert_eq!(rows(&db), 4);
        assert_eq!(other["isBest"], json!(false));
    }

    #[test]
    fn a_key_that_is_not_letters_digits_and_hyphens_is_refused() {
        for key in [json!(""), json!("has space"), json!("x".repeat(65))] {
            let sent =
                json!({ "kind": "storm", "variant": "", "score": 1, "detail": {}, "key": key });
            assert!(RunInput::try_from(sent).is_err(), "{key}");
        }
    }

    #[test]
    fn missed_drills_come_back_by_their_runs() {
        let db = database();
        let run = |kind: &str, variant: &str, score: f64, at: i64| {
            db.execute(
                "INSERT INTO runs (kind, variant, score, detail, playedAt) VALUES (?1, ?2, ?3, '{}', ?4)",
                params![kind, variant, score, at],
            )
            .unwrap();
        };
        const DAY: i64 = 86_400_000;
        let now = 1_800_000_000_000_i64;
        run("endgame", "kr-vs-k", 0.0, now);
        run("endgame", "kr-vs-k", 1.0, now + 60_000);
        run(
            "endgame",
            "own:8/8/8/8/8/8/1k6/R3K3 w - - 0 1",
            0.0,
            now + 120_000,
        );
        run("endgame", "kq-vs-k", 1.0, now);
        run("lesson", "opposition-1", 0.0, now);
        let cards = run_schedule(&db, RunKind::Endgame).unwrap();
        let due: Vec<(&str, f64, u32)> = cards
            .iter()
            .map(|card| (card.variant.as_str(), card.card.due, card.card.lapses))
            .collect();
        assert_eq!(
            due,
            [
                (
                    "own:8/8/8/8/8/8/1k6/R3K3 w - - 0 1",
                    (now + 120_000) as f64,
                    1
                ),
                ("kr-vs-k", (now + 60_000 + DAY) as f64, 1),
            ]
        );
        assert!(run_schedule(&db, RunKind::Storm).unwrap().is_empty());
    }
}
