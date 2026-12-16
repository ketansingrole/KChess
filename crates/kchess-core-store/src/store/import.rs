use std::fs;
use std::path::Path;

use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params_from_iter};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Map, Value, json};

use std::sync::Arc;

use super::decode::{Listed, Loose, Object, into_object, object, present};
use super::games::{
    GameRows, MAX_GAMES, keep_pending, save_settings, settings_from_stored, sql_json, to_sql,
};
use super::sql::{Sql as _, transaction};
use super::{Database, StoreContext};
use crate::host::Level;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::Settings;
use kchess_domain::js;

pub struct PlainToken {
    pub account: Option<String>,
    pub token: String,
}

fn log(ctx: &StoreContext, level: Level, message: &str) {
    ctx.host.log(level, "store", message);
}

pub fn remove_legacy_database(path: &Path) -> std::io::Result<()> {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut file = path.as_os_str().to_os_string();
        file.push(suffix);
        match fs::remove_file(&file) {
            Err(cause) if cause.kind() != std::io::ErrorKind::NotFound => return Err(cause),
            _ => {}
        }
    }
    Ok(())
}

pub fn legacy_import_pending(ctx: &StoreContext) -> Result<bool> {
    let exists = ctx
        .config
        .legacy_database_path
        .as_deref()
        .is_some_and(std::path::Path::exists);
    Ok(exists && (deferred(ctx.db)? || profile_empty(ctx)?))
}

fn deferred(db: &Connection) -> Result<bool> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM legacy_import)", [], |row| {
        row.get(0)
    })
    .sql()
}

fn set_deferred(db: &Connection, waiting: bool) -> Result<()> {
    if waiting {
        db.execute(
            "INSERT OR IGNORE INTO legacy_import (id, deferredAt) VALUES (1, ?)",
            [crate::time::now_ms()],
        )
    } else {
        db.execute("DELETE FROM legacy_import", [])
    }
    .sql()?;
    Ok(())
}

fn profile_empty(ctx: &StoreContext) -> Result<bool> {
    let db = ctx.db;
    let count = |sql: &str| -> Result<i64> { db.query_row(sql, [], |row| row.get(0)).sql() };
    let settings = db
        .query_row("SELECT id FROM settings WHERE id = 1", [], |row| {
            row.get::<_, i64>(0)
        })
        .optional()
        .sql()?;
    Ok(count("SELECT COUNT(*) AS n FROM accounts")? == 0
        && count("SELECT COUNT(*) AS n FROM games")? == 0
        && count("SELECT COUNT(*) AS n FROM tokens")? == 0
        && settings.is_none())
}

pub fn migrate(ctx: &StoreContext) -> Result<()> {
    if profile_empty(ctx)? {
        if imported_json_backup(ctx)? {
            return Ok(());
        }
        from_legacy(ctx, Target::Empty);
    } else if deferred(ctx.db)? {
        from_legacy(ctx, Target::Used);
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Empty,
    Used,
}

fn read_json(path: &Path) -> std::result::Result<Value, String> {
    fs::read_to_string(path)
        .map_err(|cause| cause.to_string())
        .and_then(|text| serde_json::from_str(&text).map_err(|cause| cause.to_string()))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Backup {
    settings: Loose<Map<String, Value>>,
    accounts: Option<Listed<Object<BackupAccount>>>,
    games: Option<Listed<Value>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BackupAccount {
    username: Loose<String>,
    connected: Option<Value>,
}

struct ImportGame {
    saved: Value,
    view: GameView,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GameView {
    status: Option<Value>,
    account: Loose<String>,
    id: Option<Value>,
    #[serde(deserialize_with = "present")]
    created_at: Option<Value>,
}

impl ImportGame {
    fn new(saved: Value) -> Self {
        let view = object(&saved).unwrap_or_default();
        ImportGame { saved, view }
    }

    fn in_progress(&self) -> bool {
        kchess_domain::records::games::is_game_in_progress(self.view.status.as_ref())
    }
}

fn newest_games(games: Option<Listed<Value>>) -> Result<Vec<ImportGame>> {
    let mut games: Vec<ImportGame> = match games {
        None => Vec::new(),
        Some(Listed::List(items)) => items.into_iter().map(ImportGame::new).collect(),
        Some(Listed::Other) => {
            return Err(CoreError::new(
                kchess_contracts::said::THE_OLD_PROFILES_GAMES_ARE_NOT_A,
            ));
        }
    };
    let created_or_oldest = |game: &ImportGame| {
        let time = js::to_number(game.view.created_at.as_ref());
        if time.is_nan() {
            f64::NEG_INFINITY
        } else {
            time
        }
    };
    games.sort_by(|a, b| created_or_oldest(b).total_cmp(&created_or_oldest(a)));
    games.truncate(MAX_GAMES as usize);
    Ok(games)
}

fn insert_backup_accounts(
    db: &Connection,
    accounts: Option<&Listed<Object<BackupAccount>>>,
) -> Result<()> {
    let accounts = match accounts {
        None => &[][..],
        Some(Listed::List(accounts)) => accounts.as_slice(),
        Some(Listed::Other) => {
            return Err(CoreError::new(
                kchess_contracts::said::THE_OLD_PROFILES_ACCOUNTS_ARE_NOT_A,
            ));
        }
    };
    for account in accounts.iter().filter_map(|account| account.0.as_ref()) {
        let Some(username) = account
            .username
            .0
            .as_ref()
            .filter(|name| !name.trim().is_empty())
        else {
            continue;
        };
        db.execute(
            "INSERT OR REPLACE INTO accounts (username, connected, lastSyncedAt) VALUES (?, ?, ?)",
            params_from_iter([
                SqlValue::Text(username.clone()),
                SqlValue::Integer(i64::from(!js::falsy(account.connected.as_ref()))),
                SqlValue::Null,
            ]),
        )
        .sql()?;
    }
    Ok(())
}

fn insert_backup_tokens(db: &Connection, tokens: Option<&Map<String, Value>>) -> Result<()> {
    let Some(entries) = tokens else {
        return Err(CoreError::new(
            kchess_contracts::said::TOKENS_IS_NOT_AN_OBJECT,
        ));
    };
    for (username, encrypted) in entries {
        db.execute(
            "INSERT OR REPLACE INTO tokens (username, encrypted) VALUES (?, ?)",
            params_from_iter([SqlValue::Text(username.clone()), to_sql(Some(encrypted))?]),
        )
        .sql()?;
    }
    Ok(())
}

fn imported_json_backup(ctx: &StoreContext) -> Result<bool> {
    let data_path = ctx.config.data_dir.join("kchess-data.json");
    let token_path = ctx.config.data_dir.join("lichess-tokens.json");
    let raw: Value = match read_json(&data_path) {
        Ok(raw) => raw,
        Err(cause) => {
            log(
                ctx,
                Level::Debug,
                &format!("No JSON backup to migrate: {cause}"),
            );
            return Ok(false);
        }
    };
    if js::falsy(Some(&raw)) {
        return Ok(false);
    }
    let backup: Backup = into_object(raw).unwrap_or_default();
    let settings = backup_settings(&backup.settings.0.unwrap_or_default());
    let accounts = backup.accounts;
    let games = newest_games(backup.games)?;

    let tokens: Option<Option<Map<String, Value>>> = match read_json(&token_path) {
        Ok(value) => Some(serde_json::from_value(value).ok()),
        Err(cause) => {
            log(
                ctx,
                Level::Debug,
                &format!("No token backup to migrate: {cause}"),
            );
            None
        }
    };

    let imported = transaction(ctx.db, || {
        save_settings(ctx.db, &settings)?;
        insert_backup_accounts(ctx.db, accounts.as_ref())?;
        let mut rows = GameRows::new(ctx.db)?;
        for game in &games {
            insert_game(&mut rows, ctx.db, game)?;
        }
        if let Some(tokens) = &tokens {
            insert_backup_tokens(ctx.db, tokens.as_ref())?;
        }
        Ok(())
    });
    if let Err(cause) = imported {
        log(
            ctx,
            Level::Debug,
            &format!("JSON migration failed: {cause}"),
        );
        return Ok(false);
    }

    if let Err(cause) = fs::rename(&data_path, with_bak(&data_path)) {
        log(
            ctx,
            Level::Debug,
            &format!("Could not archive migrated data file: {cause}"),
        );
    }
    if let Err(cause) = fs::rename(&token_path, with_bak(&token_path)) {
        log(
            ctx,
            Level::Debug,
            &format!("Could not archive migrated token file: {cause}"),
        );
    }
    Ok(true)
}

pub fn scrub_legacy_tokens(ctx: &StoreContext, accounts: &[Option<String>]) -> Result<bool> {
    let Some(legacy_path) = ctx.config.legacy_database_path.as_deref() else {
        return Ok(true);
    };
    if accounts.is_empty() || !legacy_path.exists() {
        return Ok(true);
    }
    let scrubbed = Connection::open_with_flags(
        legacy_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .and_then(|legacy| {
        legacy.pragma_update(None, "secure_delete", true)?;
        if !has_columns(&legacy, "lichess_tokens", &[])? {
            return Ok(());
        }
        for account in accounts {
            legacy.execute("DELETE FROM lichess_tokens WHERE username IS ?", [account])?;
        }
        Ok(())
    });
    if let Err(cause) = scrubbed {
        log(
            ctx,
            Level::Warn,
            &format!("The earlier database's Lichess logins could not be removed: {cause}"),
        );
        return Ok(false);
    }
    Ok(true)
}

pub const LEGACY_LOGIN_ATTEMPTS: i64 = 3;

#[derive(Default)]
pub struct LegacyLogins {
    pub due: Vec<PlainToken>,
    pub done: Vec<Option<String>>,
}

const NO_ACCOUNT: &str = "";

fn recorded(account: Option<&str>) -> &str {
    account.unwrap_or(NO_ACCOUNT)
}

fn account_of(username: String) -> Option<String> {
    (username != NO_ACCOUNT).then_some(username)
}

pub fn due_legacy_logins(ctx: &StoreContext) -> Result<LegacyLogins> {
    let db = ctx.db;
    let waiting: Vec<(String, i64, bool)> = {
        let mut statement = db
            .prepare("SELECT username, attempts, scrub FROM legacy_logins")
            .sql()?;
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .sql()?
            .collect::<rusqlite::Result<_>>()
            .sql()?
    };
    if waiting.is_empty() {
        return Ok(LegacyLogins::default());
    }
    let legacy = match ctx
        .config
        .legacy_database_path
        .as_deref()
        .filter(|path| path.exists())
    {
        None => None,
        Some(path) => match Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) {
            Ok(legacy) => Some(legacy),
            Err(cause) => {
                log(
                    ctx,
                    Level::Warn,
                    &format!("The earlier database's logins cannot be read yet: {cause}"),
                );
                return Ok(LegacyLogins::default());
            }
        },
    };
    let mut logins = LegacyLogins::default();
    transaction(db, || {
        for (username, attempts, scrub) in &waiting {
            if *scrub {
                logins.done.push(account_of(username.clone()));
                continue;
            }
            let token = match legacy_token(legacy.as_ref(), username) {
                Ok(token) => token,
                Err(cause) => {
                    log(
                        ctx,
                        Level::Warn,
                        &format!("The earlier database's logins cannot be read yet: {cause}"),
                    );
                    continue;
                }
            };
            let Some((account, token)) = token else {
                db.execute("DELETE FROM legacy_logins WHERE username = ?", [username])
                    .sql()?;
                continue;
            };
            let unsealed: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM accounts WHERE username = ?1 COLLATE NOCASE)
                     AND NOT EXISTS(SELECT 1 FROM tokens WHERE username = ?1 COLLATE NOCASE)",
                    [username],
                    |row| row.get(0),
                )
                .sql()?;
            if account.is_some() && unsealed && *attempts < LEGACY_LOGIN_ATTEMPTS {
                db.execute(
                    "UPDATE legacy_logins SET attempts = attempts + 1 WHERE username = ?",
                    [username],
                )
                .sql()?;
                logins.due.push(PlainToken { account, token });
                continue;
            }
            db.execute(
                "UPDATE legacy_logins SET scrub = 1 WHERE username = ?",
                [username],
            )
            .sql()?;
            logins.done.push(account);
        }
        Ok(())
    })?;
    Ok(logins)
}

fn legacy_token(
    legacy: Option<&Connection>,
    username: &str,
) -> rusqlite::Result<Option<(Option<String>, String)>> {
    let Some(legacy) = legacy else {
        return Ok(None);
    };
    if !has_columns(legacy, "lichess_tokens", &["username", "token"])? {
        return Ok(None);
    }
    legacy
        .query_row(
            "SELECT username, token FROM lichess_tokens
             WHERE (username IS ?1 OR (?1 IS NOT NULL AND username = ?1 COLLATE NOCASE))
               AND token IS NOT NULL LIMIT 1",
            [account_of(username.to_string())],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
}

pub trait LoginSealer: Sync {
    fn available(&self) -> impl Future<Output = Result<bool>> + Send;
    fn seal(&self, token: &str) -> impl Future<Output = Result<String>> + Send;
}

impl LoginSealer for kchess_core_base::capabilities::Capabilities {
    async fn available(&self) -> Result<bool> {
        self.secrets_available().await
    }

    async fn seal(&self, token: &str) -> Result<String> {
        self.encrypt(token).await
    }
}

pub async fn seal_legacy_logins(database: &Arc<Database>, sealer: &impl LoginSealer) -> Result<()> {
    let logins = database.write_async(due_legacy_logins).await?;
    let mut done = logins.done;
    if !logins.due.is_empty() && sealer.available().await? {
        for entry in logins.due {
            let Some(account) = entry.account else {
                continue;
            };
            let restored = match sealer.seal(&entry.token).await {
                Ok(sealed) => {
                    let owner = account.clone();
                    database
                        .write_async(move |ctx| restore_legacy_login(ctx.db, &owner, &sealed))
                        .await
                }
                Err(cause) => Err(cause),
            };
            match restored {
                Ok(()) => done.push(Some(account)),
                Err(cause) => database.host().log(
                    Level::Warn,
                    "store",
                    &format!(
                        "Legacy login of {account} not sealed yet: {}",
                        cause.message
                    ),
                ),
            }
        }
    }
    if done.is_empty() {
        return Ok(());
    }
    let scrubbed = done.clone();
    if database
        .read_async(move |ctx| scrub_legacy_tokens(ctx, &scrubbed))
        .await?
    {
        database
            .write_async(move |ctx| forget_legacy_logins(ctx.db, &done))
            .await?;
    }
    Ok(())
}

pub fn forget_legacy_logins(db: &Connection, accounts: &[Option<String>]) -> Result<()> {
    transaction(db, || {
        for account in accounts {
            db.execute(
                "DELETE FROM legacy_logins WHERE username = ? COLLATE NOCASE",
                [recorded(account.as_deref())],
            )
            .sql()?;
        }
        Ok(())
    })
}

pub fn restore_legacy_login(db: &Connection, username: &str, encrypted: &str) -> Result<()> {
    transaction(db, || {
        db.execute(
            "INSERT OR REPLACE INTO tokens (username, encrypted) VALUES (?, ?)",
            rusqlite::params![username, encrypted],
        )
        .sql()?;
        db.execute(
            "UPDATE accounts SET connected = (SELECT connect FROM legacy_logins
               WHERE username = ?1 COLLATE NOCASE)
             WHERE username = ?1 COLLATE NOCASE
               AND EXISTS(SELECT 1 FROM legacy_logins WHERE username = ?1 COLLATE NOCASE)",
            [username],
        )
        .sql()?;
        db.execute(
            "UPDATE legacy_logins SET scrub = 1 WHERE username = ? COLLATE NOCASE",
            [username],
        )
        .sql()?;
        Ok(())
    })
}

fn with_bak(path: &Path) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".bak");
    name.into()
}

fn has_columns(db: &Connection, table: &str, columns: &[&str]) -> rusqlite::Result<bool> {
    let mut statement = db.prepare("SELECT name FROM pragma_table_info(?1)")?;
    let found = statement
        .query_map([table], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(!found.is_empty()
        && columns
            .iter()
            .all(|column| found.iter().any(|name| name.eq_ignore_ascii_case(column))))
}

fn from_legacy(ctx: &StoreContext, into: Target) {
    let Some(legacy_path) = ctx
        .config
        .legacy_database_path
        .as_deref()
        .filter(|path| path.exists())
    else {
        if into == Target::Used {
            set_deferred(ctx.db, false).log_failure(ctx);
        }
        return;
    };
    let legacy = match Connection::open_with_flags(
        legacy_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(legacy) => legacy,
        Err(cause) => {
            log(
                ctx,
                Level::Debug,
                &format!(
                    "No legacy database to migrate: {} {cause}",
                    legacy_path.display()
                ),
            );
            set_deferred(ctx.db, true).log_failure(ctx);
            return;
        }
    };
    let Some(LegacyRows {
        settings: setting_rows,
        accounts: account_rows,
        games: game_rows,
        tokens: token_rows,
    }) = read_legacy_rows(ctx, &legacy)
    else {
        log(
            ctx,
            Level::Warn,
            "The earlier database could not be read; its import is retried on the next start.",
        );
        set_deferred(ctx.db, true).log_failure(ctx);
        return;
    };

    let settings = legacy_settings(&setting_rows);

    let games: Vec<ImportGame> = game_rows
        .iter()
        .map(|row| ImportGame::new(legacy_game(row)))
        .collect();
    let logins: Vec<Option<String>> = token_rows
        .iter()
        .filter(|row| !matches!(row[1], SqlValue::Null))
        .map(|row| match &row[0] {
            SqlValue::Null => None,
            name => Some(js::to_string(Some(&sql_json(name.clone())))),
        })
        .collect();

    let used = into == Target::Used;
    let imported = transaction(ctx.db, || {
        let chosen = used
            && ctx
                .db
                .query_row("SELECT EXISTS(SELECT 1 FROM settings)", [], |row| {
                    row.get::<_, bool>(0)
                })
                .sql()?;
        if !chosen {
            save_settings(ctx.db, &settings)?;
        }
        insert_legacy_accounts(ctx.db, &account_rows, used)?;
        let mut rows = GameRows::new(ctx.db)?;
        for game in &games {
            if used && stored_game(ctx.db, game)? {
                continue;
            }
            insert_game(&mut rows, ctx.db, game)?;
        }
        if used {
            for account in games
                .iter()
                .filter_map(|game| game.view.account.0.as_deref())
            {
                super::games::trim_games(ctx.db, account)?;
            }
        }
        record_legacy_logins(ctx.db, &logins, used)?;
        set_deferred(ctx.db, false)
    });
    if let Err(cause) = imported {
        log(
            ctx,
            Level::Warn,
            &format!("Legacy migration failed: {cause}"),
        );
        set_deferred(ctx.db, true).log_failure(ctx);
    }
}

struct LegacyRows {
    settings: Vec<Vec<SqlValue>>,
    accounts: Vec<Vec<SqlValue>>,
    games: Vec<Vec<SqlValue>>,
    tokens: Vec<Vec<SqlValue>>,
}

fn read_legacy_rows(ctx: &StoreContext, legacy: &Connection) -> Option<LegacyRows> {
    let unreadable = std::cell::Cell::new(false);
    let rows = |table: &str, columns: &[&str], rest: &str| -> Vec<Vec<SqlValue>> {
        if unreadable.get() {
            return Vec::new();
        }
        let width = columns.len();
        let read = || -> rusqlite::Result<Vec<Vec<SqlValue>>> {
            if !has_columns(legacy, table, columns)? {
                log(
                    ctx,
                    Level::Debug,
                    &format!("The earlier database has no {table} to import."),
                );
                return Ok(Vec::new());
            }
            let sql = format!("SELECT {} FROM {table}{rest}", columns.join(", "));
            let mut statement = legacy.prepare(&sql)?;
            let mut out = Vec::new();
            let mut cursor = statement.query([])?;
            while let Some(row) = cursor.next()? {
                out.push(
                    (0..width)
                        .map(|index| row.get::<_, SqlValue>(index))
                        .collect::<rusqlite::Result<Vec<_>>>()?,
                );
            }
            Ok(out)
        };
        match read() {
            Ok(found) => found,
            Err(cause) => {
                unreadable.set(true);
                log(
                    ctx,
                    Level::Debug,
                    &format!("The earlier database's {table} are unavailable: {cause}"),
                );
                Vec::new()
            }
        }
    };
    let setting_rows = rows("app_settings", &["key", "value"], "");
    let account_rows = rows(
        "lichess_accounts",
        &["username", "auth_kind", "last_synced_at"],
        "",
    );
    let game_rows = rows(
        "lichess_games",
        &[
            "game_id",
            "account_username",
            "played_at",
            "rated",
            "speed",
            "perf",
            "status",
            "winner",
            "color",
            "opponent_name",
            "opponent_rating",
            "player_rating",
            "rating_diff",
            "opening_name",
            "moves",
        ],
        " ORDER BY played_at DESC LIMIT 5000",
    );
    let token_rows = rows("lichess_tokens", &["username", "token"], "");
    if unreadable.get() {
        return None;
    }
    Some(LegacyRows {
        settings: setting_rows,
        accounts: account_rows,
        games: game_rows,
        tokens: token_rows,
    })
}

fn legacy_settings(rows: &[Vec<SqlValue>]) -> Settings {
    let get = |key: &str| -> SqlValue {
        rows.iter()
            .find(|row| matches!(&row[0], SqlValue::Text(name) if name == key))
            .map(|row| row[1].clone())
            .unwrap_or(SqlValue::Null)
    };
    let or_default = |value: SqlValue, fallback: Value| match value {
        SqlValue::Null => fallback,
        other => sql_json(other),
    };
    let text = |value: SqlValue| match value {
        SqlValue::Null => String::new(),
        other => js::to_string(Some(&sql_json(other))),
    };
    let appearance = text(get("app.appearance_mode"));
    let theme_preset = text(get("board.theme_preset"));
    let sound_enabled = text(get("sound.enabled")) != "false";
    let volume = js::to_number(Some(&or_default(get("sound.volume"), json!(70))));
    let custom = text(get("engine.custom_path"));
    let managed = text(get("engine.managed_path"));
    let engine_path = if !custom.is_empty() {
        custom
    } else if !managed.is_empty() {
        managed
    } else {
        String::new()
    };
    let mut stored = Map::new();
    stored.insert(
        "appearance".into(),
        json!(if appearance == "light" || appearance == "dark" {
            appearance
        } else {
            "system".into()
        }),
    );
    stored.insert(
        "boardTheme".into(),
        json!(if theme_preset == "chess.com" {
            "green"
        } else {
            "brown"
        }),
    );
    stored.insert("soundEnabled".into(), json!(sound_enabled));
    let volume = volume / 100.0;
    stored.insert(
        "soundVolume".into(),
        number_json(if volume.is_nan() {
            volume
        } else {
            volume.min(1.0)
        }),
    );
    stored.insert("enginePath".into(), json!(engine_path));
    backup_settings(&stored)
}

fn insert_legacy_accounts(
    db: &Connection,
    account_rows: &[Vec<SqlValue>],
    used: bool,
) -> Result<()> {
    let account_sql = if used {
        "INSERT OR IGNORE INTO accounts (username, connected, lastSyncedAt) VALUES (?, ?, ?)"
    } else {
        "INSERT OR REPLACE INTO accounts (username, connected, lastSyncedAt) VALUES (?, ?, ?)"
    };
    for row in account_rows {
        if !matches!(&row[0], SqlValue::Text(name) if !name.trim().is_empty()) {
            continue;
        }
        if used
            && db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM accounts WHERE username = ? COLLATE NOCASE)",
                    [&row[0]],
                    |found| found.get::<_, bool>(0),
                )
                .sql()?
        {
            continue;
        }
        let auth_oauth = matches!(&row[1], SqlValue::Text(kind) if kind == "oauth");
        db.execute(
            account_sql,
            params_from_iter([
                row[0].clone(),
                SqlValue::Integer(i64::from(auth_oauth)),
                SqlValue::Null,
            ]),
        )
        .sql()?;
    }
    Ok(())
}

fn record_legacy_logins(db: &Connection, logins: &[Option<String>], used: bool) -> Result<()> {
    for account in logins {
        match account {
            Some(name) if used && has_login(db, name)? => {
                db.execute(
                    "INSERT OR REPLACE INTO legacy_logins (username, connect, attempts, scrub)
                         VALUES (?, 0, 0, 1)",
                    [name],
                )
                .sql()?;
            }
            Some(name) => {
                db.execute(
                    "INSERT OR REPLACE INTO legacy_logins (username, connect, attempts, scrub)
                         VALUES (?1, COALESCE((SELECT connected FROM accounts
                           WHERE username = ?1 COLLATE NOCASE), 0), 0, 0)",
                    [name],
                )
                .sql()?;
                db.execute(
                    "UPDATE accounts SET connected = 0 WHERE username = ? COLLATE NOCASE",
                    [name],
                )
                .sql()?;
            }
            None => {
                db.execute(
                    "INSERT OR REPLACE INTO legacy_logins (username, connect, attempts, scrub)
                         VALUES (?, 0, 0, 1)",
                    [NO_ACCOUNT],
                )
                .sql()?;
            }
        }
    }
    Ok(())
}

fn stored_game(db: &Connection, game: &ImportGame) -> Result<bool> {
    let account = game
        .view
        .account
        .0
        .clone()
        .map_or(SqlValue::Null, SqlValue::Text);
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM games WHERE account = ? COLLATE NOCASE AND id = ?)",
        params_from_iter([account, to_sql(game.view.id.as_ref())?]),
        |row| row.get(0),
    )
    .sql()
}

fn has_login(db: &Connection, account: &str) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM tokens WHERE username = ? COLLATE NOCASE)",
        [account],
        |row| row.get(0),
    )
    .sql()
}

trait LogFailure {
    fn log_failure(self, ctx: &StoreContext);
}

impl LogFailure for Result<()> {
    fn log_failure(self, ctx: &StoreContext) {
        if let Err(cause) = self {
            log(
                ctx,
                Level::Warn,
                &format!("The earlier database's import could not be recorded: {cause}"),
            );
        }
    }
}

fn legacy_game(row: &[SqlValue]) -> Value {
    let value = |index: usize| sql_json(row[index].clone());
    let optional_number = |index: usize| match &row[index] {
        SqlValue::Null => Value::Null,
        other => number_json(js::to_number(Some(&sql_json(other.clone())))),
    };
    let optional_text = |index: usize| match &row[index] {
        SqlValue::Null => Value::Null,
        other => json!(js::to_string(Some(&sql_json(other.clone())))),
    };
    let text = |index: usize| json!(js::to_string(Some(&value(index))));
    let raw = |index: usize| match &row[index] {
        SqlValue::Null => Value::Null,
        other => sql_json(other.clone()),
    };
    json!({
        "id": text(0),
        "account": text(1),
        "createdAt": number_json(js::to_number(Some(&value(2)))),
        "lastMoveAt": number_json(js::to_number(Some(&value(2)))),
        "rated": json!(!js::falsy(Some(&value(3)))),
        "speed": text(4),
        "perf": text(5),
        "status": text(6),
        "winner": raw(7),
        "color": raw(8),
        "opponent": text(9),
        "opponentRating": optional_number(10),
        "playerRating": optional_number(11),
        "ratingDiff": optional_number(12),
        "opening": optional_text(13),
        "moves": text(14),
    })
}

fn insert_game(rows: &mut GameRows<'_>, db: &Connection, game: &ImportGame) -> Result<()> {
    if game.in_progress() {
        if let Some(account) = &game.view.account.0 {
            keep_pending(db, account, game.view.id.as_ref().unwrap_or(&Value::Null))?;
        }
        return Ok(());
    }
    if importable(&game.saved) {
        rows.write(&game.saved, None)?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code, reason = "each field is read only to check its shape")]
struct Importable {
    id: String,
    account: String,
    speed: String,
    perf: String,
    status: String,
    opponent: String,
    moves: String,
    #[serde(default)]
    opening: Option<String>,
    #[serde(default)]
    pgn: Option<String>,
    created_at: Whole,
    last_move_at: Whole,
    #[serde(default)]
    opponent_rating: Option<Whole>,
    #[serde(default)]
    player_rating: Option<Whole>,
    #[serde(default)]
    rating_diff: Option<Whole>,
    rated: bool,
    color: Side,
    #[serde(default)]
    winner: Option<Side>,
}

struct Whole;

impl<'de> Deserialize<'de> for Whole {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let number = f64::deserialize(deserializer)?;
        if number.is_finite() && number.fract() == 0.0 {
            Ok(Whole)
        } else {
            Err(serde::de::Error::custom("not a whole number"))
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Side {
    White,
    Black,
}

fn importable(game: &Value) -> bool {
    object::<Importable>(game).is_some()
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct OlderBoard {
    board_theme: Option<IgnoredAny>,
    board_preset: Loose<String>,
}

pub fn backup_settings(stored: &Map<String, Value>) -> Settings {
    let mut stored = stored.clone();
    let older = OlderBoard::deserialize(&stored).unwrap_or_default();
    if older.board_theme.is_none() && older.board_preset.0.as_deref() == Some("chess.com") {
        stored.insert("boardTheme".into(), json!("green"));
    }
    settings_from_stored(&stored)
}

fn number_json(number: f64) -> Value {
    serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number)
}
