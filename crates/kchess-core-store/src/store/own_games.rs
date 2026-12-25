use rusqlite::{Connection, OptionalExtension as _, Row, params};
use sha2::{Digest as _, Sha256};

use super::sql::Sql as _;
use kchess_contracts::error::Result;
use kchess_domain::pgn::{Game, PgnNode, make_pgn};
use kchess_domain::result::GameResult;

const FINISHED: &str = "CASE WHEN json_valid(body) THEN json_extract(body, '$.finished') END";

pub const MOST_CHANGES_NAMED: u32 = 2_000;

pub(crate) fn watch(db: &Connection) -> Result<()> {
    let finished = |row: &str| FINISHED.replace("body", &format!("{row}.body"));
    let count = "UPDATE own_games_changes SET n = n + 1, since_read = since_read + 1;";
    let name = |played: u8, account: &str, id: &str| {
        format!(
            "INSERT INTO own_games_changed (played, account, id)
               SELECT {played}, {account}, {id}
               WHERE (SELECT since_read FROM own_games_changes) <= {MOST_CHANGES_NAMED}
                 AND NOT EXISTS (SELECT 1 FROM own_games_changed
                   WHERE played = {played} AND account = {account} AND id = {id});"
        )
    };
    let synced = |row: &str| name(0, &format!("lower({row}.account)"), &format!("{row}.id"));
    let played = |row: &str| name(1, "''", &format!("{row}.id"));
    db.execute_batch(&format!(
        "CREATE TEMP TABLE IF NOT EXISTS own_games_changes (
           n INTEGER NOT NULL, since_read INTEGER NOT NULL, complete INTEGER NOT NULL);
         CREATE TEMP TABLE IF NOT EXISTS own_games_changed (
           played INTEGER NOT NULL, account TEXT NOT NULL, id TEXT NOT NULL,
           PRIMARY KEY (played, account, id));
         DELETE FROM own_games_changes;
         DELETE FROM own_games_changed;
         INSERT INTO own_games_changes VALUES (0, 0, 0);
         CREATE TEMP TRIGGER IF NOT EXISTS own_games_added AFTER INSERT ON main.games
           BEGIN {count} {synced_new} END;
         CREATE TEMP TRIGGER IF NOT EXISTS own_games_changed AFTER UPDATE ON main.games
           BEGIN {count} {synced_old} {synced_new} END;
         CREATE TEMP TRIGGER IF NOT EXISTS own_games_removed AFTER DELETE ON main.games
           BEGIN {count} {synced_old} END;
         CREATE TEMP TRIGGER IF NOT EXISTS own_played_added AFTER INSERT ON main.archived_games
           WHEN {new} BEGIN {count} {played_new} END;
         CREATE TEMP TRIGGER IF NOT EXISTS own_played_changed AFTER UPDATE ON main.archived_games
           WHEN {new} OR {old} BEGIN {count} {played_old} {played_new} END;
         CREATE TEMP TRIGGER IF NOT EXISTS own_played_removed AFTER DELETE ON main.archived_games
           WHEN {old} BEGIN {count} {played_old} END;",
        new = finished("NEW"),
        old = finished("OLD"),
        synced_new = synced("NEW"),
        synced_old = synced("OLD"),
        played_new = played("NEW"),
        played_old = played("OLD"),
    ))
    .sql()
}

pub(crate) fn take_changes(db: &Connection) -> Result<bool> {
    let changed = db
        .execute("UPDATE own_games_changes SET n = 0 WHERE n != 0", [])
        .sql()?;
    Ok(changed > 0)
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    pub played: bool,
    pub account: String,
    pub id: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Changed {
    Unknown,
    Games(Vec<Key>),
}

pub fn changed_since_read(db: &Connection) -> Result<Changed> {
    let named: bool = db
        .query_row(
            "SELECT complete AND since_read <= ?1 FROM own_games_changes",
            [MOST_CHANGES_NAMED],
            |row| row.get(0),
        )
        .sql()?;
    let games = if named {
        db.prepare_cached("SELECT played, account, id FROM own_games_changed")
            .sql()?
            .query_map([], |row| {
                Ok(Key {
                    played: row.get(0)?,
                    account: row.get(1)?,
                    id: row.get(2)?,
                })
            })
            .sql()?
            .collect::<rusqlite::Result<Vec<_>>>()
            .sql()?
    } else {
        Vec::new()
    };
    db.execute_batch(
        "UPDATE own_games_changes SET since_read = 0, complete = 1;
         DELETE FROM own_games_changed;",
    )
    .sql()?;
    Ok(if named {
        Changed::Games(games)
    } else {
        Changed::Unknown
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    pub at: i64,
    pub mark: i64,
}

pub type Versions = Vec<(Key, Version)>;

#[derive(Debug)]
pub struct Source {
    pub key: Key,
    pub version: Version,
    pub text: String,
}

const LIGHT: &str = "rowid, account, id, createdAt, lastMoveAt, status, winner, color, opponent,
    opponentRating, playerRating, octet_length(moves), octet_length(pgn)";

fn light(row: &Row<'_>) -> rusqlite::Result<(Key, Version)> {
    let mut account: String = row.get(1)?;
    account.make_ascii_lowercase();
    let key = Key {
        played: false,
        account,
        id: row.get(2)?,
    };
    let mut hasher = Sha256::new();
    for column in 3..13 {
        use rusqlite::types::ValueRef;
        match row.get_ref(column)? {
            ValueRef::Null => hasher.update([0]),
            ValueRef::Integer(number) => {
                hasher.update([1]);
                hasher.update(number.to_le_bytes());
            }
            ValueRef::Real(number) => {
                hasher.update([2]);
                hasher.update(number.to_le_bytes());
            }
            ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
                hasher.update([3]);
                hasher.update((bytes.len() as u64).to_le_bytes());
                hasher.update(bytes);
            }
        }
    }
    let version = Version {
        at: row.get(3)?,
        mark: short(hasher),
    };
    Ok((key, version))
}

fn short(hasher: Sha256) -> i64 {
    let digest = hasher.finalize();
    digest
        .iter()
        .take(8)
        .fold(0u64, |sum, byte| sum << 8 | u64::from(*byte)) as i64
}

pub fn digest(text: &str) -> i64 {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    short(hasher)
}

pub fn synced_versions(db: &Connection, after: i64, most: u32) -> Result<(Versions, Option<i64>)> {
    let mut last = after;
    let games = db
        .prepare_cached(&format!(
            "SELECT {LIGHT} FROM games WHERE rowid > ?1 ORDER BY rowid LIMIT ?2"
        ))
        .sql()?
        .query_map(params![after, most], |row| {
            last = row.get(0)?;
            light(row)
        })
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()?;
    let more = (games.len() == most as usize).then_some(last);
    Ok((games, more))
}

pub fn played_versions(db: &Connection) -> Result<Versions> {
    db.prepare(&format!(
        "SELECT id, seq FROM archived_games WHERE {FINISHED} ORDER BY seq"
    ))
    .sql()?
    .query_map([], |row| {
        let seq = row.get(1)?;
        Ok((played(row.get(0)?), Version { at: seq, mark: seq }))
    })
    .sql()?
    .collect::<rusqlite::Result<Vec<_>>>()
    .sql()
}

fn played(id: String) -> Key {
    Key {
        played: true,
        account: String::new(),
        id,
    }
}

pub fn in_order(db: &Connection) -> Result<Vec<Key>> {
    let mut keys = db
        .prepare("SELECT account, id FROM games ORDER BY createdAt, account, id")
        .sql()?
        .query_map([], |row| {
            let mut account: String = row.get(0)?;
            account.make_ascii_lowercase();
            Ok(Key {
                played: false,
                account,
                id: row.get(1)?,
            })
        })
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()?;
    keys.extend(played_versions(db)?.into_iter().map(|(key, _)| key));
    Ok(keys)
}

pub fn source(db: &Connection, key: &Key) -> Result<Option<Source>> {
    if key.played {
        return played_source(db, key);
    }
    db.prepare_cached(&format!(
        "SELECT {LIGHT}, moves, pgn, account FROM games WHERE account = ?1 AND id = ?2"
    ))
    .sql()?
    .query_row([&key.account, &key.id], |row| {
        let (key, version) = light(row)?;
        let pgn: Option<String> = row.get(14)?;
        let text = match pgn.filter(|text| !text.trim().is_empty()) {
            Some(text) => text.trim().to_string(),
            None => pgn_from_columns(row)?.trim().to_string(),
        };
        Ok(Source { key, version, text })
    })
    .optional()
    .sql()
}

fn played_source(db: &Connection, key: &Key) -> Result<Option<Source>> {
    let stored: Option<(String, i64)> = db
        .prepare_cached(&format!(
            "SELECT body, seq FROM archived_games WHERE id = ?1 AND {FINISHED}"
        ))
        .sql()?
        .query_row([&key.id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()
        .sql()?;
    Ok(stored.map(|(body, seq)| {
        let text = super::documents::decode_archived_game_text(&body)
            .filter(|game| game.finished && !game.moves.is_empty())
            .and_then(|game| kchess_domain::pgn::played_game_pgn(&game));
        Source {
            key: key.clone(),
            version: Version { at: seq, mark: seq },
            text: text.unwrap_or_default().trim().to_string(),
        }
    }))
}

pub fn your_names(db: &Connection) -> Result<Vec<String>> {
    let mut names = vec![kchess_domain::games::computer::PLAYER.to_string()];
    let mut statement = db.prepare("SELECT DISTINCT account FROM games").sql()?;
    let accounts = statement
        .query_map([], |row| row.get::<_, String>(0))
        .sql()?
        .collect::<rusqlite::Result<Vec<String>>>()
        .sql()?;
    for account in accounts {
        names.extend(kchess_domain::chesscom::username_of(&account).map(str::to_string));
        names.push(account);
    }
    Ok(names)
}

fn pgn_from_columns(row: &Row<'_>) -> rusqlite::Result<String> {
    let created_at: Option<i64> = row.get(3)?;
    let status: Option<String> = row.get(5)?;
    let winner: Option<String> = row.get(6)?;
    let color: Option<String> = row.get(7)?;
    let opponent: Option<String> = row.get(8)?;
    let opponent_rating: Option<i64> = row.get(9)?;
    let player_rating: Option<i64> = row.get(10)?;
    let moves: Option<String> = row.get(13)?;
    let account: String = row.get(15)?;
    let Some(moves) = moves.filter(|moves| !moves.trim().is_empty()) else {
        return Ok(String::new());
    };
    let white_player = color.as_deref() != Some("black");
    let opponent = opponent.unwrap_or_default();
    let (white, black) = if white_player {
        (account.as_str(), opponent.as_str())
    } else {
        (opponent.as_str(), account.as_str())
    };
    let (white_elo, black_elo) = if white_player {
        (player_rating, opponent_rating)
    } else {
        (opponent_rating, player_rating)
    };
    let result = match (winner.as_deref(), status.as_deref()) {
        (Some("white"), _) => GameResult::WhiteWins,
        (Some("black"), _) => GameResult::BlackWins,
        (None, Some("draw" | "stalemate")) => GameResult::Draw,
        _ => GameResult::Unknown,
    };
    let mut game = Game::empty();
    game.put_header("White", white.to_string());
    game.put_header("Black", black.to_string());
    game.put_header("Result", result.as_str().to_string());
    if let Some(date) = created_at
        .map(|millis| kchess_domain::pgn::utc_date(millis as f64))
        .filter(|date| date != kchess_domain::pgn::UNKNOWN_DATE)
    {
        game.put_header("Date", date);
    }
    for (name, elo) in [("WhiteElo", white_elo), ("BlackElo", black_elo)] {
        if let Some(elo) = elo {
            game.put_header(name, elo.to_string());
        }
    }
    let mut parent = 0;
    for san in moves.split_whitespace() {
        parent = game.add_move(parent, PgnNode::with(san, None, None, None));
    }
    Ok(make_pgn(&game))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::store::migrations::migrate(&db).unwrap();
        watch(&db).unwrap();
        db
    }

    fn put(db: &Connection, account: &str, id: &str, pgn: &str) {
        db.execute(
            "INSERT INTO games (account, id, createdAt, lastMoveAt, rated, speed, perf, status,
               color, opponent, moves, pgn)
             VALUES (?1, ?2, 5, 5, 1, 'blitz', 'blitz', 'mate', 'white', 'X', 'e4', ?3)
             ON CONFLICT (account, id) DO UPDATE SET pgn = excluded.pgn",
            [account, id, pgn],
        )
        .unwrap();
    }

    fn named(db: &Connection) -> Vec<String> {
        match changed_since_read(db).unwrap() {
            Changed::Unknown => vec!["unknown".to_string()],
            Changed::Games(mut keys) => {
                keys.sort();
                keys.into_iter()
                    .map(|key| format!("{}{}/{}", u8::from(key.played), key.account, key.id))
                    .collect()
            }
        }
    }

    #[test]
    fn a_connection_names_each_game_changed_since_it_was_last_asked() {
        let db = database();
        assert_eq!(named(&db), ["unknown"], "what changed before is not known");
        assert_eq!(named(&db), [""; 0]);
        put(&db, "Alice", "a", "1. e4 *");
        put(&db, "ALICE", "a", "1. d4 *");
        put(&db, "Bob", "b", "1. e4 *");
        assert_eq!(named(&db), ["0alice/a", "0bob/b"]);
        db.execute("UPDATE games SET id = 'c' WHERE id = 'b'", [])
            .unwrap();
        db.execute("DELETE FROM games WHERE id = 'a'", []).unwrap();
        assert_eq!(named(&db), ["0alice/a", "0bob/b", "0bob/c"]);
        db.execute_batch(
            r#"INSERT INTO archived_games VALUES ('going', '{"finished":false}', 1),
                 ('over', '{"finished":true}', 2), ('damaged', 'x', 3);"#,
        )
        .unwrap();
        assert_eq!(named(&db), ["1/over"]);
        db.execute_batch("BEGIN; DELETE FROM archived_games; ROLLBACK;")
            .unwrap();
        assert_eq!(named(&db), [""; 0]);
        for _ in 0..=MOST_CHANGES_NAMED {
            put(&db, "Alice", "a", "1. e4 *");
        }
        assert_eq!(named(&db), ["unknown"], "too many to name");
        put(&db, "Alice", "a", "1. e4 *");
        assert_eq!(named(&db), ["0alice/a"]);
    }

    #[test]
    fn a_games_version_and_text_are_read_alike_one_at_a_time_and_all_at_once() {
        let db = database();
        put(&db, "Alice", "a", " 1. e4 *\n");
        put(&db, "Bob", "b", " ");
        put(&db, "Bob", "c", "1. c4 *");
        let (first, more) = synced_versions(&db, i64::MIN, 2).unwrap();
        let (rest, end) = synced_versions(&db, more.unwrap(), 2).unwrap();
        assert_eq!((first.len(), rest.len(), end), (2, 1, None));
        let mut texts = Vec::new();
        for (key, version) in first.into_iter().chain(rest) {
            let source = source(&db, &key).unwrap().unwrap();
            assert_eq!((&source.key, source.version), (&key, version));
            texts.push(source.text);
        }
        assert_eq!(texts[0], "1. e4 *");
        assert!(texts[1].contains("[White \"Bob\"]") && texts[1].contains("1. e4"));
        assert_eq!(texts[2], "1. c4 *");
        let gone = Key {
            id: "z".into(),
            ..in_order(&db).unwrap().remove(0)
        };
        assert!(source(&db, &gone).unwrap().is_none());
    }
}
