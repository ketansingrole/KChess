use serde::Deserialize;
use serde_json::{Value, json};

use super::StoreContext;
use super::decode::{into_object, object};
use super::documents::{read_document, read_document_text, write_document};
use kchess_contracts::error::Result;

const CONNECTION: &str = "ai:connection";
const EXPLANATIONS: &str = "ai:explanations";
const MAX_EXPLANATIONS: usize = 200;

pub fn connection(ctx: &StoreContext) -> Result<Option<String>> {
    read_document_text(ctx.db, CONNECTION)
}

pub fn save_connection(ctx: &StoreContext, connection: &Value) -> Result<()> {
    write_document(
        ctx.db,
        CONNECTION,
        connection,
        &kchess_contracts::said::THE_CHATGPT_CONNECTION_IS_TOO_LARGE,
    )
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Explanation {
    key: Value,
    text: Value,
}

fn key_of(entry: &Value) -> Value {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Keyed {
        key: Value,
    }
    object::<Keyed>(entry).unwrap_or_default().key
}

fn explanations(ctx: &StoreContext) -> Result<Vec<Value>> {
    Ok(match read_document(ctx.host, ctx.db, EXPLANATIONS)? {
        Some(Value::Array(list)) => list,
        _ => Vec::new(),
    })
}

pub fn explanation(ctx: &StoreContext, key: &str) -> Result<Value> {
    Ok(explanations(ctx)?
        .into_iter()
        .filter_map(into_object::<Explanation>)
        .find(|entry| entry.key == key)
        .map_or(Value::Null, |entry| entry.text))
}

pub fn save_explanation(ctx: &StoreContext, key: Value, text: Value) -> Result<()> {
    let mut list = explanations(ctx)?;
    list.retain(|entry| key_of(entry) != key);
    list.push(json!({ "key": key, "text": text }));
    let excess = list.len().saturating_sub(MAX_EXPLANATIONS);
    list.drain(..excess);
    write_document(
        ctx.db,
        EXPLANATIONS,
        &Value::Array(list),
        &kchess_contracts::said::EXPLANATIONS_ARE_TOO_LARGE,
    )
}
