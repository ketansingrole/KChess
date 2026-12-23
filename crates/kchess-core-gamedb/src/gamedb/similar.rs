use std::collections::HashSet;
use std::sync::atomic::AtomicBool;

use rusqlite::{Connection, OptionalExtension as _};
use shakmaty::Position as _;
use shakmaty::fen::Fen;

use super::scan::{self, Seen};
use super::search;
use crate::store::sql::Sql as _;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{GameDbFoundGame, GameDbQueryFields, GameDbSimilarGame};
use kchess_domain::gamedb::similar::{LEAST_SIMILAR, Likeness};
use kchess_domain::{gamedb, rules};

pub(crate) const FOUND: usize = 20;

struct Nearest {
    percent: u8,
    ply: u32,
}

fn nearest(likeness: &Likeness, game: &Seen) -> Option<Nearest> {
    let start = gamedb::start_of(game.fen)?;
    let mut nearest: Option<Nearest> = None;
    let mut reached_itself = false;
    let mut ply = 0;
    let mut over = LEAST_SIMILAR - 1;
    let mut look = |board: &shakmaty::Board, ply: u32| {
        if likeness.is_the_position(board) {
            reached_itself = true;
        } else if let Some(percent) = likeness.better_than(over, board)
            && percent > over
        {
            over = percent;
            nearest = Some(Nearest { percent, ply });
        }
        !reached_itself && likeness.still_possible(board)
    };
    if !look(start.board(), 0) {
        return None;
    }
    let read = gamedb::walk_line(&start, game.moves, |pos, m| {
        ply += 1;
        let mut after = pos.clone();
        after.play_unchecked(*m);
        look(after.board(), ply)
    });
    nearest.filter(|_| read && !reached_itself)
}

fn position_at(fen: Option<&str>, moves: &[u8], ply: u32) -> Option<String> {
    let mut pos = gamedb::start_of(fen)?;
    for &code in moves.get(..ply as usize)? {
        let m = gamedb::coded_move(&pos, code)?;
        pos.play_unchecked(m);
    }
    Some(Fen::from_position(&pos, shakmaty::EnPassantMode::Legal).to_string())
}

pub(crate) fn find(
    databases: &[(String, Connection)],
    fen: &str,
    stop: &AtomicBool,
) -> Result<Vec<GameDbSimilarGame>> {
    let Some(wanted) = rules::standard_from_fen(fen) else {
        return Err(CoreError::new(
            kchess_contracts::said::THAT_POSITION_IS_NOT_LEGAL,
        ));
    };
    let likeness = Likeness::to(wanted.board());
    let mut near = Vec::new();
    for (index, (_, db)) in databases.iter().enumerate() {
        let games = scan::candidates(db, &GameDbQueryFields::default())?;
        let found = scan::scanned(db, &games, stop, |game| nearest(&likeness, game))?;
        near.extend(found.into_iter().map(|(game, at)| (index, game, at)));
    }
    near.sort_by_key(|(index, game, at)| {
        (
            std::cmp::Reverse((at.percent, game.rating, game.date)),
            *index,
            game.id,
        )
    });
    let mut similar: Vec<GameDbSimilarGame> = Vec::new();
    let mut listed = HashSet::new();
    for (index, game, at) in near {
        if similar.len() == FOUND {
            break;
        }
        let (id, db) = &databases[index];
        let Some(row) = db
            .prepare_cached(&search::one_game())
            .sql()?
            .query_row([game.id], search::row)
            .optional()
            .sql()?
        else {
            continue;
        };
        if !listed.insert((
            row.white.clone(),
            row.black.clone(),
            row.date.clone(),
            row.plies,
        )) {
            continue;
        }
        let (start, moves): (Option<String>, Vec<u8>) = db
            .query_row(
                "SELECT fen, moves FROM games WHERE id = ?1",
                [game.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .sql()?;
        let Some(fen) = position_at(start.as_deref(), &moves, at.ply) else {
            continue;
        };
        similar.push(GameDbSimilarGame {
            found: GameDbFoundGame {
                database: id.clone(),
                game: row,
            },
            percent: at.percent,
            ply: at.ply,
            fen,
        });
    }
    Ok(similar)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{imported, service, source};
    use kchess_domain::rules;

    const GAMES: &str = r#"[White "Rook"]
[Black "Ending"]
[Result "1-0"]
[FEN "2K1k3/1P6/8/8/8/8/r7/2R5 w - - 0 1"]
[SetUp "1"]

1. Rd1 Ra3 2. Rd4 Ra1 1-0

[White "Same"]
[Black "Position"]
[Result "1-0"]
[FEN "1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1"]
[SetUp "1"]

1. Rd1+ Ke7 1-0

[White "Whole"]
[Black "Board"]
[Result "1/2-1/2"]

1. e4 e5 2. Nf3 Nc6 1/2-1/2
"#;

    #[tokio::test]
    async fn the_nearest_games_come_first_and_the_position_itself_is_left_out() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _) = service(profile.path());
        for name in ["a.pgn", "b.pgn"] {
            imported(&games, source(files.path(), name, GAMES.as_bytes())).await;
        }
        let found = games
            .similar("1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1".into())
            .await
            .unwrap();
        assert_eq!(
            found.len(),
            1,
            "one game in two databases is one: {found:?}"
        );
        let near = &found[0];
        assert_eq!(near.found.game.white, "Rook");
        assert!(near.percent >= 80, "{near:?}");
        assert!(rules::standard_from_fen(&near.fen).is_some());
        assert!(games.similar("nonsense".into()).await.is_err());
    }
}
