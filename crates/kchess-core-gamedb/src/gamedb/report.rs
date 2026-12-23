use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension as _};

use super::search;
use crate::store::sql::Sql as _;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{GameDbOpening, GameDbPlayerReport, GameDbRating, GameDbRecord};
use kchess_domain::gamedb;
use kchess_domain::result::GameResult;
use kchess_domain::rules;

pub(crate) const OPENINGS: usize = 8;
pub(crate) const BEST: usize = 5;

pub(crate) fn opening_name(opening: Option<&str>, eco: Option<&str>, first: &[String]) -> String {
    let family = opening
        .and_then(|name| name.split([':', ',']).next())
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != "?");
    if let Some(family) = family {
        return family.to_string();
    }
    if let Some(eco) = eco.map(str::trim).filter(|eco| !eco.is_empty()) {
        return eco.to_string();
    }
    match first {
        [] => "Other".to_string(),
        [white] => format!("1. {white}"),
        [white, black, ..] => format!("1. {white} {black}"),
    }
}

pub(super) fn first_moves(fen: Option<&str>, moves: &[u8]) -> Vec<String> {
    if fen.is_some() {
        return Vec::new();
    }
    let Some(start) = gamedb::start_of(None) else {
        return Vec::new();
    };
    let Some(line) = gamedb::decode_line(&start, &moves[..moves.len().min(2)]) else {
        return Vec::new();
    };
    let mut pos = start;
    line.into_iter()
        .map(|m| rules::san_and_play(&mut pos, m))
        .collect()
}

pub(super) fn count(record: &mut GameDbRecord, outcome: GameResult, white: bool) {
    record.games += 1;
    match (outcome, white) {
        (GameResult::Draw, _) => record.draws += 1,
        (GameResult::WhiteWins, true) | (GameResult::BlackWins, false) => record.wins += 1,
        (GameResult::WhiteWins, false) | (GameResult::BlackWins, true) => record.losses += 1,
        (GameResult::Unknown, _) => {}
    }
}

fn most_played(played: HashMap<String, GameDbRecord>) -> Vec<GameDbOpening> {
    let mut played: Vec<GameDbOpening> = played
        .into_iter()
        .map(|(name, record)| GameDbOpening { name, record })
        .collect();
    played.sort_by(|a, b| {
        b.record
            .games
            .cmp(&a.record.games)
            .then_with(|| a.name.cmp(&b.name))
    });
    played.truncate(OPENINGS);
    played
}

pub(crate) fn player(db: &Connection, name: &str) -> Result<GameDbPlayerReport> {
    let visible = search::visible(db)?;
    let id: Option<i64> = db
        .query_row("SELECT id FROM players WHERE name = ?1", [name], |row| {
            row.get(0)
        })
        .optional()
        .sql()?;
    let Some(id) = id else {
        return Err(CoreError::new(
            kchess_contracts::said::THAT_PLAYER_HAS_NO_GAMES_IN_THIS,
        ));
    };
    let mut games = db
        .prepare(
            "SELECT id, white = ?1, result, opening, eco, year, date_key, white_elo, black_elo,
                    fen, substr(moves, 1, 2)
             FROM games WHERE (white = ?1 OR black = ?1) AND import_id <= ?2
             ORDER BY date_key, id",
        )
        .sql()?;
    let mut rows = games.query([id, visible]).sql()?;
    let mut report = GameDbPlayerReport {
        name: name.to_string(),
        ..GameDbPlayerReport::default()
    };
    let mut openings: [HashMap<String, GameDbRecord>; 2] = [HashMap::new(), HashMap::new()];
    let mut ratings: Vec<GameDbRating> = Vec::new();
    let mut wins_by_opponent_rating: Vec<(u32, i64, i64)> = Vec::new();
    while let Some(row) = rows.next().sql()? {
        let game: i64 = row.get(0).sql()?;
        let white: bool = row.get(1).sql()?;
        let outcome = GameResult::from_score(row.get(2).sql()?);
        let opening: Option<String> = row.get(3).sql()?;
        let eco: Option<String> = row.get(4).sql()?;
        let year: Option<i32> = row.get(5).sql()?;
        let date: i64 = row.get(6).sql()?;
        let elo = |value: Option<i64>| value.and_then(|elo| u32::try_from(elo).ok());
        let (own, other) = {
            let (w, b) = (elo(row.get(7).sql()?), elo(row.get(8).sql()?));
            if white { (w, b) } else { (b, w) }
        };
        let fen: Option<String> = row.get(9).sql()?;
        let moves: Vec<u8> = row.get(10).sql()?;

        let side = if white {
            &mut report.white
        } else {
            &mut report.black
        };
        count(&mut side.record, outcome, white);
        let name = opening_name(
            opening.as_deref(),
            eco.as_deref(),
            &first_moves(fen.as_deref(), &moves),
        );
        count(
            openings[usize::from(!white)].entry(name).or_default(),
            outcome,
            white,
        );
        if let Some(year) = year.filter(|year| *year > 0) {
            report.first_year = Some(report.first_year.map_or(year, |first| first.min(year)));
            report.last_year = Some(report.last_year.map_or(year, |last| last.max(year)));
            let month = ((date / 100) % 100) as u8;
            if let (Some(rating), 1..=12) = (own, month) {
                match ratings.last_mut() {
                    Some(last) if (last.year, last.month) == (year, month) => last.rating = rating,
                    _ => ratings.push(GameDbRating {
                        year,
                        month,
                        rating,
                    }),
                }
            }
        }
        let won = matches!(
            (outcome, white),
            (GameResult::WhiteWins, true) | (GameResult::BlackWins, false)
        );
        if won {
            wins_by_opponent_rating.push((other.unwrap_or(0), date, game));
        }
    }
    for (side, played) in [&mut report.white, &mut report.black]
        .into_iter()
        .zip(openings)
    {
        side.openings = most_played(played);
    }
    report.ratings = ratings;
    wins_by_opponent_rating.sort_by(|a, b| b.cmp(a));
    let mut best = db.prepare_cached(&search::one_game()).sql()?;
    for (_, _, game) in wins_by_opponent_rating.into_iter().take(BEST) {
        report.best.push(best.query_row([game], search::row).sql()?);
    }
    Ok(report)
}
