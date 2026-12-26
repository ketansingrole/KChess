use serde::{Deserialize, Serialize};

use super::StoreContext;
use super::documents::{read_document, write_document};
use kchess_contracts::error::{CoreError, Result};

const PROVIDER: &str = "lichess:engine-provider";

#[derive(Serialize, Deserialize, Default, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderState {
    pub sealed: Option<String>,
    pub serving: bool,
    pub engines: Vec<String>,
}

pub fn provider(ctx: &StoreContext) -> Result<ProviderState> {
    Ok(read_document(ctx.host, ctx.db, PROVIDER)?
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

pub fn save_provider(ctx: &StoreContext, state: &ProviderState) -> Result<()> {
    let value = serde_json::to_value(state).map_err(|_| {
        CoreError::new(kchess_contracts::said::THE_ENGINES_REGISTRATION_COULD_NOT_BE_SAVED)
    })?;
    write_document(
        ctx.db,
        PROVIDER,
        &value,
        &kchess_contracts::said::TOO_MANY_ENGINES_ARE_REGISTERED,
    )
}
