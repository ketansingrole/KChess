use super::*;

pub(super) fn lichess_username(name: &str) -> Result<String> {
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
