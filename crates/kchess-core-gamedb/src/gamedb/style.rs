use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

use rusqlite::{Connection, OptionalExtension as _};
use shakmaty::{Color, Position as _};

use super::explore::Reached;
use super::scan::{self, Seen};
use super::{report, search};
use crate::store::sql::Sql as _;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{GameDbQueryFields, GameDbRecord, GameDbStyle, GameDbTrait};
use kchess_domain::gamedb;
use kchess_domain::gamedb::themes::{Held, Theme};
use kchess_domain::result::GameResult;

pub(crate) const OWN_GAMES: usize = 5_000;
pub(crate) const OTHER_GAMES: usize = 20_000;

struct Themed {
    white: i64,
    black: i64,
    held: Vec<(Theme, Color)>,
}

#[derive(Default)]
struct Sides {
    all: GameDbRecord,
    themed: HashMap<Theme, GameDbRecord>,
}

impl Sides {
    fn add(&mut self, held: &[(Theme, Color)], outcome: GameResult, color: Color) {
        report::count(&mut self.all, outcome, color.is_white());
        for (theme, _) in held.iter().filter(|(_, side)| *side == color) {
            report::count(
                self.themed.entry(*theme).or_default(),
                outcome,
                color.is_white(),
            );
        }
    }

    fn share(&self, theme: Theme) -> f64 {
        let themed = self.themed.get(&theme).map_or(0, |record| record.games);
        if self.all.games == 0 {
            0.
        } else {
            themed as f64 / self.all.games as f64
        }
    }

    fn over_own_average(&self, theme: Theme) -> f64 {
        let themed = self.themed.get(&theme).and_then(score);
        match (themed, score(&self.all)) {
            (Some(themed), Some(all)) => themed - all,
            _ => 0.,
        }
    }
}

fn score(record: &GameDbRecord) -> Option<f64> {
    let decided = record.wins + record.draws + record.losses;
    (decided > 0).then_some((record.wins as f64 + record.draws as f64 / 2.) / decided as f64)
}

fn themed(game: &Seen) -> Option<Themed> {
    let start = gamedb::start_of(game.fen)?;
    let mut held = Held::starting(start.board());
    let read = gamedb::walk_line(&start, game.moves, |pos, m| {
        let mut after = pos.clone();
        after.play_unchecked(*m);
        held.look(after.board());
        true
    });
    read.then(|| Themed {
        white: game.white,
        black: game.black,
        held: held.lasted(),
    })
}

fn player_id(db: &Connection, name: &str) -> Result<Option<i64>> {
    db.query_row("SELECT id FROM players WHERE name = ?1", [name], |row| {
        row.get(0)
    })
    .optional()
    .sql()
}

fn games_of(db: &Connection, player: i64) -> Result<Vec<Reached>> {
    let mut select = db
        .prepare(
            "SELECT id, result, rating, date_key FROM games
             WHERE (white = ?1 OR black = ?1) AND import_id <= ?2
             ORDER BY date_key DESC, id DESC LIMIT ?3",
        )
        .sql()?;
    let mut games = select
        .query_map(
            rusqlite::params![player, search::visible(db)?, OWN_GAMES as i64],
            |row| {
                Ok(Reached {
                    id: row.get(0)?,
                    result: row.get(1)?,
                    rating: row.get(2)?,
                    date: row.get(3)?,
                })
            },
        )
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()?;
    games.sort_unstable_by_key(|game| game.id);
    Ok(games)
}

fn spread(games: Vec<Reached>, most: usize) -> Vec<Reached> {
    let step = games.len().div_ceil(most.max(1)).max(1);
    games.into_iter().step_by(step).collect()
}

pub(crate) fn style(
    db: &Connection,
    references: &[(String, Connection)],
    name: &str,
    stop: &AtomicBool,
) -> Result<GameDbStyle> {
    let Some(player) = player_id(db, name)? else {
        return Err(CoreError::new(
            kchess_contracts::said::THAT_PLAYER_HAS_NO_GAMES_IN_THIS,
        ));
    };
    let mut own = Sides::default();
    for (game, themed) in scan::scanned(db, &games_of(db, player)?, stop, themed)? {
        let outcome = GameResult::from_score(game.result);
        let color = Color::from_white(themed.white == player);
        own.add(&themed.held, outcome, color);
    }
    let mut others = Sides::default();
    let mut compared = 0;
    for (_, db) in references {
        let same = player_id(db, name)?;
        let games = scan::candidates(db, &GameDbQueryFields::default())?;
        let sample = spread(games, OTHER_GAMES / references.len());
        for (game, themed) in scan::scanned(db, &sample, stop, themed)? {
            if same.is_some_and(|same| same == themed.white || same == themed.black) {
                continue;
            }
            compared += 1;
            let outcome = GameResult::from_score(game.result);
            for color in Color::ALL {
                others.add(&themed.held, outcome, color);
            }
        }
    }
    let mut traits: Vec<GameDbTrait> = Theme::ALL
        .into_iter()
        .filter_map(|theme| {
            let record = own.themed.get(&theme)?.clone();
            Some(GameDbTrait {
                theme: theme.into(),
                record,
                usual_share: others.share(theme),
                over_usual: own.over_own_average(theme) - others.over_own_average(theme),
            })
        })
        .collect();
    traits.sort_by_key(|found| std::cmp::Reverse(found.record.games));
    Ok(GameDbStyle {
        games: own.all.games,
        compared,
        traits,
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{imported, service, source};
    use kchess_contracts::types::GameDbTheme;

    fn game(white: &str, black: &str, result: &str, rook_goes_to_the_seventh: bool) -> String {
        let first = if rook_goes_to_the_seventh {
            "Rd7"
        } else {
            "Ra1"
        };
        format!(
            "[White \"{white}\"]\n[Black \"{black}\"]\n[Result \"{result}\"]\n[SetUp \"1\"]\n\
             [FEN \"6k1/p4ppp/8/8/8/8/P4PPP/3R2K1 w - - 0 1\"]\n\n\
             1. {first} g6 2. Kf1 Kg7 3. Ke1 Kf6 {result}\n\n"
        )
    }

    #[tokio::test]
    async fn a_player_is_compared_with_everyone_else() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _) = service(profile.path());
        let text = [
            game("Hero", "A", "1-0", true),
            game("Hero", "B", "0-1", false),
            game("C", "D", "0-1", true),
            game("E", "F", "1-0", false),
        ]
        .concat();
        let database = imported(&games, source(files.path(), "a.pgn", text.as_bytes()))
            .await
            .database
            .id;
        let style = games.style(database.clone(), "Hero".into()).await.unwrap();
        assert_eq!((style.games, style.compared), (2, 2));
        let seventh = style
            .traits
            .iter()
            .find(|found| found.theme == GameDbTheme::RookOnSeventh)
            .unwrap();
        assert_eq!((seventh.record.games, seventh.record.wins), (1, 1));
        assert!((seventh.usual_share - 0.25).abs() < 1e-9, "{seventh:?}");
        assert!((seventh.over_usual - 1.).abs() < 1e-9, "{seventh:?}");
        assert!(games.style(database, "Nobody".into()).await.is_err());
    }
}
