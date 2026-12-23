use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::AtomicBool;

use rusqlite::Connection;
use shakmaty::{Color, Position as _, Role, Square};

use super::explore::{self, Reached};
use super::scan::{self, Seen};
use super::search;
use crate::store::sql::Sql as _;
use kchess_contracts::error::Result;
use kchess_contracts::types::{
    GameDbFoundGame, GameDbOpeningTrends, GameDbPlan, GameDbQueryFields, GameDbRatingBand,
    GameDbTally, GameDbThemeCount, GameDbYear,
};
use kchess_domain::gamedb::themes::{Held, Theme};
use kchess_domain::result::GameResult;
use kchess_domain::{gamedb, rules};

pub(crate) const FOLLOWED: usize = 4000;
const PLIES_FOLLOWED: usize = 24;
const PLANS_A_SIDE: usize = 5;
const THEMES: usize = 5;
const FIRST: usize = 3;
const BANDS: [(Option<u32>, Option<u32>); 5] = [
    (None, Some(1999)),
    (Some(2000), Some(2199)),
    (Some(2200), Some(2399)),
    (Some(2400), Some(2599)),
    (Some(2600), None),
];

type Plan = (bool, Role, Square);

struct Followed {
    plans: HashSet<Plan>,
    themes: HashSet<Theme>,
}

fn count(tally: &mut GameDbTally, game: &Reached) {
    match GameResult::from_score(game.result) {
        GameResult::WhiteWins => tally.white += 1,
        GameResult::BlackWins => tally.black += 1,
        GameResult::Draw => tally.draws += 1,
        GameResult::Unknown => {}
    }
}

fn band_of(rating: i64) -> Option<usize> {
    let rating = u32::try_from(rating).ok()?;
    BANDS
        .iter()
        .position(|(_, to)| to.is_none_or(|to| rating <= to))
}

fn followed(game: &Seen, key: u64) -> Option<Followed> {
    let start = gamedb::start_of(game.fen)?;
    let mut held: Option<Held> = None;
    let mut plans = HashSet::new();
    let mut after = 0;
    gamedb::walk_line(&start, game.moves, |pos, m| {
        if held.is_none() && gamedb::position_key(pos) == key {
            held = Some(Held::starting(pos.board()));
        }
        let Some(held) = held.as_mut() else {
            return true;
        };
        after += 1;
        if m.role() != Role::Pawn && !m.is_castle() {
            plans.insert((pos.turn().is_white(), m.role(), m.to()));
        }
        let mut next = pos.clone();
        next.play_unchecked(*m);
        held.look(next.board());
        after < PLIES_FOLLOWED
    });
    Some(Followed {
        plans,
        themes: held?.lasted().into_iter().map(|(theme, _)| theme).collect(),
    })
}

fn most<K: Copy + Ord>(counts: HashMap<K, u64>) -> Vec<(K, u64)> {
    let mut counts: Vec<(K, u64)> = counts.into_iter().collect();
    counts.sort_by_key(|(what, games)| (std::cmp::Reverse(*games), *what));
    counts
}

fn first_games(
    databases: &[(String, Connection)],
    reached: &[(usize, Reached)],
) -> Result<Vec<GameDbFoundGame>> {
    let mut dated: Vec<&(usize, Reached)> =
        reached.iter().filter(|(_, game)| game.date > 0).collect();
    dated.sort_by_key(|(index, game)| (game.date, *index, game.id));
    let mut first: Vec<GameDbFoundGame> = Vec::new();
    for (index, game) in dated {
        if first.len() == FIRST {
            break;
        }
        let (id, db) = &databases[*index];
        let row = db
            .prepare_cached(&search::one_game())
            .sql()?
            .query_row([game.id], search::row)
            .sql()?;
        let known = first.iter().any(|found| {
            (&found.game.white, &found.game.black, &found.game.date)
                == (&row.white, &row.black, &row.date)
        });
        if !known {
            first.push(GameDbFoundGame {
                database: id.clone(),
                game: row,
            });
        }
    }
    Ok(first)
}

pub(crate) fn trends(
    databases: &[(String, Connection)],
    fen: &str,
    stop: &AtomicBool,
) -> Result<GameDbOpeningTrends> {
    let Some(pos) = rules::standard_from_fen(fen) else {
        return Ok(GameDbOpeningTrends::default());
    };
    let query = GameDbQueryFields {
        position: Some(fen.to_string()),
        ..GameDbQueryFields::default()
    };
    let mut reached: Vec<(usize, Reached)> = Vec::new();
    for (index, (_, db)) in databases.iter().enumerate() {
        reached.extend(
            explore::reached(db, &query, stop)?
                .into_iter()
                .map(|game| (index, game)),
        );
    }
    let mut years: BTreeMap<i32, GameDbTally> = BTreeMap::new();
    let mut bands = BANDS.map(|_| GameDbTally::default());
    for (_, game) in &reached {
        if let Ok(year @ 1..) = i32::try_from(game.date / 10_000) {
            count(years.entry(year).or_default(), game);
        }
        if let Some(band) = game.rating.and_then(band_of) {
            count(&mut bands[band], game);
        }
    }
    let first = first_games(databases, &reached)?;
    reached.sort_by_key(|(index, game)| (std::cmp::Reverse(game.rating), *index, game.id));
    reached.truncate(FOLLOWED);
    let key = gamedb::position_key(&pos);
    let mut plans: HashMap<Plan, u64> = HashMap::new();
    let mut themes: HashMap<Theme, u64> = HashMap::new();
    let mut games_followed = 0;
    for (index, (_, db)) in databases.iter().enumerate() {
        let mut strongest: Vec<Reached> = reached
            .iter()
            .filter(|(at, _)| *at == index)
            .map(|(_, game)| *game)
            .collect();
        strongest.sort_unstable_by_key(|game| game.id);
        for (_, game) in scan::scanned(db, &strongest, stop, |game| followed(game, key))? {
            games_followed += 1;
            for plan in game.plans {
                *plans.entry(plan).or_default() += 1;
            }
            for theme in game.themes {
                *themes.entry(theme).or_default() += 1;
            }
        }
    }
    let plans = most(plans);
    let of_side = |white: bool| {
        plans
            .iter()
            .filter(move |((side, ..), _)| *side == white)
            .take(PLANS_A_SIDE)
            .map(|((white, role, to), games)| GameDbPlan {
                side: Color::from_white(*white),
                san: format!("{}{to}", role.upper_char()),
                games: *games,
            })
    };
    Ok(GameDbOpeningTrends {
        years: years
            .into_iter()
            .map(|(year, tally)| GameDbYear { year, tally })
            .collect(),
        ratings: BANDS
            .into_iter()
            .zip(bands)
            .filter(|(_, tally)| *tally != GameDbTally::default())
            .map(|((from, to), tally)| GameDbRatingBand { from, to, tally })
            .collect(),
        first,
        followed: games_followed,
        plans: of_side(true).chain(of_side(false)).collect(),
        themes: most(themes)
            .into_iter()
            .take(THEMES)
            .map(|(theme, games)| GameDbThemeCount {
                theme: theme.into(),
                games,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{GAMES, imported, service, source};
    use super::*;

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    #[test]
    fn every_rating_has_one_band() {
        assert_eq!(band_of(1200), Some(0));
        assert_eq!(band_of(1999), Some(0));
        assert_eq!(band_of(2000), Some(1));
        assert_eq!(band_of(2777), Some(4));
    }

    #[tokio::test]
    async fn the_trends_say_when_by_whom_and_how_a_position_was_played() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _) = service(profile.path());
        for name in ["a.pgn", "b.pgn"] {
            imported(&games, source(files.path(), name, GAMES.as_bytes())).await;
        }
        let trends = games.opening_trends(START.into()).await.unwrap();
        let years: Vec<(i32, u64, u64, u64)> = trends
            .years
            .iter()
            .map(|year| {
                (
                    year.year,
                    year.tally.white,
                    year.tally.draws,
                    year.tally.black,
                )
            })
            .collect();
        assert_eq!(years, [(1999, 0, 0, 2), (2024, 2, 2, 0)]);
        assert_eq!(trends.ratings.len(), 1, "{:?}", trends.ratings);
        assert_eq!(trends.ratings[0].from, Some(2600));
        let first: Vec<&str> = trends
            .first
            .iter()
            .map(|found| found.game.white.as_str())
            .collect();
        assert_eq!(first, ["Smith", "Carlsen, Magnus", "Gukesh D"]);
        assert_eq!(trends.followed, 6);
        let knight = trends.plans.first().unwrap();
        assert_eq!((knight.san.as_str(), knight.games), ("Nf3", 4));
        assert!(knight.side.is_white());
        assert!(
            trends
                .plans
                .iter()
                .any(|plan| plan.side.is_black() && plan.san == "Nc6" && plan.games == 4)
        );
    }

    #[tokio::test]
    async fn a_position_no_game_reached_has_no_trends() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _) = service(profile.path());
        imported(&games, source(files.path(), "a.pgn", GAMES.as_bytes())).await;
        let bare = "8/8/4k3/8/8/4K3/4P3/8 w - - 0 1";
        assert_eq!(
            games.opening_trends(bare.into()).await.unwrap(),
            GameDbOpeningTrends::default()
        );
    }
}
