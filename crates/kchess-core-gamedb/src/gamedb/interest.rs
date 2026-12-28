use rusqlite::{Connection, params};

use crate::store::sql::Sql as _;
use kchess_contracts::error::Result;
use kchess_domain::gamedb::{self, interest};
use kchess_domain::result::GameResult;

pub(crate) fn score(
    fen: Option<&str>,
    moves: &[u8],
    outcome: GameResult,
    rating: Option<u16>,
) -> u16 {
    gamedb::start_of(fen).map_or(0, |start| {
        interest::interest(&interest::Played {
            start: &start,
            moves,
            outcome,
            rating,
        })
    })
}

pub(crate) fn keep(db: &Connection, game: i64, score: u16) -> Result<()> {
    db.prepare_cached("INSERT OR REPLACE INTO interest (game, score) VALUES (?1, ?2)")
        .sql()?
        .execute(params![game, score])
        .sql()?;
    Ok(())
}

pub(crate) fn built(db: &Connection) -> Result<bool> {
    super::schema::done(db, "interest_built")
}

pub(crate) fn ensure(db: &Connection) -> Result<()> {
    if built(db)? {
        return Ok(());
    }
    crate::store::sql::transaction(db, || {
        if built(db)? {
            return Ok(());
        }
        let mut scores: Vec<(i64, u16)> = Vec::new();
        super::replayed::each(
            db,
            "TRUE",
            |game| {
                let score = score(game.fen.as_deref(), &game.moves, game.outcome, game.rating);
                (game.id, score)
            },
            |scored| {
                scores.push(scored);
                Ok(())
            },
        )?;
        scores.sort_unstable();
        for (game, score) in scores {
            keep(db, game, score)?;
        }
        db.execute_batch(
            "CREATE INDEX IF NOT EXISTS interest_score ON interest (score, game);
             UPDATE meta SET interest_built = 1 WHERE id = 1;",
        )
        .sql()
    })
}
