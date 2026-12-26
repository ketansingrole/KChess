use rusqlite::{Connection, OptionalExtension, params, types::Value as Sql};
use serde::Deserialize;
use serde_json::Value;

use super::decode::object;
use super::library::js_json;
use super::sql::Sql as _;
use kchess_contracts::error::Result;
use kchess_domain::js::utf16_len;

const MAX_READ_LENGTH: usize = 512_000;
const MAX_ENTRIES: i64 = 256;

pub fn read(db: &Connection, key: &str) -> Result<Option<String>> {
    let data: Option<String> = db
        .query_row(
            "SELECT data FROM position_lookups WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .sql()?;
    Ok(data.filter(|data| utf16_len(data) <= MAX_READ_LENGTH))
}

pub fn explorer_account(db: &Connection) -> Result<Option<String>> {
    db.query_row(
        "SELECT username FROM accounts WHERE connected = 1 ORDER BY username LIMIT 1",
        [],
        |row| row.get(0),
    )
    .optional()
    .sql()
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Fetched {
    fetched_at: Option<Value>,
}

pub fn write(db: &Connection, key: &str, value: &Value) -> Result<()> {
    let fetched = object::<Fetched>(value).unwrap_or_default();
    let fetched_at = match super::sql::number(fetched.fetched_at.as_ref()) {
        Sql::Null => Sql::Integer(0),
        number => number,
    };
    db.execute(
        "INSERT OR REPLACE INTO position_lookups (key, data, fetchedAt) VALUES (?1, ?2, ?3)",
        params![key, js_json(value), fetched_at],
    )
    .sql()?;
    db.execute(
        "DELETE FROM position_lookups WHERE key NOT IN (SELECT key FROM position_lookups ORDER BY fetchedAt DESC LIMIT ?1)",
        params![MAX_ENTRIES],
    )
    .sql()?;
    Ok(())
}
