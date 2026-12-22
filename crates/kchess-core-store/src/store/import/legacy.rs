use super::*;

pub(super) fn from_legacy(ctx: &StoreContext, into: Target) {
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
                super::super::games::trim_games(ctx.db, account)?;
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

pub(super) struct LegacyRows {
    pub(super) settings: Vec<Vec<SqlValue>>,
    pub(super) accounts: Vec<Vec<SqlValue>>,
    pub(super) games: Vec<Vec<SqlValue>>,
    pub(super) tokens: Vec<Vec<SqlValue>>,
}

pub(super) fn read_legacy_rows(ctx: &StoreContext, legacy: &Connection) -> Option<LegacyRows> {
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

pub(super) fn legacy_settings(rows: &[Vec<SqlValue>]) -> Settings {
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

pub(super) fn insert_legacy_accounts(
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

pub(super) fn record_legacy_logins(
    db: &Connection,
    logins: &[Option<String>],
    used: bool,
) -> Result<()> {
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

pub(super) fn stored_game(db: &Connection, game: &ImportGame) -> Result<bool> {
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

pub(super) fn has_login(db: &Connection, account: &str) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM tokens WHERE username = ? COLLATE NOCASE)",
        [account],
        |row| row.get(0),
    )
    .sql()
}

pub(super) fn legacy_game(row: &[SqlValue]) -> Value {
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
