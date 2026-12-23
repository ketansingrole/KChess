use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, DatabaseName, GameDbGameId, MasterMonths, PgnFilePath};
use kchess_contracts::types::{
    GameDbImported, GameDbPhase, GameDbProgress, GameDbQuery, GameDbQueryFields, GameDbResult,
    GameDbSide, GameDbSort, GameSite, LichessGames, LichessGamesFields, PlayerGames,
    PlayerGamesFields, Speed,
};

use crate::core::{CoreClient, CoreEvent, absolute};
use crate::wait::{Next, Wait};
use crate::{print, print_json};

type ClientEvents = crate::core::Events;

#[derive(Debug, PartialEq)]
pub enum Db {
    List,
    Import {
        path: String,
        into: Option<String>,
        name: Option<String>,
    },
    Broadcasts {
        months: Option<u32>,
    },
    Tcec,
    Player(PlayerGamesFields),
    Lichess(LichessGamesFields),
    LichessMonths,
    Games(Box<GameDbQueryFields>),
    Game {
        database: String,
        game: u64,
    },
    Rename {
        database: String,
        name: String,
    },
    Delete {
        database: String,
    },
}

fn value<'a>(words: &mut impl Iterator<Item = &'a String>, flag: &str) -> Result<String, String> {
    words
        .next()
        .cloned()
        .ok_or_else(|| format!("{flag} needs a value."))
}

fn number<T: std::str::FromStr>(text: &str, flag: &str) -> Result<T, String> {
    text.parse()
        .map_err(|_| format!("{flag} takes a number, not {text}."))
}

pub fn parse(words: &[String]) -> Result<Db, String> {
    let (first, rest) = match words.split_first() {
        None => return Ok(Db::List),
        Some((first, rest)) => (first.as_str(), rest),
    };
    let database = |rest: &[String]| -> Result<String, String> {
        rest.first()
            .cloned()
            .ok_or_else(|| format!("db {first} needs a database's id (db list shows them)."))
    };
    match first {
        "list" => Ok(Db::List),
        "import" => parse_import(rest),
        "broadcasts" => {
            let mut words = rest.iter();
            let mut months = None;
            while let Some(word) = words.next() {
                match word.as_str() {
                    "--months" => {
                        months = Some(number(&value(&mut words, "--months")?, "--months")?)
                    }
                    other => return Err(format!("db broadcasts does not take {other}.")),
                }
            }
            Ok(Db::Broadcasts { months })
        }
        "tcec" => match rest.first() {
            None => Ok(Db::Tcec),
            Some(other) => Err(format!("db tcec does not take {other}.")),
        },
        "player" => parse_player(rest),
        "lichess" => parse_lichess(rest),
        "games" => parse_games(database(rest)?, rest),
        "game" => {
            let database = database(rest)?;
            let game = rest
                .get(1)
                .ok_or("db game needs the game's id (db games lists them).")?;
            Ok(Db::Game {
                database,
                game: number(game, "db game")?,
            })
        }
        "rename" => {
            let database = database(rest)?;
            let name = rest.get(1..).unwrap_or_default().join(" ");
            if name.trim().is_empty() {
                return Err("db rename needs the new name.".into());
            }
            Ok(Db::Rename { database, name })
        }
        "delete" => Ok(Db::Delete {
            database: database(rest)?,
        }),
        other => Err(format!(
            "Unknown db command {other}: list, import, broadcasts, tcec, player, lichess, games, \
             game, rename or delete."
        )),
    }
}

fn parse_import(rest: &[String]) -> Result<Db, String> {
    let mut words = rest.iter();
    let (mut path, mut into, mut name) = (None, None, None);
    while let Some(word) = words.next() {
        match word.as_str() {
            "--into" => into = Some(value(&mut words, "--into")?),
            "--name" => name = Some(value(&mut words, "--name")?),
            _ if path.is_none() => path = Some(word.clone()),
            other => return Err(format!("db import does not take {other}.")),
        }
    }
    let path = path.ok_or("db import needs a .pgn, .pgn.zst, .pgn.bz2, .zip or .7z file.")?;
    let path = absolute(std::path::Path::new(&path))
        .to_string_lossy()
        .into_owned();
    Ok(Db::Import { path, into, name })
}

fn parse_player(rest: &[String]) -> Result<Db, String> {
    let mut words = rest.iter();
    let site = match words.next().map(String::as_str) {
        Some("lichess") => GameSite::Lichess,
        Some("chesscom" | "chess.com") => GameSite::Chesscom,
        Some(other) => {
            return Err(format!("db player is lichess or chesscom, not {other}."));
        }
        None => return Err("db player needs a site: lichess or chesscom.".into()),
    };
    let username = words
        .next()
        .cloned()
        .ok_or("db player needs the player's username.")?;
    let mut request = PlayerGamesFields {
        site,
        username,
        months: None,
        speeds: None,
        rated: false,
    };
    while let Some(word) = words.next() {
        let flag = word.as_str();
        match flag {
            "--months" => request.months = Some(number(&value(&mut words, flag)?, flag)?),
            "--speed" => {
                let mut speeds = Vec::new();
                for name in value(&mut words, flag)?.split(',') {
                    speeds.push(Speed::from_key(name.trim()).ok_or_else(|| {
                        format!(
                            "--speed takes ultraBullet, bullet, blitz, rapid, classical \
                             or correspondence, not {name}."
                        )
                    })?);
                }
                request.speeds = Some(speeds);
            }
            "--rated" => request.rated = true,
            other => return Err(format!("db player does not take {other}.")),
        }
    }
    Ok(Db::Player(request))
}

fn parse_lichess(rest: &[String]) -> Result<Db, String> {
    if rest.first().map(String::as_str) == Some("months") {
        return match rest.get(1) {
            None => Ok(Db::LichessMonths),
            Some(other) => Err(format!("db lichess months does not take {other}.")),
        };
    }
    let mut words = rest.iter();
    let mut request = LichessGamesFields {
        month: None,
        min_rating: DEFAULT_MIN_RATING,
    };
    while let Some(word) = words.next() {
        let flag = word.as_str();
        match flag {
            "--month" => request.month = Some(value(&mut words, flag)?),
            "--rating" => request.min_rating = number(&value(&mut words, flag)?, flag)?,
            other => return Err(format!("db lichess does not take {other}.")),
        }
    }
    Ok(Db::Lichess(request))
}

fn parse_games(database: String, rest: &[String]) -> Result<Db, String> {
    let mut query = GameDbQueryFields {
        database,
        limit: 20,
        ..GameDbQueryFields::default()
    };
    let mut words = rest.iter().skip(1);
    while let Some(word) = words.next() {
        let flag = word.as_str();
        match flag {
            "--player" => query.player = Some(value(&mut words, flag)?),
            "--opponent" => query.opponent = Some(value(&mut words, flag)?),
            "--event" => query.event = Some(value(&mut words, flag)?),
            "--eco" => query.eco = Some(value(&mut words, flag)?),
            "--position" => query.position = Some(value(&mut words, flag)?),
            "--side" => {
                query.side = Some(match value(&mut words, flag)?.as_str() {
                    "white" => GameDbSide::White,
                    "black" => GameDbSide::Black,
                    "either" => GameDbSide::Either,
                    other => return Err(format!("--side is white or black, not {other}.")),
                });
            }
            "--result" => {
                query.result = Some(match value(&mut words, flag)?.as_str() {
                    "white" | "1-0" => GameDbResult::White,
                    "black" | "0-1" => GameDbResult::Black,
                    "draw" | "1/2-1/2" => GameDbResult::Draw,
                    other => {
                        return Err(format!("--result is white, draw or black, not {other}."));
                    }
                });
            }
            "--sort" => {
                query.sort = Some(match value(&mut words, flag)?.as_str() {
                    "newest" => GameDbSort::Newest,
                    "oldest" => GameDbSort::Oldest,
                    "rating" => GameDbSort::Rating,
                    other => {
                        return Err(format!("--sort is newest, oldest or rating, not {other}."));
                    }
                });
            }
            "--from" => query.year_from = Some(number(&value(&mut words, flag)?, flag)?),
            "--to" => query.year_to = Some(number(&value(&mut words, flag)?, flag)?),
            "--min-elo" => query.min_elo = Some(number(&value(&mut words, flag)?, flag)?),
            "--offset" => query.offset = number(&value(&mut words, flag)?, flag)?,
            "--limit" => query.limit = number(&value(&mut words, flag)?, flag)?,
            other => return Err(format!("db games does not take {other}.")),
        }
    }
    Ok(Db::Games(Box::new(query)))
}

const DEFAULT_MIN_RATING: u32 = 2400;

fn progress_line(progress: &GameDbProgress) -> String {
    let mut line = format!("{:?}", progress.phase);
    if progress.phase == GameDbPhase::Downloading
        && let Some(month) = &progress.message
    {
        line.push_str(&format!(" {month}"));
    }
    line.push_str(&format!(
        ": {} games, {} skipped",
        progress.games, progress.skipped
    ));
    if let Some(total) = progress.total_bytes.filter(|&total| total > 0) {
        line.push_str(&format!(
            ", {:.0}% read",
            progress.bytes as f64 * 100.0 / total as f64
        ));
    }
    line
}

async fn follow(
    core: &CoreClient,
    events: &mut ClientEvents,
    work: impl Future<Output = Result<GameDbImported, String>>,
) -> Result<GameDbImported, String> {
    tokio::pin!(work);
    let mut wait = Wait::new(events);
    let mut cancelled = false;
    loop {
        tokio::select! {
            imported = &mut work => break imported,
            next = wait.next() => match next {
                Next::Event(CoreEvent::GameDbProgress(progress)) => {
                    if !progress.phase.is_terminal() || progress.phase == GameDbPhase::Done {
                        eprintln!("{}", progress_line(&progress));
                    }
                }
                Next::Interrupted if !cancelled => {
                    cancelled = true;
                    eprintln!("Cancelling…");
                    core.request(calls::GameDbCancel {}).await?;
                }
                Next::Closed => return Err("The core closed.".into()),
                _ => {}
            },
        }
    }
}

pub async fn run(core: &CoreClient, events: &mut ClientEvents, db: Db) -> Result<(), String> {
    match db {
        Db::List => print_json(&core.request(calls::GameDbStatus {}).await?),
        Db::Import { path, into, name } => {
            let import = core.request(calls::build(|| {
                Ok(calls::GameDbImport {
                    path: PgnFilePath::new(path)?,
                    into: into.map(DatabaseId::new).transpose()?,
                    name: name.map(DatabaseName::new).transpose()?,
                })
            }));
            print_json(&follow(core, events, import).await?);
        }
        Db::Broadcasts { months } => {
            let install = core.request(calls::build(|| {
                Ok(calls::GameDbMasterInstall {
                    months: months.map(MasterMonths::new).transpose()?,
                })
            }));
            print_json(&follow(core, events, install).await?);
        }
        Db::Tcec => {
            let install = core.request(calls::GameDbTcecInstall {});
            print_json(&follow(core, events, install).await?);
        }
        Db::Player(request) => {
            let install = core.request(calls::build(|| {
                Ok(calls::GameDbPlayerInstall {
                    request: PlayerGames::new(request)?,
                })
            }));
            print_json(&follow(core, events, install).await?);
        }
        Db::Lichess(request) => {
            let install = core.request(calls::build(|| {
                Ok(calls::GameDbLichessInstall {
                    request: LichessGames::new(request)?,
                })
            }));
            print_json(&follow(core, events, install).await?);
        }
        Db::LichessMonths => print_json(&core.request(calls::GameDbLichessMonths {}).await?),
        Db::Games(query) => {
            core.request(calls::ResumeOnline {}).await?;
            let games = core.request(calls::build(|| {
                Ok(calls::GameDbGames {
                    query: GameDbQuery::new(*query)?,
                })
            }));
            print_json(&games.await?);
        }
        Db::Game { database, game } => {
            core.request(calls::ResumeOnline {}).await?;
            let pgn = core
                .request(calls::build(|| {
                    Ok(calls::GameDbGame {
                        database: DatabaseId::new(database)?,
                        game: GameDbGameId::new(game)?,
                    })
                }))
                .await?;
            print(pgn.trim_end());
        }
        Db::Rename { database, name } => print_json(
            &core
                .request(calls::build(|| {
                    Ok(calls::GameDbRename {
                        database: DatabaseId::new(database)?,
                        name: DatabaseName::new(name)?,
                    })
                }))
                .await?,
        ),
        Db::Delete { database } => print_json(
            &core
                .request(calls::build(|| {
                    Ok(calls::GameDbDelete {
                        database: DatabaseId::new(database)?,
                    })
                }))
                .await?,
        ),
    }
    Ok(())
}
