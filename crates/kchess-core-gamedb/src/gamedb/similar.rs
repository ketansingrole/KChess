use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use rusqlite::{Connection, OptionalExtension as _};
use shakmaty::Position as _;
use shakmaty::fen::Fen;

use super::scan::{self, Seen};
use super::search;
use crate::store::sql::Sql as _;
use crate::tasks::lock;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{GameDbFoundGame, GameDbQueryFields, GameDbSimilarGame};
use kchess_domain::gamedb::similar::{LEAST_SIMILAR, Likeness};
use kchess_domain::{gamedb, rules};

pub(crate) const FOUND: usize = 20;

struct Nearest {
    percent: u8,
    ply: u32,
}

type ListedOnce = (i64, i64, usize);

#[derive(Default)]
struct Best {
    games: Mutex<BTreeMap<u8, HashSet<ListedOnce>>>,
    least: AtomicU8,
}

impl Best {
    fn least_worth_reading(&self) -> u8 {
        self.least.load(Ordering::Relaxed).max(LEAST_SIMILAR)
    }

    fn next_database(&mut self) {
        self.games = Mutex::default();
    }

    fn found(&self, percent: u8, game: &Seen) {
        if percent <= self.least.load(Ordering::Relaxed) {
            return;
        }
        let mut games = lock(&self.games);
        let listed_once = (game.white, game.black, game.moves.len());
        games.entry(percent).or_default().insert(listed_once);
        let mut better: HashSet<&ListedOnce> = HashSet::new();
        let least = games.iter().rev().find_map(|(percent, games)| {
            better.extend(games);
            (better.len() >= FOUND).then_some(*percent)
        });
        if let Some(least) = least {
            self.least.fetch_max(least, Ordering::Relaxed);
            games.retain(|percent, _| *percent > least);
        }
    }
}

fn nearest(likeness: &Likeness, best: &Best, game: &Seen) -> Option<Nearest> {
    let start = gamedb::start_of(game.fen)?;
    let mut nearest: Option<Nearest> = None;
    let mut reached_itself = false;
    let mut over = best.least_worth_reading() - 1;
    let mut look = |board: &shakmaty::Board, ply: u32| {
        if likeness.is_the_position(board) {
            reached_itself = true;
        } else if let Some(percent) = likeness.better_than(over, board)
            && percent > over
        {
            over = percent;
            nearest = Some(Nearest { percent, ply });
        }
        !reached_itself && likeness.still_possible(over, board)
    };
    let mut pos = start;
    let mut on = look(pos.board(), 0);
    for (ply, &byte) in (1..).zip(game.moves) {
        if !on {
            break;
        }
        pos.play_unchecked(gamedb::coded_move(&pos, byte)?);
        on = look(pos.board(), ply);
    }
    let nearest = nearest.filter(|_| !reached_itself)?;
    best.found(nearest.percent, game);
    Some(nearest)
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
    let mut best = Best::default();
    let mut near = Vec::new();
    for (index, (_, db)) in databases.iter().enumerate() {
        best.next_database();
        let games = scan::candidates(db, &GameDbQueryFields::default())?;
        let found = scan::scanned(db, &games, stop, |game| nearest(&likeness, &best, game))?;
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

    #[tokio::test]
    async fn versions_of_one_game_do_not_crowd_out_the_games_after_them() {
        let game = |white: &str, king: &str, moves: &str| {
            format!(
                "[White \"{white}\"]\n[Black \"Other\"]\n[Date \"2024.01.20\"]\n[Result \"1-0\"]\n\
                 [SetUp \"1\"]\n[FEN \"{king}/1P6/8/8/8/8/r7/2R5 w - - 0 1\"]\n\n{moves} 1-0\n\n"
            )
        };
        let (mut versions, mut others) = (String::new(), String::new());
        for rook in ["Rd1", "Rf1", "Rg1", "Rh1"] {
            for reply in ["Ra3", "Ra4", "Ra5", "Ra6", "Ra7", "Rb2"] {
                versions += &game("Versions", "2K1k3", &format!("1. {rook} {reply}"));
            }
        }
        for white in ["One", "Two", "Three"] {
            others += &game(white, "2K2k2", "1. Rd1");
        }
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _) = service(profile.path());
        for (name, pgn) in [("a.pgn", versions), ("b.pgn", others)] {
            imported(&games, source(files.path(), name, pgn.as_bytes())).await;
        }
        let found = games
            .similar("1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1".into())
            .await
            .unwrap();
        let whites: Vec<&str> = found
            .iter()
            .map(|near| near.found.game.white.as_str())
            .collect();
        assert_eq!(whites.len(), 4, "{whites:?}");
        assert_eq!(whites[0], "Versions");
    }
}
