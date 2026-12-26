use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;

use super::decode::{Loose, object};
use super::json_codec::js_json;
use super::sql::Sql as _;
use crate::host::{Host, Level};
use crate::time::now_ms;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::Study;
use kchess_domain::js::utf16_len;
use kchess_domain::misc::MAX_DOCUMENT;

pub(crate) fn read_document_text(db: &Connection, key: &str) -> Result<Option<String>> {
    db.query_row(
        "SELECT body FROM documents WHERE key = ?1",
        params![key],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .sql()
}

pub(crate) fn read_document(host: &dyn Host, db: &Connection, key: &str) -> Result<Option<Value>> {
    let Some(body) = read_document_text(db, key)? else {
        return Ok(None);
    };
    match serde_json::from_str(&body) {
        Ok(value) => Ok(Some(value)),
        Err(cause) => {
            host.log(
                Level::Warn,
                "library",
                &format!("Stored document is not valid JSON: key={key} {cause}"),
            );
            Ok(None)
        }
    }
}

pub(crate) fn write_document(
    db: &Connection,
    key: &str,
    value: &Value,
    too_large: &kchess_contracts::said::Said,
) -> Result<()> {
    let body = js_json(value);
    if utf16_len(&body) > MAX_DOCUMENT {
        return Err(CoreError::new(too_large.clone()));
    }
    let now = now_ms();
    db.execute(
        "INSERT INTO documents (key, body, updatedAt) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET body = excluded.body, updatedAt = excluded.updatedAt",
        params![key, body, now],
    )
    .sql()?;
    Ok(())
}

pub(crate) fn parse_text(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

pub(crate) fn decode_mistakes_text(text: &str) -> Option<Vec<kchess_domain::library::Drill>> {
    parse_text(text).and_then(|raw| kchess_domain::library::decode_mistakes(&raw))
}

pub(crate) fn decode_archived_game_text(text: &str) -> Option<kchess_domain::library::PlayedGame> {
    parse_text(text).and_then(|raw| kchess_domain::library::decode_archived_game(&raw))
}

pub(crate) const DAMAGED_DOCUMENT: kchess_contracts::said::Said =
    kchess_contracts::said::THIS_SAVED_DATA_IS_DAMAGED_OR_FROM;

pub(crate) fn version(raw: &Value) -> Option<f64> {
    #[derive(Deserialize)]
    struct Versioned {
        #[serde(default)]
        version: Loose<f64>,
    }
    object::<Versioned>(raw).and_then(|document| document.version.0)
}

pub(crate) fn item_count(raw: &Value) -> Option<usize> {
    #[derive(Deserialize)]
    struct Listing {
        items: Vec<IgnoredAny>,
    }
    object::<Listing>(raw).map(|document| document.items.len())
}

fn newer_version(raw: &Value, known: u64) -> bool {
    version(raw).is_some_and(|version| version > known as f64)
}

pub(crate) fn assert_replaceable(
    db: &Connection,
    key: &str,
    known_version: Option<u64>,
    readable: fn(&Value) -> bool,
) -> Result<()> {
    let Some(text) = read_document_text(db, key)? else {
        return Ok(());
    };
    let replaceable = parse_text(&text).is_some_and(|raw| {
        !known_version.is_some_and(|known| newer_version(&raw, known)) && readable(&raw)
    });
    if replaceable {
        Ok(())
    } else {
        Err(CoreError::new(DAMAGED_DOCUMENT))
    }
}

pub(crate) fn damaged_studies() -> CoreError {
    CoreError::new(DAMAGED_STUDIES).with_kind(kchess_contracts::ErrorKind::Damaged)
}

pub(crate) const DAMAGED_STUDIES: kchess_contracts::said::Said =
    kchess_contracts::said::THE_SAVED_STUDY_LIBRARY_IS_DAMAGED_ITS;

pub(crate) fn stored_studies(text: &str) -> Result<Vec<Study>> {
    if utf16_len(text) > MAX_DOCUMENT {
        return Err(damaged_studies());
    }
    let raw = parse_text(text).ok_or_else(damaged_studies)?;
    let decoded = kchess_domain::library::decode_studies(&raw).ok_or_else(damaged_studies)?;
    let raw_items = item_count(&raw).ok_or_else(damaged_studies)?;
    let mut ids = std::collections::HashSet::new();
    if decoded.len() != raw_items || decoded.iter().any(|study| !ids.insert(study.id.as_str())) {
        return Err(damaged_studies());
    }
    Ok(decoded)
}
