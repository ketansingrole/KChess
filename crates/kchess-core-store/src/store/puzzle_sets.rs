use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    LocalPuzzleQueryFields, Puzzle, PuzzleSet, PuzzleSetAnswerFields, PuzzleSetRound,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::sql::Sql as _;
use crate::time::now_ms;

pub const FEWEST_PUZZLES: usize = 10;

const COLUMNS: &str = "SELECT id, theme, minRating, maxRating, size, createdAt FROM puzzle_sets";

fn gone() -> CoreError {
    CoreError::new(kchess_contracts::said::THAT_PUZZLE_SET_IS_GONE)
        .with_kind(kchess_contracts::ErrorKind::NotFound)
}

fn read(row: &Row<'_>) -> rusqlite::Result<PuzzleSet> {
    Ok(PuzzleSet {
        id: row.get(0)?,
        theme: row.get(1)?,
        min_rating: row.get(2)?,
        max_rating: row.get(3)?,
        puzzles: row.get(4)?,
        created_at: row.get(5)?,
        rounds: Vec::new(),
    })
}

fn with_rounds(db: &Connection, mut set: PuzzleSet) -> Result<PuzzleSet> {
    let mut statement = db
        .prepare_cached(
            "SELECT COUNT(*), SUM(solved), SUM(ms), MAX(answeredAt) FROM puzzle_set_answers
             WHERE setId = ?1 GROUP BY round ORDER BY round",
        )
        .sql()?;
    set.rounds = statement
        .query_map([&set.id], |row| {
            Ok(PuzzleSetRound {
                answered: row.get(0)?,
                solved: row.get(1)?,
                ms: row.get(2)?,
                last_at: row.get(3)?,
            })
        })
        .sql()?
        .collect::<rusqlite::Result<_>>()
        .sql()?;
    Ok(set)
}

fn one(db: &Connection, id: &str) -> Result<Option<PuzzleSet>> {
    db.query_row(&format!("{COLUMNS} WHERE id = ?1"), [id], read)
        .optional()
        .sql()?
        .map(|set| with_rounds(db, set))
        .transpose()
}

pub fn sets(db: &Connection) -> Result<Vec<PuzzleSet>> {
    let mut statement = db
        .prepare(&format!("{COLUMNS} ORDER BY createdAt DESC, id"))
        .sql()?;
    let sets = statement
        .query_map([], read)
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()?;
    sets.into_iter().map(|set| with_rounds(db, set)).collect()
}

pub fn make(
    db: &Connection,
    id: &str,
    query: &LocalPuzzleQueryFields,
    puzzles: &[Puzzle],
) -> Result<PuzzleSet> {
    if let Some(made) = one(db, id)? {
        return Ok(made);
    }
    if puzzles.len() < FEWEST_PUZZLES {
        return Err(CoreError::new(
            kchess_contracts::said::NO_DOWNLOADED_PUZZLES_MATCH,
        ));
    }
    let body = serde_json::to_string(puzzles).map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_SAVE_THE_RUN, cause)
    })?;
    db.execute(
        "INSERT INTO puzzle_sets (id, theme, minRating, maxRating, puzzles, size, createdAt)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            query.theme.as_deref().unwrap_or("mix"),
            query.min_rating,
            query.max_rating,
            body,
            puzzles.len() as i64,
            now_ms()
        ],
    )
    .sql()?;
    one(db, id)?.ok_or_else(gone)
}

pub fn puzzles(db: &Connection, id: &str) -> Result<Vec<Puzzle>> {
    let body: String = db
        .query_row(
            "SELECT puzzles FROM puzzle_sets WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()
        .sql()?
        .ok_or_else(gone)?;
    serde_json::from_str(&body)
        .map_err(|cause| CoreError::caused_by(super::documents::DAMAGED_DOCUMENT, cause))
}

pub fn answer(db: &Connection, answer: &PuzzleSetAnswerFields) -> Result<PuzzleSet> {
    let set = one(db, &answer.set)?.ok_or_else(gone)?;
    if (answer.round, answer.place) != (set.round(), set.place()) {
        return Ok(set);
    }
    db.execute(
        "INSERT INTO puzzle_set_answers (setId, round, place, solved, ms, answeredAt)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            answer.set,
            answer.round,
            answer.place,
            answer.solved,
            answer.ms,
            now_ms()
        ],
    )
    .sql()?;
    with_rounds(db, set)
}

pub fn delete(db: &Connection, id: &str) -> Result<()> {
    db.execute("DELETE FROM puzzle_sets WHERE id = ?1", [id])
        .sql()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        crate::store::migrations::migrate(&db).unwrap();
        db
    }

    fn some(count: usize) -> Vec<Puzzle> {
        (0..count)
            .map(|index| Puzzle {
                id: format!("p{index}"),
                fen: String::new(),
                last_move: None,
                solution: Vec::new(),
                rating: 1500.,
                themes: Vec::new(),
                plays: None,
                game_id: None,
                variant: kchess_domain::variant::Variant::Standard,
            })
            .collect()
    }

    fn query() -> LocalPuzzleQueryFields {
        LocalPuzzleQueryFields {
            theme: Some("fork".into()),
            min_rating: Some(1400),
            max_rating: Some(1800),
            count: 10,
        }
    }

    fn answered(db: &Connection, round: u32, place: u32, solved: bool) -> PuzzleSet {
        let sent = PuzzleSetAnswerFields {
            set: "one".into(),
            round,
            place,
            solved,
            ms: 2_000,
        };
        answer(db, &sent).unwrap()
    }

    #[test]
    fn a_set_keeps_its_puzzles_and_starts_again_after_the_last() {
        let db = database();
        let set = make(&db, "one", &query(), &some(10)).unwrap();
        assert_eq!((set.puzzles, set.round(), set.place()), (10, 1, 0));
        for place in 0..10 {
            answered(&db, 1, place, place != 3);
        }
        let set = answered(&db, 2, 0, true);
        assert_eq!((set.round(), set.place()), (2, 1));
        let first = set.rounds[0];
        assert_eq!((first.answered, first.solved, first.ms), (10, 9, 20_000));
        assert_eq!(puzzles(&db, "one").unwrap(), some(10));
        assert_eq!(sets(&db).unwrap(), [set]);
    }

    #[test]
    fn an_answer_or_a_set_sent_again_counts_once() {
        let db = database();
        make(&db, "one", &query(), &some(10)).unwrap();
        answered(&db, 1, 0, true);
        let set = answered(&db, 1, 0, false);
        assert_eq!((set.rounds[0].answered, set.rounds[0].solved), (1, 1));
        let again = make(&db, "one", &query(), &some(12)).unwrap();
        assert_eq!(again, set);
        assert_eq!(
            answered(&db, 1, 5, true).rounds[0].answered,
            1,
            "puzzles are answered in their order"
        );
    }

    #[test]
    fn a_deleted_set_takes_its_answers_with_it() {
        let db = database();
        make(&db, "one", &query(), &some(10)).unwrap();
        answered(&db, 1, 0, true);
        delete(&db, "one").unwrap();
        assert!(sets(&db).unwrap().is_empty());
        assert!(puzzles(&db, "one").is_err());
        let left: i64 = db
            .query_row("SELECT COUNT(*) FROM puzzle_set_answers", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn a_set_of_hardly_any_puzzles_is_refused() {
        assert!(make(&database(), "one", &query(), &some(FEWEST_PUZZLES - 1)).is_err());
    }
}
