use crate::time::now_ms;
use std::collections::BTreeMap;

use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::StoreContext;
use super::sql::{Sql as _, transaction};
use crate::host::{Host, Level};
use kchess_contracts::check::{Username, check};
use kchess_contracts::defaults::default_settings;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::EngineLevel;
use kchess_contracts::types::{
    Account, AppData, GameLibraryOverview, GamePage, GamePageQuery, GameRecord, LichessGame,
    RatingSeries, Settings, StoredReview,
};
use kchess_domain::color::Color;
use kchess_domain::records::ratings::{RatedGame, rating_series};

pub const MAX_GAMES: i64 = 5000;

pub(crate) const RESULT_SQL: &str =
    "CASE WHEN winner IS NULL THEN 'draw' WHEN winner = color THEN 'win' ELSE 'loss' END";

pub(super) const GAME_KEYS: [&str; 17] = [
    "account",
    "id",
    "createdAt",
    "lastMoveAt",
    "rated",
    "speed",
    "perf",
    "status",
    "winner",
    "color",
    "opponent",
    "opponentRating",
    "playerRating",
    "ratingDiff",
    "opening",
    "moves",
    "pgn",
];

fn columns_without_pgn() -> String {
    GAME_KEYS
        .iter()
        .filter(|key| **key != "pgn")
        .copied()
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn as_json<T: Serialize>(value: T) -> Result<Value> {
    serde_json::to_value(value).map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_SAVE_THE_GAME, cause)
    })
}

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub fn disconnect_account(db: &Connection, username: &str) -> Result<()> {
    transaction(db, || {
        db.execute(
            "UPDATE accounts SET connected = 0 WHERE username = ? COLLATE NOCASE",
            [username],
        )
        .sql()?;
        db.execute(
            "DELETE FROM tokens WHERE username = ? COLLATE NOCASE",
            [username],
        )
        .sql()?;
        Ok(())
    })
}

pub fn import_token_ciphertext(
    db: &Connection,
    username: Option<&str>,
    encrypted: &str,
) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO tokens (username, encrypted) VALUES (?, ?)",
        params![username, encrypted],
    )
    .sql()?;
    Ok(())
}

pub(super) fn to_sql(value: Option<&Value>) -> Result<SqlValue> {
    Ok(match value {
        None | Some(Value::Null) => SqlValue::Null,
        Some(Value::Bool(flag)) => SqlValue::Integer(i64::from(*flag)),
        Some(Value::Number(number)) => SqlValue::Real(number.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(text)) => SqlValue::Text(text.clone()),
        Some(Value::Array(items)) => SqlValue::Text(
            items
                .iter()
                .map(|item| match item {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                })
                .collect::<Vec<_>>()
                .join(","),
        ),
        Some(other) => {
            return Err(CoreError::new(kchess_contracts::said::unsupported_value(
                other.to_string(),
            )));
        }
    })
}

fn default_settings_by_column() -> Map<String, Value> {
    match serde_json::to_value(default_settings()) {
        Ok(Value::Object(object)) => object,
        _ => unreachable!("the settings serialize as an object"),
    }
}

fn stored_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) if text.trim().is_empty() => Some(0.0),
        Value::String(text) => Some(text.trim().parse::<f64>().unwrap_or(f64::NAN)),
        _ => None,
    }
}

fn stored_setting(key: &str, default: &Value, value: &Value) -> Option<Value> {
    match (key, default) {
        ("engineLevels", _) => {
            let levels: Vec<String> = match value {
                Value::String(text) => text.split(',').map(str::to_owned).collect(),
                other => serde_json::from_value(other.clone()).ok()?,
            };
            let known: Vec<EngineLevel> = levels
                .iter()
                .filter_map(|level| EngineLevel::from_key(level))
                .collect();
            Some(json!(kchess_domain::training::engine_levels::normalize(
                &known
            )))
        }
        ("soundVolume", _) => {
            let volume = stored_number(value).filter(|volume| !volume.is_nan())?;
            let volume = if volume > 1.0 {
                (volume / 100.0).min(1.0)
            } else {
                volume
            };
            serde_json::Number::from_f64(volume).map(Value::Number)
        }
        ("correspondencePoll", _) => {
            let minutes = stored_number(value)?;
            let minutes = if minutes.is_nan() { 0.0 } else { minutes };
            serde_json::Number::from_f64(minutes.clamp(0.0, 120.0)).map(Value::Number)
        }
        (_, Value::Bool(_)) => match value {
            Value::Bool(flag) => Some(Value::Bool(*flag)),
            Value::Number(number) if number.as_f64() == Some(1.0) => Some(Value::Bool(true)),
            Value::Number(number) if number.as_f64() == Some(0.0) => Some(Value::Bool(false)),
            _ => None,
        },
        (_, Value::String(_)) => value.is_string().then(|| value.clone()),
        (_, Value::Number(_)) => stored_number(value)
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number),
        _ => None,
    }
}

pub(super) fn settings_from_stored(stored: &Map<String, Value>) -> Settings {
    let defaults = default_settings_by_column();
    let mut settings = defaults.clone();
    for (key, default) in &defaults {
        let Some(value) = stored
            .get(key)
            .filter(|value| !value.is_null())
            .and_then(|value| stored_setting(key, default, value))
        else {
            continue;
        };
        settings.insert(key.clone(), value);
        if serde_json::from_value::<Settings>(Value::Object(settings.clone())).is_err() {
            settings.insert(key.clone(), default.clone());
        }
    }
    serde_json::from_value(Value::Object(settings)).unwrap_or_else(|_| default_settings())
}

pub(super) fn sql_json(value: SqlValue) -> Value {
    match value {
        SqlValue::Null | SqlValue::Blob(_) => Value::Null,
        SqlValue::Integer(number) => json!(number),
        SqlValue::Real(number) => {
            serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number)
        }
        SqlValue::Text(text) => Value::String(text),
    }
}

fn read_settings(db: &Connection) -> Result<Option<Settings>> {
    let keys: Vec<String> = default_settings_by_column()
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    let stored: Option<Map<String, Value>> = db
        .query_row(
            &format!("SELECT {} FROM settings WHERE id = 1", keys.join(", ")),
            [],
            |row| {
                keys.iter()
                    .enumerate()
                    .map(|(index, key)| Ok((key.clone(), sql_json(row.get(index)?))))
                    .collect::<rusqlite::Result<Map<_, _>>>()
            },
        )
        .optional()
        .sql()?;
    Ok(stored.map(|stored| settings_from_stored(&stored)))
}

pub fn save_settings(db: &Connection, settings: &Settings) -> Result<Settings> {
    let Value::Object(object) = as_json(settings)? else {
        return Err(CoreError::new(
            kchess_contracts::said::THE_SETTINGS_ARE_NOT_AN_OBJECT,
        ));
    };
    let keys: Vec<&String> = object.keys().collect();
    let params = object
        .values()
        .map(|value| to_sql(Some(value)))
        .collect::<Result<Vec<_>>>()?;
    let sql = format!(
        "INSERT OR REPLACE INTO settings (id, {}) VALUES (1, {})",
        keys.iter()
            .map(|key| key.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        vec!["?"; keys.len()].join(", ")
    );
    db.execute(&sql, params_from_iter(params)).sql()?;
    Ok(settings.clone())
}

pub fn get_settings(db: &Connection) -> Result<Settings> {
    Ok(read_settings(db)?.unwrap_or_else(default_settings))
}

pub fn load_app_data(db: &Connection) -> Result<AppData> {
    let mut statement = db
        .prepare(
            "SELECT username, connected, lastSyncedAt, syncedPlayTime, gameAlerts FROM accounts ORDER BY rowid",
        )
        .sql()?;
    let accounts = statement
        .query_map([], |row| {
            Ok(Account {
                username: row.get(0)?,
                connected: row.get::<_, i64>(1)? == 1,
                last_synced_at: row.get(2)?,
                synced_play_time: row.get(3)?,
                game_alerts: row.get::<_, i64>(4)? == 1,
            })
        })
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()?;
    let game_count = db
        .query_row("SELECT COUNT(*) AS total FROM games", [], |row| row.get(0))
        .sql()?;
    Ok(AppData {
        settings: get_settings(db)?.core(),
        accounts,
        game_count,
    })
}

pub fn save_login(db: &Connection, username: &str, encrypted: &str) -> Result<AppData> {
    transaction(db, || {
        db.execute(
            "INSERT OR REPLACE INTO tokens (username, encrypted) VALUES (?, ?)",
            params![username, encrypted],
        )
        .sql()?;
        let updated = db
            .execute(
                "UPDATE accounts SET connected = 1 WHERE username = ? COLLATE NOCASE",
                params![username],
            )
            .sql()?;
        if updated == 0 {
            db.execute(
                "INSERT INTO accounts (username, connected) VALUES (?, 1)",
                params![username],
            )
            .sql()?;
        }
        db.execute(
            "DELETE FROM dismissed_friends WHERE username = ? COLLATE NOCASE",
            params![username],
        )
        .sql()?;
        Ok(())
    })?;
    load_app_data(db)
}

pub fn token_ciphertext(db: &Connection, username: &str) -> Result<Option<String>> {
    db.query_row(
        "SELECT encrypted FROM tokens WHERE username = ? COLLATE NOCASE",
        [username],
        |row| row.get(0),
    )
    .optional()
    .sql()
}

fn like_escaped(text: &str) -> String {
    let mut escaped = String::new();
    for character in text.chars() {
        if matches!(character, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

fn game_from_row(row: &Row<'_>) -> rusqlite::Result<LichessGame> {
    Ok(LichessGame {
        id: row.get("id")?,
        account: row.get("account")?,
        created_at: row.get("createdAt")?,
        last_move_at: row.get("lastMoveAt")?,
        rated: row.get::<_, i64>("rated")? == 1,
        speed: row.get::<_, String>("speed")?.into(),
        perf: row.get::<_, String>("perf")?.into(),
        status: row.get::<_, String>("status")?.into(),
        winner: row
            .get::<_, Option<String>>("winner")?
            .as_deref()
            .and_then(kchess_domain::color::from_name),
        color: if row.get::<_, String>("color")? == "black" {
            Color::Black
        } else {
            Color::White
        },
        opponent: row.get("opponent")?,
        opponent_rating: row.get("opponentRating")?,
        player_rating: row.get("playerRating")?,
        rating_diff: row.get("ratingDiff")?,
        opening: row.get("opening")?,
        moves: row.get("moves")?,
        pgn: None,
    })
}

pub fn game_page(ctx: &StoreContext, query: &GamePageQuery) -> Result<GamePage> {
    let db = ctx.db;
    let mut clauses: Vec<String> = Vec::new();
    let mut params: Vec<SqlValue> = Vec::new();
    if let Some(account) = query
        .account
        .as_deref()
        .filter(|account| !account.is_empty())
    {
        clauses.push("account = ? COLLATE NOCASE".into());
        params.push(SqlValue::Text(account.to_owned()));
    }
    if let Some(result) = query.result {
        clauses.push(format!("({RESULT_SQL}) = ?"));
        params.push(SqlValue::Text(result.as_str().to_owned()));
    }
    if let Some(rated) = query.rated {
        clauses.push("rated = ?".into());
        params.push(SqlValue::Integer(i64::from(rated)));
    }
    if let Some(search) = &query.search {
        let pattern = format!("%{}%", like_escaped(search));
        clauses.push(
            "(opponent LIKE ? ESCAPE '\\' OR COALESCE(opening, '') LIKE ? ESCAPE '\\')".into(),
        );
        params.push(SqlValue::Text(pattern.clone()));
        params.push(SqlValue::Text(pattern));
    }
    let filter = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let count_key = format!(
        "{}|{}|{}|{}",
        query
            .account
            .as_deref()
            .filter(|account| !account.is_empty())
            .unwrap_or(""),
        query.result.map_or("", |result| result.as_str()),
        query
            .rated
            .map_or("any".to_string(), |rated| rated.to_string()),
        query.search.as_deref().unwrap_or("")
    );
    let total: i64 = match ctx.cache.count(db, &count_key) {
        Some(total) => total,
        None => {
            let total = db
                .query_row(
                    &format!("SELECT COUNT(*) AS total FROM games {filter}"),
                    params_from_iter(params.iter().cloned()),
                    |row| row.get(0),
                )
                .sql()?;
            ctx.cache.remember_count(db, count_key, total);
            total
        }
    };
    let mut page_params = params;
    page_params.push(SqlValue::Integer(query.limit as i64));
    page_params.push(SqlValue::Integer(query.offset as i64));
    let mut statement = db
        .prepare(&format!(
            "SELECT {} FROM games {filter} ORDER BY createdAt DESC, account, id LIMIT ? OFFSET ?",
            columns_without_pgn()
        ))
        .sql()?;
    let games = statement
        .query_map(params_from_iter(page_params), game_from_row)
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()?;
    Ok(GamePage { games, total })
}

fn game_record(row: &Row<'_>) -> rusqlite::Result<(String, GameRecord)> {
    Ok((
        row.get("name")?,
        GameRecord {
            total: row.get("total")?,
            win: row.get::<_, Option<i64>>("win")?.unwrap_or(0),
            loss: row.get::<_, Option<i64>>("loss")?.unwrap_or(0),
            draw: row.get::<_, Option<i64>>("draw")?.unwrap_or(0),
        },
    ))
}

fn game_records(db: &Connection, sql: &str) -> Result<BTreeMap<String, GameRecord>> {
    let mut statement = db.prepare(sql).sql()?;
    let records = statement
        .query_map([], game_record)
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()?;
    Ok(records.into_iter().collect())
}

pub fn game_library_overview(ctx: &StoreContext) -> Result<GameLibraryOverview> {
    if let Some(cached) = ctx.cache.overview(ctx.db) {
        return Ok(cached);
    }
    let db = ctx.db;
    const AGGREGATES: &str = "COUNT(*) AS total,
    SUM(winner = color) AS win,
    SUM(winner IS NOT NULL AND winner != color) AS loss,
    SUM(winner IS NULL) AS draw";
    let overview = GameLibraryOverview {
        by_account: game_records(
            db,
            &format!(
                "SELECT lower(account) AS name, {AGGREGATES} FROM games GROUP BY account COLLATE NOCASE"
            ),
        )?,
        versus: game_records(
            db,
            &format!(
                "SELECT lower(opponent) AS name, {AGGREGATES} FROM games
      WHERE account IN (SELECT username FROM accounts WHERE connected = 1)
        AND opponent COLLATE NOCASE IN (SELECT username FROM accounts)
      GROUP BY lower(opponent)"
            ),
        )?,
    };
    ctx.cache.remember_overview(db, &overview);
    Ok(overview)
}

pub fn rating_history(db: &Connection, account: &str) -> Result<Vec<RatingSeries>> {
    let after_game = kchess_domain::chesscom::username_of(account).is_some();
    let mut statement = db
        .prepare(
            "SELECT createdAt, perf, playerRating + COALESCE(ratingDiff, 0)
    FROM games WHERE account = ?1 COLLATE NOCASE AND rated = 1
      AND playerRating IS NOT NULL AND (ratingDiff IS NOT NULL OR ?2)
    ORDER BY createdAt, id",
        )
        .sql()?;
    let rows = statement
        .query_map(params![account, after_game], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()?;
    Ok(rating_series(rows.iter().map(
        |(created_at, perf, rating)| RatedGame {
            created_at: *created_at,
            perf,
            rating: *rating,
        },
    )))
}

pub fn pending_game_ids(db: &Connection, account: &str) -> Result<Vec<String>> {
    let mut statement = db
        .prepare("SELECT id FROM pending_game_sync WHERE account = ? COLLATE NOCASE ORDER BY id")
        .sql()?;
    statement
        .query_map([account], |row| row.get(0))
        .sql()?
        .collect::<rusqlite::Result<Vec<String>>>()
        .sql()
}

pub fn game_pgn(db: &Connection, account: &str, id: &str) -> Result<Option<String>> {
    let pgn = db
        .query_row(
            "SELECT pgn FROM games WHERE account = ? COLLATE NOCASE AND id = ?",
            params![account, id],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()
        .sql()?;
    Ok(pgn.flatten())
}

pub fn synced_game(db: &Connection, id: &str) -> Result<Option<LichessGame>> {
    db.query_row(
        "SELECT * FROM games WHERE id = ? ORDER BY account COLLATE NOCASE LIMIT 1",
        [id],
        |row| {
            let mut game = game_from_row(row)?;
            game.pgn = row.get("pgn")?;
            Ok(game)
        },
    )
    .optional()
    .sql()
}

pub fn read_api_cache(host: &dyn Host, db: &Connection, key: &str) -> Result<Value> {
    let row = db
        .query_row(
            "SELECT value, fetchedAt FROM api_cache WHERE key = ?",
            [key],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()
        .sql()?;
    Ok(match row {
        Some((text, fetched_at)) => match serde_json::from_str::<Value>(&text) {
            Ok(value) => json!({ "value": value, "fetchedAt": fetched_at }),
            Err(cause) => {
                host.log(
                    Level::Debug,
                    "store",
                    &format!("API cache entry is invalid: {key} {cause}"),
                );
                Value::Null
            }
        },
        None => Value::Null,
    })
}

pub const EXPORTED_GAME_CACHE: &str = "exportGame:";
const EXPORTED_GAMES_KEPT: i64 = 200;

pub fn write_api_cache(db: &Connection, key: &str, value: &Value) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO api_cache (key, value, fetchedAt) VALUES (?, ?, ?)",
        params![key, value.to_string(), now_ms()],
    )
    .sql()?;
    if key.starts_with(EXPORTED_GAME_CACHE) {
        let pattern = format!("{EXPORTED_GAME_CACHE}%");
        db.execute(
            "DELETE FROM api_cache WHERE key LIKE ?1 AND key NOT IN (
               SELECT key FROM api_cache WHERE key LIKE ?1 ORDER BY fetchedAt DESC, rowid DESC LIMIT ?2)",
            params![pattern, EXPORTED_GAMES_KEPT],
        )
        .sql()?;
    }
    Ok(())
}

fn lichess_username(name: &str) -> Result<String> {
    check::<Username>(Value::String(name.to_owned()))
        .map(Username::into_string)
        .map_err(CoreError::new)
}

pub fn add_account(db: &Connection, username: &str, connected: bool) -> Result<AppData> {
    let normalized = lichess_username(username)?;
    let existing = db
        .query_row(
            "SELECT username, connected FROM accounts WHERE username = ? COLLATE NOCASE",
            [&normalized],
            |row| row.get::<_, i64>(1),
        )
        .optional()
        .sql()?;
    match existing {
        Some(was_connected) => {
            if connected && was_connected != 1 {
                db.execute(
                    "UPDATE accounts SET connected = 1 WHERE username = ? COLLATE NOCASE",
                    [&normalized],
                )
                .sql()?;
            }
        }
        None => {
            db.execute(
                "INSERT INTO accounts (username, connected) VALUES (?, ?)",
                params![normalized, i64::from(connected)],
            )
            .sql()?;
        }
    }
    db.execute(
        "DELETE FROM dismissed_friends WHERE username = ? COLLATE NOCASE",
        [&normalized],
    )
    .sql()?;
    load_app_data(db)
}

pub fn add_friends(db: &Connection, usernames: &[String]) -> Result<AppData> {
    transaction(db, || {
        for raw in usernames {
            let name = lichess_username(raw)?;
            let exists = db
                .query_row(
                    "SELECT 1 FROM accounts WHERE username = ? COLLATE NOCASE",
                    [&name],
                    |_| Ok(()),
                )
                .optional()
                .sql()?;
            if exists.is_none() {
                db.execute(
                    "INSERT INTO accounts (username, connected) VALUES (?, 0)",
                    [&name],
                )
                .sql()?;
            }
            db.execute(
                "DELETE FROM dismissed_friends WHERE username = ? COLLATE NOCASE",
                [&name],
            )
            .sql()?;
        }
        Ok(())
    })?;
    load_app_data(db)
}

pub fn dismissed_friends(db: &Connection) -> Result<Vec<String>> {
    let mut statement = db.prepare("SELECT username FROM dismissed_friends").sql()?;
    let names = statement
        .query_map([], |row| row.get::<_, String>(0))
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()?;
    Ok(names.iter().map(|name| name.to_lowercase()).collect())
}

pub(super) fn purge_account_data(
    db: &Connection,
    account: &str,
    usage: bool,
) -> rusqlite::Result<()> {
    let gone = |column: &str| {
        format!(
            "(EXISTS (SELECT 1 FROM games g WHERE g.id = {column} AND g.account = ?1 COLLATE NOCASE)
              AND NOT EXISTS (SELECT 1 FROM games g WHERE g.id = {column} AND g.account <> ?1 COLLATE NOCASE))"
        )
    };
    db.execute(
        &format!(
            "DELETE FROM reviews WHERE key IN (SELECT reviewKey FROM game_reviews WHERE {})
               AND NOT EXISTS (SELECT 1 FROM game_reviews other
                                WHERE other.reviewKey = reviews.key AND NOT {})",
            gone("game_reviews.gameId"),
            gone("other.gameId")
        ),
        [account],
    )?;
    db.execute(
        &format!(
            "DELETE FROM game_reviews WHERE {}",
            gone("game_reviews.gameId")
        ),
        [account],
    )?;
    db.execute(
        "DELETE FROM games WHERE account = ? COLLATE NOCASE",
        [account],
    )?;
    db.execute(
        "DELETE FROM pending_game_sync WHERE account = ? COLLATE NOCASE",
        [account],
    )?;
    let prefix_length = i64::try_from(account.encode_utf16().count() + 1).unwrap_or(i64::MAX);
    db.execute(
        "DELETE FROM api_cache WHERE substr(key, 1, ?) = ? COLLATE NOCASE",
        params![prefix_length, format!("{account}:")],
    )?;
    db.execute(
        r"DELETE FROM position_lookups WHERE key LIKE ? ESCAPE '\'",
        [format!("player:%\"player\":\"{}\"%", like_escaped(account))],
    )?;
    if usage {
        db.execute(
            "DELETE FROM usage WHERE account = ? COLLATE NOCASE",
            [account],
        )?;
    }
    db.execute(
        "DELETE FROM lichess_review_checks WHERE NOT EXISTS (SELECT 1 FROM games WHERE games.id = lichess_review_checks.id)",
        [],
    )?;
    Ok(())
}

pub fn logout_accounts(db: &Connection, username: Option<&str>) -> Result<AppData> {
    transaction(db, || {
        let filter = username.map_or(SqlValue::Null, |name| SqlValue::Text(name.to_owned()));
        let accounts = {
            let mut statement = db
                .prepare(
                    "SELECT username FROM accounts WHERE connected = 1 AND (? IS NULL OR username = ? COLLATE NOCASE)",
                )
                .sql()?;
            statement
                .query_map(params_from_iter([filter.clone(), filter]), |row| {
                    row.get::<_, String>(0)
                })
                .sql()?
                .collect::<rusqlite::Result<Vec<_>>>()
                .sql()?
        };
        for account in &accounts {
            purge_account_data(db, account, true).sql()?;
            db.execute(
                "DELETE FROM tokens WHERE username = ? COLLATE NOCASE",
                [account],
            )
            .sql()?;
            db.execute(
                "DELETE FROM accounts WHERE username = ? COLLATE NOCASE",
                [account],
            )
            .sql()?;
        }
        if username.is_none() {
            db.execute("DELETE FROM tokens", []).sql()?;
        }
        Ok(())
    })?;
    load_app_data(db)
}

pub fn set_game_alerts(db: &Connection, username: &str, on: bool) -> Result<AppData> {
    let changed = db
        .execute(
            "UPDATE accounts SET gameAlerts = ? WHERE username = ? COLLATE NOCASE AND connected = 0",
            params![on as i64, username],
        )
        .sql()?;
    if changed == 0 {
        return Err(CoreError::new(
            kchess_contracts::said::THAT_PLAYER_IS_NOT_ON_YOUR_FOLLOWING,
        ));
    }
    load_app_data(db)
}

pub fn remove_account(db: &Connection, username: &str) -> Result<AppData> {
    transaction(db, || {
        let connected = db
            .query_row(
                "SELECT connected FROM accounts WHERE username = ? COLLATE NOCASE",
                [username],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .sql()?;
        if connected == Some(0) {
            db.execute(
                "INSERT OR REPLACE INTO dismissed_friends (username, dismissedAt) VALUES (?, ?)",
                params![username, now_ms()],
            )
            .sql()?;
        }
        purge_account_data(db, username, true).sql()?;
        db.execute(
            "DELETE FROM tokens WHERE username = ? COLLATE NOCASE",
            [username],
        )
        .sql()?;
        db.execute(
            "DELETE FROM accounts WHERE username = ? COLLATE NOCASE",
            [username],
        )
        .sql()?;
        Ok(())
    })?;
    load_app_data(db)
}

pub fn clear_account_data(db: &Connection, username: &str) -> Result<AppData> {
    transaction(db, || {
        purge_account_data(db, username, false).sql()?;
        db.execute(
            "UPDATE accounts SET lastSyncedAt = NULL, syncedPlayTime = NULL WHERE username = ? COLLATE NOCASE",
            [username],
        )
        .sql()?;
        Ok(())
    })?;
    load_app_data(db)
}

pub(super) fn in_progress(game: &Value) -> bool {
    kchess_domain::records::games::is_game_in_progress(game.get("status"))
}

pub(super) struct GameRows<'db> {
    upsert: rusqlite::Statement<'db>,
}

impl<'db> GameRows<'db> {
    pub(super) fn new(db: &'db Connection) -> Result<Self> {
        let updates = GAME_KEYS
            .iter()
            .filter(|key| **key != "account" && **key != "id")
            .map(|key| format!("{key} = excluded.{key}"))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "INSERT INTO games ({}) VALUES ({}) ON CONFLICT(account, id) DO UPDATE SET {updates}",
            GAME_KEYS.join(", "),
            vec!["?"; GAME_KEYS.len()].join(", ")
        );
        Ok(GameRows {
            upsert: db.prepare(&sql).sql()?,
        })
    }

    pub(super) fn write(&mut self, game: &Value, account: Option<&str>) -> Result<()> {
        let params = GAME_KEYS
            .iter()
            .map(|key| match (*key, account) {
                ("account", Some(account)) => Ok(SqlValue::Text(account.to_owned())),
                (key, _) => to_sql(game.get(key)),
            })
            .collect::<Result<Vec<_>>>()?;
        self.upsert.execute(params_from_iter(params)).sql()?;
        Ok(())
    }

    pub(super) fn write_game(&mut self, game: &LichessGame, account: &str) -> Result<()> {
        let text = |text: &str| SqlValue::Text(text.to_owned());
        let optional = |text: Option<&str>| {
            text.map_or(SqlValue::Null, |text| SqlValue::Text(text.to_owned()))
        };
        let number = |number: Option<i64>| number.map_or(SqlValue::Null, SqlValue::Integer);
        let row: [(&str, SqlValue); GAME_KEYS.len()] = [
            ("account", text(account)),
            ("id", text(&game.id)),
            ("createdAt", SqlValue::Integer(game.created_at)),
            ("lastMoveAt", SqlValue::Integer(game.last_move_at)),
            ("rated", SqlValue::Integer(i64::from(game.rated))),
            ("speed", text(game.speed.as_str())),
            ("perf", text(game.perf.as_str())),
            ("status", text(game.status.as_str())),
            (
                "winner",
                optional(game.winner.map(kchess_domain::color::name)),
            ),
            ("color", text(kchess_domain::color::name(game.color))),
            ("opponent", text(&game.opponent)),
            ("opponentRating", number(game.opponent_rating)),
            ("playerRating", number(game.player_rating)),
            ("ratingDiff", number(game.rating_diff)),
            ("opening", optional(game.opening.as_deref())),
            ("moves", text(&game.moves)),
            ("pgn", optional(game.pgn.as_deref())),
        ];
        debug_assert!(row.iter().map(|(key, _)| *key).eq(GAME_KEYS));
        self.upsert
            .execute(params_from_iter(row.into_iter().map(|(_, value)| value)))
            .sql()?;
        Ok(())
    }
}

pub(super) fn keep_pending(db: &Connection, account: &str, id: &Value) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO pending_game_sync (account, id)
         SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM accounts WHERE username = ?1 COLLATE NOCASE)",
        params_from_iter([SqlValue::Text(account.to_owned()), to_sql(Some(id))?]),
    )
    .sql()?;
    Ok(())
}

pub(super) fn trim_games(db: &Connection, account: &str) -> Result<()> {
    db.execute(
        &format!(
            "DELETE FROM games WHERE account = ?1 COLLATE NOCASE AND rowid NOT IN (SELECT rowid FROM games WHERE account = ?1 COLLATE NOCASE ORDER BY createdAt DESC LIMIT {MAX_GAMES})"
        ),
        [account],
    )
    .sql()?;
    Ok(())
}

fn upsert_games(
    host: &dyn Host,
    db: &Connection,
    username: &str,
    games: &[Value],
    synced_at: Option<i64>,
    reviews: &[StoredReview],
) -> Result<()> {
    transaction(db, || {
        let exists = db
            .query_row(
                "SELECT 1 FROM accounts WHERE username = ? COLLATE NOCASE",
                [username],
                |_| Ok(()),
            )
            .optional()
            .sql()?;
        if exists.is_none() {
            return Err(CoreError::new(
                kchess_contracts::said::THIS_ACCOUNT_WAS_REMOVED_DURING_SYNC,
            ));
        }
        let mut rows = GameRows::new(db)?;
        for game in games {
            let id = game.get("id").unwrap_or(&Value::Null);
            if in_progress(game) {
                keep_pending(db, username, id)?;
            } else {
                rows.write(game, None)?;
                db.execute(
                    "DELETE FROM pending_game_sync WHERE account = ? COLLATE NOCASE AND id = ?",
                    params_from_iter([SqlValue::Text(username.to_owned()), to_sql(Some(id))?]),
                )
                .sql()?;
            }
        }
        for review in reviews {
            super::reviews::write_review(host, db, review.clone())?;
        }
        if let Some(synced_at) = synced_at {
            trim_games(db, username)?;
            db.execute(
                "UPDATE accounts SET lastSyncedAt = ? WHERE username = ? COLLATE NOCASE",
                params![synced_at, username],
            )
            .sql()?;
        }
        Ok(())
    })
}

pub fn save_games_page(
    host: &dyn Host,
    db: &Connection,
    username: &str,
    games: &[Value],
    reviews: &[StoredReview],
) -> Result<()> {
    upsert_games(host, db, username, games, None, reviews)
}

pub fn save_games(
    host: &dyn Host,
    db: &Connection,
    username: &str,
    games: &[Value],
    synced_at: Option<i64>,
) -> Result<AppData> {
    upsert_games(
        host,
        db,
        username,
        games,
        Some(synced_at.unwrap_or_else(now_ms)),
        &[],
    )?;
    load_app_data(db)
}

pub fn save_synced_play_time(db: &Connection, username: &str, play_time: i64) -> Result<()> {
    db.execute(
        "UPDATE accounts SET syncedPlayTime = ? WHERE username = ? COLLATE NOCASE",
        params![play_time, username],
    )
    .sql()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kchess_contracts::types::{
        CoordinateMode, EngineLevel, PieceAnimation, PromotionMode, ReviewAuto,
    };

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::store::migrations::migrate(&db).unwrap();
        db
    }

    #[test]
    fn stored_speeds_and_perfs_read_back_unchanged() {
        use kchess_domain::named::Named;
        use kchess_domain::perf::{Perf, Speed};
        use kchess_domain::records::games::GameStatus;
        let db = database();
        db.execute_batch(
            "INSERT INTO games (account, id, createdAt, lastMoveAt, rated, speed, perf, status,
                                color, opponent, moves)
               VALUES ('Alice', 'Known001', 1, 1, 1, 'correspondence', 'kingOfTheHill', 'mate',
                       'white', 'X', ''),
                      ('Alice', 'Newer001', 1, 1, 1, 'hyperBullet', 'puzzle', 'someNewEnding',
                       'white', 'X', '');",
        )
        .unwrap();
        let known = synced_game(&db, "Known001").unwrap().unwrap();
        assert_eq!(known.speed, Named::Known(Speed::Correspondence));
        assert_eq!(known.status, Named::Known(GameStatus::Mate));
        assert_eq!(
            known.perf,
            Named::Known(Perf::Variant(
                kchess_domain::variant::Variant::KingOfTheHill
            ))
        );
        let newer = synced_game(&db, "Newer001").unwrap().unwrap();
        assert_eq!(newer.speed, Named::Other("hyperBullet".into()));
        assert_eq!(newer.perf, Named::Other("puzzle".into()));
        assert_eq!(newer.status, Named::Other("someNewEnding".into()));
        for (game, speed, perf, status) in [
            (known, "correspondence", "kingOfTheHill", "mate"),
            (newer, "hyperBullet", "puzzle", "someNewEnding"),
        ] {
            let wire = serde_json::to_value(&game).unwrap();
            assert_eq!(
                (
                    wire["speed"].as_str(),
                    wire["perf"].as_str(),
                    wire["status"].as_str()
                ),
                (Some(speed), Some(perf), Some(status))
            );
            assert_eq!(serde_json::from_value::<LichessGame>(wire).unwrap(), game);
        }
    }

    #[test]
    fn clearing_an_account_keeps_reviews_that_are_not_its_games() {
        let db = database();
        let review = |key: &str| {
            format!(
                "INSERT INTO reviews (key, source, complete, depth, data, summary, updatedAt)
                   VALUES ('{key}', 'local', 1, 18, '{{}}', '{{}}', 1);"
            )
        };
        let game = |account: &str, id: &str| {
            format!(
                "INSERT INTO games (account, id, createdAt, lastMoveAt, rated, speed, perf, status,
                                    color, opponent, moves)
                   VALUES ('{account}', '{id}', 1, 1, 1, 'blitz', 'blitz', 'mate', 'white', 'X', '');"
            )
        };
        db.execute_batch(
            &[
                review("board"),
                review("archived"),
                review("alice"),
                review("shared"),
                game("Alice", "Alice001"),
                game("Bob", "BobGame1"),
                "INSERT INTO game_reviews VALUES ('Alice001', 'alice'), ('Local001', 'archived'),
                 ('Alice001', 'shared'), ('BobGame1', 'shared');"
                    .to_string(),
            ]
            .concat(),
        )
        .unwrap();
        purge_account_data(&db, "alice", true).unwrap();
        let mut kept: Vec<String> = db
            .prepare("SELECT key FROM reviews ORDER BY key")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        kept.sort();
        assert_eq!(kept, ["archived", "board", "shared"]);
        let links: i64 = db
            .query_row("SELECT count(*) FROM game_reviews", [], |row| row.get(0))
            .unwrap();
        assert_eq!(links, 2, "the archived game's and Bob's links stay");
    }

    #[test]
    fn saved_settings_read_back_unchanged() {
        let db = database();
        let mut fields = default_settings().into_inner();
        fields.frontend.figurine_notation = true;
        fields.frontend.sound_volume = 0.25;
        fields.frontend.sound_theme = kchess_contracts::types::SoundTheme::Piano;
        fields.core.engine_levels = vec![EngineLevel::Gm];
        let settings = Settings::new(fields).unwrap();
        save_settings(&db, &settings).unwrap();
        assert_eq!(get_settings(&db).unwrap(), settings);
    }

    #[test]
    fn stored_settings_no_longer_offered_are_normalized() {
        let db = database();
        db.execute_batch(
            "INSERT INTO settings (id, appearance, boardTheme, coordinates, soundEnabled, soundVolume, enginePath, promotion, pieceAnimation, reviewAuto, engineLevels, correspondencePoll)
               VALUES (1, 'dark', 'brown', 'bogus', 1, 80, '/x', 'rook', 'warp', 'sometimes', 'club,nonsense', 900);",
        )
        .unwrap();
        let settings = read_settings(&db).unwrap().unwrap();
        assert_eq!(settings.frontend.coordinates, CoordinateMode::Inside);
        assert_eq!(settings.frontend.promotion, PromotionMode::Premove);
        assert_eq!(settings.frontend.piece_animation, PieceAnimation::Normal);
        assert_eq!(settings.core.review_auto, ReviewAuto::Recent);
        assert_eq!(settings.frontend.sound_volume, 0.8);
        assert_eq!(settings.core.correspondence_poll, 120.0);
        assert_eq!(settings.core.engine_levels, [EngineLevel::Club]);
    }
}
