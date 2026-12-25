use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

use rusqlite::{Connection, OptionalExtension as _, params};
use shakmaty::Move;
use shakmaty::variant::VariantPosition;

use super::{explore, search};
use crate::store::sql::Sql as _;
use kchess_contracts::error::Result;
use kchess_contracts::types::{GameDbNovelty, NoveltyMove};
use kchess_domain::gamedb;
use kchess_domain::rules;

pub(crate) const PLIES: usize = 200;
const PLAYED: usize = 3;

pub struct Line {
    pub fen: String,
    pub moves: Vec<String>,
    pub white: Option<String>,
    pub black: Option<String>,
    pub from: Option<(String, u64)>,
}

fn played(line: &Line) -> Option<(VariantPosition, Vec<VariantPosition>, Vec<Move>)> {
    let start = rules::standard_from_fen(&line.fen)?;
    let mut pos = start.clone();
    let (mut positions, mut moves) = (Vec::new(), Vec::new());
    for uci in line.moves.iter().take(PLIES) {
        let m = rules::legal_move(&pos, rules::parse_uci(uci)?)?;
        positions.push(pos.clone());
        moves.push(m);
        shakmaty::Position::play_unchecked(&mut pos, m);
    }
    Some((start, positions, moves))
}

fn own_games(
    db: &Connection,
    start: &VariantPosition,
    moves: &[Move],
    line: &Line,
    game: Option<u64>,
) -> Result<Vec<(VariantPosition, Vec<u8>)>> {
    let visible = search::visible(db)?;
    let mut rows: Vec<(Option<String>, Vec<u8>)> = Vec::new();
    if let Some(game) = game {
        rows.extend(
            db.prepare_cached(
                "SELECT fen, moves FROM games
                 WHERE id = ?1 AND import_id <= ?2 AND result IS NOT NULL",
            )
            .sql()?
            .query_row(params![game as i64, visible], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()
            .sql()?,
        );
    }
    if let (Some(white), Some(black), Some(code)) =
        (&line.white, &line.black, gamedb::encode_line(start, moves))
    {
        let mut copies = db
            .prepare_cached(
                "SELECT g.fen, g.moves FROM games g
                 JOIN players w ON w.id = g.white JOIN players b ON b.id = g.black
                 WHERE w.name = ?1 AND b.name = ?2 AND g.moves = ?3 AND g.import_id <= ?4
                   AND g.result IS NOT NULL
                   AND (?5 IS NULL OR g.id != ?5)",
            )
            .sql()?;
        let found = copies
            .query_map(
                params![white, black, code, visible, game.map(|game| game as i64)],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .sql()?
            .collect::<rusqlite::Result<Vec<_>>>()
            .sql()?;
        rows.extend(found);
    }
    Ok(rows
        .into_iter()
        .filter_map(|(fen, code)| {
            let from = gamedb::start_of(fen.as_deref())?;
            (rules::make_fen(&from) == rules::make_fen(start)).then_some((from, code))
        })
        .collect())
}

pub(crate) fn find(
    databases: &[(String, Connection)],
    line: &Line,
    stop: &AtomicBool,
) -> Result<GameDbNovelty> {
    let Some((start, positions, moves)) = played(line) else {
        return Ok(GameDbNovelty::default());
    };
    let mut own = HashMap::new();
    for (id, db) in databases {
        let game = line
            .from
            .as_ref()
            .filter(|(from, _)| from == id)
            .map(|(_, game)| *game);
        for (from, code) in own_games(db, &start, &moves, line, game)? {
            count_visits(&mut own, &from, &code);
        }
    }
    for (ply, (pos, played)) in positions.iter().zip(&moves).enumerate() {
        let mut counts: HashMap<u16, u64> = HashMap::new();
        for (_, db) in databases {
            for found in explore::moves_from(db, pos, stop)? {
                *counts.entry(found.mv).or_default() += found.stats.games();
            }
        }
        let key = gamedb::position_key(pos);
        for (mv, count) in &mut counts {
            *count = count.saturating_sub(own.get(&(key, *mv)).copied().unwrap_or(0));
        }
        let new = gamedb::pack_move(played);
        if counts.get(&new).copied().unwrap_or(0) > 0 {
            continue;
        }
        let mut others: Vec<(u16, u64)> = counts
            .into_iter()
            .filter(|(mv, games)| *mv != new && *games > 0)
            .collect();
        others.sort_by_key(|(mv, games)| (std::cmp::Reverse(*games), *mv));
        let games = others.iter().map(|(_, games)| games).sum();
        if ply == 0 && games == 0 {
            break;
        }
        let played = others
            .into_iter()
            .take(PLAYED)
            .filter_map(|(mv, games)| {
                let m = gamedb::unpack_move(pos, mv)?;
                Some(NoveltyMove {
                    uci: rules::make_uci(&m),
                    san: rules::san_and_play(&mut pos.clone(), m),
                    games,
                })
            })
            .collect();
        return Ok(GameDbNovelty {
            ply: Some(ply as u32),
            games,
            played,
        });
    }
    Ok(GameDbNovelty::default())
}

fn count_visits(visits: &mut HashMap<(u64, u16), u64>, from: &VariantPosition, code: &[u8]) {
    gamedb::walk_line(from, code, |pos, m| {
        *visits
            .entry((gamedb::position_key(pos), gamedb::pack_move(m)))
            .or_default() += 1;
        true
    });
}
