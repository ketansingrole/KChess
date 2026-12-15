use serde::{Deserialize, Serialize};

use kchess_domain::js;
use kchess_domain::misc::constants::MAX_MOVES;
use kchess_domain::misc::patterns;

use super::*;
use crate::types::{StudySyncRequest, StudySyncRequestFields};

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct StudyId(String);

impl TryFrom<Value> for StudyId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        if matches!(&value, Value::String(text) if text.is_empty()) {
            return Ok(StudyId(String::new()));
        }
        check::<LichessId>(value).map(|LichessId(id)| StudyId(id))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct ChapterName(String);

impl TryFrom<Value> for ChapterName {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, plain)?;
        let text = js::trim(&text);
        min_chars(text, 1, None, "")?;
        max_chars(text, 100, None, "")?;
        Ok(ChapterName(text.to_owned()))
    }
}

pub(crate) fn move_list_messages(keys: &[&str]) -> Msg {
    match keys {
        [] => Some(crate::said::CHECK_INVALID_MOVE_LIST),
        _ => Some(crate::said::CHECK_INVALID_MOVE),
    }
}

pub(crate) fn move_list(moves: &[String]) -> Result<(), Refusal> {
    for played in moves {
        uci(played)?;
    }
    max_items(
        moves,
        MAX_MOVES,
        Some(crate::said::CHECK_INVALID_MOVE_LIST),
        "",
    )
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct Moves(Vec<String>);

impl TryFrom<Value> for Moves {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let moves: Vec<String> = decode(value, move_list_messages)?;
        move_list(&moves)?;
        Ok(Moves(moves))
    }
}

const STUDY_SYNC: crate::said::Said = crate::said::CHECK_INVALID_STUDY_SYNCHRONIZATION;
const STUDY_TEXT: crate::said::Said = crate::said::CHECK_THE_STUDY_IS_EMPTY_OR_TOO_LARGE_TO;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object", rename_all = "camelCase")]
struct SentSync {
    account: Option<String>,
    study_id: Option<String>,
    baseline: Option<String>,
    pgn: Option<String>,
}

impl TryFrom<Value> for StudySyncRequest {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        if !is_object(&value) {
            return Err(STUDY_SYNC);
        }
        let sent: SentSync = decode(value, |keys| match keys {
            ["account"] => Some(USERNAME),
            ["studyId"] => Some(crate::said::CHECK_INVALID_ID),
            ["baseline" | "pgn"] => Some(STUDY_TEXT),
            _ => Some(STUDY_SYNC),
        })?;
        let account = sent.account.as_deref().ok_or(USERNAME)?;
        let account = js::trim(account);
        matches(account, patterns::username, Some(USERNAME), "", "")?;
        let study_id = sent.study_id.ok_or(crate::said::CHECK_INVALID_ID)?;
        matches(
            &study_id,
            patterns::lichess_id,
            Some(crate::said::CHECK_INVALID_ID),
            "",
            "",
        )?;
        let fits =
            |text: &Option<String>| text.as_deref().is_some_and(|t| js::utf16_len(t) <= 500_000);
        let usable = |text: &Option<String>| {
            fits(text) && text.as_deref().is_some_and(|t| !js::trim(t).is_empty())
        };
        ensure(
            fits(&sent.baseline) && usable(&sent.pgn),
            Some(STUDY_TEXT),
            "",
            String::new,
        )?;
        Ok(StudySyncRequest(StudySyncRequestFields {
            account: account.to_owned(),
            study_id,
            baseline: sent.baseline.unwrap_or_default(),
            pgn: sent.pgn.unwrap_or_default(),
        }))
    }
}

parsed!(StudyId, ChapterName, Moves, StudySyncRequest);

text!(StudyId, ChapterName);

value!(StudySyncRequest: StudySyncRequestFields);

list!(Moves);
