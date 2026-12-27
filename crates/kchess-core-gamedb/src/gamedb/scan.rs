use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::Connection;
use rusqlite::types::Value as SqlValue;
use shakmaty::Color;

use super::explore::Reached;
use super::{schema, search};
use crate::store::sql::Sql as _;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{GameDbQueryFields, GameDbSide};
use kchess_domain::gamedb::manoeuvre::Manoeuvre;
use kchess_domain::gamedb::patterns::{self, Material, Placement, Structure};
use kchess_domain::gamedb::remarks::Remark;
use kchess_domain::gamedb::themes::Theme;
use kchess_domain::gamedb::{self};
use kchess_domain::perf::Speed;

const STOPPED: kchess_contracts::said::Said = kchess_contracts::said::THE_SEARCH_STOPPED;
const GAMES_BETWEEN_LOOKS: usize = 256;
const GAMES_READ_THROUGH: i64 = 16;

pub(crate) fn deep(query: &GameDbQueryFields) -> bool {
    query.speed.is_some()
        || query.material.is_some()
        || query.structure.is_some()
        || query.pieces.is_some()
        || query.theme.is_some()
        || query.manoeuvre.is_some()
        || query.annotator.is_some()
        || query.comment.is_some()
}

struct Wanted {
    speed: Option<Speed>,
    material: Option<Material>,
    structure: Option<Structure>,
    pieces: Option<Placement>,
    theme: Option<Theme>,
    manoeuvre: Option<Manoeuvre>,
    annotator: Option<Remark>,
    comment: Option<Remark>,
    players: Option<Players>,
}

struct Players {
    ids: HashSet<i64>,
    side: GameDbSide,
}

impl Players {
    fn of(db: &Connection, query: &GameDbQueryFields) -> Result<Option<Players>> {
        let Some(player) = query
            .player
            .as_deref()
            .filter(|_| query.theme.is_some() || query.manoeuvre.is_some())
        else {
            return Ok(None);
        };
        let mut args = Vec::new();
        let select = search::names("players", player, search::worded(db)?, &mut args);
        let ids = db
            .prepare(&select)
            .sql()?
            .query_map(rusqlite::params_from_iter(args.iter()), |row| row.get(0))
            .sql()?
            .collect::<rusqlite::Result<HashSet<i64>>>()
            .sql()?;
        Ok(Some(Players {
            ids,
            side: query.side.unwrap_or(GameDbSide::Either),
        }))
    }

    fn had(&self, game: &Seen, color: Color) -> bool {
        let (id, asked) = if color.is_white() {
            (game.white, self.side != GameDbSide::Black)
        } else {
            (game.black, self.side != GameDbSide::White)
        };
        asked && self.ids.contains(&id)
    }
}

impl Wanted {
    fn of(db: &Connection, query: &GameDbQueryFields) -> Result<Wanted> {
        let material = match query.material.as_deref() {
            Some(text) => Some(Material::parse(text).ok_or_else(|| {
                CoreError::new(kchess_contracts::said::THAT_MATERIAL_IS_NOT_ONE_A_GAME)
            })?),
            None => None,
        };
        let pieces = match query.pieces.as_deref() {
            Some(text) => Some(Placement::parse(text).ok_or_else(|| {
                CoreError::new(
                    kchess_contracts::said::CHECK_WRITE_THE_PIECES_AS_EACH_SIDES_LIKE_ND5,
                )
            })?),
            None => None,
        };
        let manoeuvre = match query.manoeuvre.as_deref() {
            Some(text) => Some(Manoeuvre::parse(text).ok_or_else(|| {
                CoreError::new(kchess_contracts::said::CHECK_WRITE_THE_MANOEUVRE_LIKE_NF3_D2_F1)
            })?),
            None => None,
        };
        Ok(Wanted {
            speed: query.speed,
            material,
            pieces,
            theme: query.theme,
            manoeuvre,
            annotator: query.annotator.as_deref().and_then(Remark::parse),
            comment: query.comment.as_deref().and_then(Remark::parse),
            players: Players::of(db, query)?,
            structure: query.structure,
        })
    }

    fn keeps(&self, game: &Seen) -> bool {
        let Seen {
            fen, moves, extra, ..
        } = *game;
        if let Some(speed) = self.speed {
            let played = gamedb::header_of(extra, "TimeControl")
                .as_deref()
                .and_then(kchess_domain::time_control::speed_of);
            if played != Some(speed) {
                return false;
            }
        }
        if let Some(annotator) = &self.annotator
            && !annotator.by(extra)
        {
            return false;
        }
        if let Some(comment) = &self.comment
            && !comment.within(fen, moves, extra)
        {
            return false;
        }
        if self.material.is_none()
            && self.structure.is_none()
            && self.pieces.is_none()
            && self.theme.is_none()
            && self.manoeuvre.is_none()
        {
            return true;
        }
        let Some(start) = gamedb::start_of(fen) else {
            return false;
        };
        if let Some(material) = &self.material
            && patterns::reaches(&start, moves, patterns::changes_material, |board| {
                material.on(board)
            }) != Some(true)
        {
            return false;
        }
        if let Some(structure) = self.structure
            && patterns::reaches(&start, moves, patterns::changes_pawns, |board| {
                structure.on(board)
            }) != Some(true)
        {
            return false;
        }
        if let Some(pieces) = &self.pieces
            && patterns::reaches(&start, moves, |_| true, |board| pieces.on(board)) != Some(true)
        {
            return false;
        }
        let had = |color| {
            self.players
                .as_ref()
                .is_none_or(|players| players.had(game, color))
        };
        if let Some(theme) = self.theme
            && theme.held_in(&start, moves, had) != Some(true)
        {
            return false;
        }
        if let Some(manoeuvre) = &self.manoeuvre
            && manoeuvre.played(&start, moves, had) != Some(true)
        {
            return false;
        }
        true
    }
}

pub(crate) fn candidates(db: &Connection, query: &GameDbQueryFields) -> Result<Vec<Reached>> {
    let (clauses, args) = search::filters(query, search::visible(db)?, search::worded(db)?);
    let mut select = db
        .prepare(&format!(
            "SELECT g.id, g.result, g.rating, g.date_key FROM games g WHERE {clauses} ORDER BY g.id"
        ))
        .sql()?;
    select
        .query_map(rusqlite::params_from_iter(args.iter()), |row| {
            Ok(Reached {
                id: row.get(0)?,
                result: row.get(1)?,
                rating: row.get(2)?,
                date: row.get(3)?,
            })
        })
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()
}

pub(crate) fn kept(
    db: &Connection,
    query: &GameDbQueryFields,
    games: Vec<Reached>,
    stop: &AtomicBool,
) -> Result<Vec<Reached>> {
    if !deep(query) || games.is_empty() {
        return Ok(games);
    }
    let wanted = Wanted::of(db, query)?;
    let kept = scanned(db, &games, stop, |game| wanted.keeps(game).then_some(()))?;
    Ok(kept.into_iter().map(|(game, ())| game).collect())
}

pub(crate) struct Seen<'a> {
    pub white: i64,
    pub black: i64,
    pub fen: Option<&'a str>,
    pub moves: &'a [u8],
    pub extra: Option<&'a [u8]>,
}

pub(crate) fn scanned<T: Send>(
    db: &Connection,
    games: &[Reached],
    stop: &AtomicBool,
    look: impl Fn(&Seen) -> Option<T> + Sync,
) -> Result<Vec<(Reached, T)>> {
    let file = db.path().filter(|path| !path.is_empty()).map(Path::new);
    let workers = kchess_host::env::cores();
    let chunk = games.len().div_ceil(workers).max(1);
    let parts: Vec<&[Reached]> = games.chunks(chunk).collect();
    let look = &look;
    let widest = widest_gap_read_through(db)?;
    let answers: Vec<Result<Vec<(Reached, T)>>> = match file {
        Some(file) if parts.len() > 1 => std::thread::scope(|scope| {
            let running: Vec<_> = parts
                .iter()
                .map(|part| {
                    scope.spawn(move || {
                        looked(&schema::open_read(file)?, (part, widest), stop, look)
                    })
                })
                .collect();
            running
                .into_iter()
                .map(|worker| {
                    worker.join().unwrap_or_else(|_| {
                        Err(CoreError::new(kchess_contracts::said::THE_SEARCH_FAILED))
                    })
                })
                .collect()
        }),
        _ => parts
            .iter()
            .map(|part| looked(db, (part, widest), stop, look))
            .collect(),
    };
    if stop.load(Ordering::Relaxed) {
        return Err(CoreError::aborted(STOPPED));
    }
    let mut found = Vec::new();
    for answer in answers {
        found.extend(answer?);
    }
    Ok(found)
}

fn looked<T>(
    db: &Connection,
    (part, widest): (&[Reached], i64),
    stop: &AtomicBool,
    look: &impl Fn(&Seen) -> Option<T>,
) -> Result<Vec<(Reached, T)>> {
    let mut found = Vec::new();
    let mut read = 0;
    for run in runs_of_neighbours(part, widest) {
        let (Some(first), Some(last)) = (run.first(), run.last()) else {
            continue;
        };
        let mut select = db
            .prepare_cached(
                "SELECT id, fen, moves, extra, white, black FROM games
                 WHERE id BETWEEN ?1 AND ?2 ORDER BY id",
            )
            .sql()?;
        let mut rows = select
            .query([SqlValue::Integer(first.id), SqlValue::Integer(last.id)])
            .sql()?;
        let mut wanted = run.iter().peekable();
        while let Some(row) = rows.next().sql()? {
            let id: i64 = row.get(0).sql()?;
            while wanted.next_if(|game| game.id < id).is_some() {}
            let Some(game) = wanted.next_if(|game| game.id == id) else {
                continue;
            };
            read += 1;
            if read % GAMES_BETWEEN_LOOKS == 0 && stop.load(Ordering::Relaxed) {
                return Err(CoreError::aborted(STOPPED));
            }
            let seen = Seen {
                fen: row.get_ref(1).sql()?.as_str_or_null().ok().flatten(),
                moves: row.get_ref(2).sql()?.as_blob().unwrap_or_default(),
                extra: row.get_ref(3).sql()?.as_blob_or_null().ok().flatten(),
                white: row.get(4).sql()?,
                black: row.get(5).sql()?,
            };
            found.extend(look(&seen).map(|answer| (*game, answer)));
        }
    }
    Ok(found)
}

pub(super) fn widest_gap_read_through(db: &Connection) -> Result<i64> {
    Ok(search::ids_per_game(db)?.saturating_mul(GAMES_READ_THROUGH))
}

pub(super) fn runs_of_neighbours(
    part: &[Reached],
    widest: i64,
) -> impl Iterator<Item = &[Reached]> {
    part.chunk_by(move |a, b| b.id - a.id <= widest)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{imported, service, source};
    use kchess_contracts::types::{GameDbQueryFields, GameDbTheme};

    const REMARKED: &str = r#"[White "Hero"]
[Black "Other"]
[Annotator "Anand, V"]
[Result "1-0"]

1. Nf3 Nf6 2. Nd4 {Heading for the strong square} Nd5 3. Nf5 g6 1-0

[White "Other"]
[Black "Hero"]
[Result "0-1"]

1. Nf3 Nf6 2. Nd4 Nd5 3. Nb3 g6 0-1

[White "Plain"]
[Black "Quiet"]
[Result "1/2-1/2"]

1. e4 e5 1/2-1/2
"#;

    #[tokio::test]
    async fn manoeuvres_annotators_and_comments_are_searched() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _) = service(profile.path());
        let pgn = source(files.path(), "a.pgn", REMARKED.as_bytes());
        let database = imported(&games, pgn).await.database.id;
        let base = || GameDbQueryFields {
            database: database.clone(),
            limit: 10,
            ..GameDbQueryFields::default()
        };
        let text = |text: &str| Some(text.to_string());
        let cases: [(GameDbQueryFields, &[&str]); 7] = [
            (
                GameDbQueryFields {
                    manoeuvre: text("Ng1-f3-d4"),
                    ..base()
                },
                &["Hero", "Other"],
            ),
            (
                GameDbQueryFields {
                    manoeuvre: text("Ng1-f3-d4-f5"),
                    player: text("Hero"),
                    ..base()
                },
                &["Hero"],
            ),
            (
                GameDbQueryFields {
                    manoeuvre: text("Nd4-b3"),
                    player: text("Hero"),
                    ..base()
                },
                &[],
            ),
            (
                GameDbQueryFields {
                    annotator: text("anand"),
                    ..base()
                },
                &["Hero"],
            ),
            (
                GameDbQueryFields {
                    comment: text("STRONG square"),
                    ..base()
                },
                &["Hero"],
            ),
            (
                GameDbQueryFields {
                    comment: text("weak square"),
                    ..base()
                },
                &[],
            ),
            (
                GameDbQueryFields {
                    theme: Some(GameDbTheme::ExchangeDown),
                    ..base()
                },
                &[],
            ),
        ];
        for (query, expected) in cases {
            let page = games.games(query.clone()).await.unwrap();
            let mut found: Vec<&str> = page.games.iter().map(|game| game.white.as_str()).collect();
            found.sort_unstable();
            assert_eq!(found, expected, "{query:?}");
        }
    }
}
