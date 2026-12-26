use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::constants::TournamentSystem;
use crate::decode::object;
use crate::js;
use crate::keyed::Keyed;
use crate::training::repetition::RepertoireMisses;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct JoinedTournament {
    pub system: TournamentSystem,
    pub id: String,
    pub account: String,
    pub name: String,
    #[serde(with = "js::number")]
    #[schemars(with = "f64")]
    pub until: f64,
}

impl JoinedTournament {
    pub fn joined_by(&self, account: &str) -> bool {
        self.account.eq_ignore_ascii_case(account)
    }
}

const JOINED_MAX: usize = 100;
const JOINED_ID_MAX: usize = 20;
const JOINED_ACCOUNT_MAX: usize = 40;
const JOINED_NAME_MAX: usize = 200;

#[derive(Deserialize)]
struct StoredJoined {
    system: String,
    id: String,
    account: String,
    name: String,
    until: f64,
}

pub fn decode_joined_tournaments(raw: &Value) -> Vec<JoinedTournament> {
    let Value::Array(entries) = raw else {
        return Vec::new();
    };
    entries
        .iter()
        .take(JOINED_MAX)
        .filter_map(|entry| {
            let entry: StoredJoined = object(entry)?;
            let fits = js::utf16_len(&entry.id) <= JOINED_ID_MAX
                && js::utf16_len(&entry.account) <= JOINED_ACCOUNT_MAX
                && js::utf16_len(&entry.name) <= JOINED_NAME_MAX;
            fits.then_some(())?;
            Some(JoinedTournament {
                system: TournamentSystem::from_key(&entry.system)?,
                id: entry.id,
                account: entry.account,
                name: entry.name,
                until: entry.until,
            })
        })
        .collect()
}

const MISSED_REPERTOIRES_MAX: usize = 200;
const MISSED_POSITIONS_MAX: usize = 2000;
const REPERTOIRE_KEY_MAX: usize = 200;
const MISSED_FEN_MAX: usize = 100;

pub fn decode_repertoire_misses(raw: &Value) -> RepertoireMisses {
    let Value::Object(repertoires) = raw else {
        return Keyed::default();
    };
    let missed = repertoires
        .iter()
        .take(MISSED_REPERTOIRES_MAX)
        .filter(|(key, _)| js::utf16_len(key) <= REPERTOIRE_KEY_MAX)
        .filter_map(|(key, positions)| Some((key.clone(), Keyed(missed_counts(positions)?))))
        .collect();
    Keyed(in_key_order(missed))
}

fn missed_counts(positions: &Value) -> Option<Vec<(String, serde_json::Number)>> {
    let entries: Vec<(String, &Value)> = match positions {
        Value::Object(fields) => fields.iter().map(|(fen, n)| (fen.clone(), n)).collect(),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, n)| (index.to_string(), n))
            .collect(),
        _ => return None,
    };
    let counts = entries
        .into_iter()
        .take(MISSED_POSITIONS_MAX)
        .filter(|(fen, _)| js::utf16_len(fen) <= MISSED_FEN_MAX)
        .filter_map(|(fen, count)| {
            let count = count.as_f64().filter(|n| n.fract() == 0.0 && *n > 0.0)?;
            match js::number_to_json(count) {
                Value::Number(count) => Some((fen, count)),
                _ => None,
            }
        })
        .collect();
    Some(in_key_order(counts))
}

fn in_key_order<V>(fields: Vec<(String, V)>) -> Vec<(String, V)> {
    let (mut numbered, named): (Vec<_>, Vec<_>) = fields
        .into_iter()
        .partition(|(k, _)| js::array_index(k).is_some());
    numbered.sort_by_key(|(k, _)| js::array_index(k));
    numbered.into_iter().chain(named).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn misses(raw: Value) -> Value {
        serde_json::to_value(decode_repertoire_misses(&raw)).unwrap()
    }

    #[test]
    fn repertoire_misses_keep_whole_positive_counts() {
        assert_eq!(
            misses(json!({ "study:white": { "fen-a": 2, "fen-b": 0.5, "fen-c": null } })),
            json!({ "study:white": { "fen-a": 2 } })
        );
    }

    #[test]
    fn a_list_of_misses_is_read_by_its_indices() {
        assert_eq!(
            misses(json!({ "study:white": [2, 0, 3] })),
            json!({ "study:white": { "0": 2, "2": 3 } })
        );
    }

    #[test]
    fn repertoire_keys_are_bounded_and_need_a_table() {
        let kept = misses(json!({
            "k".repeat(200): { "fen": 1 },
            "k".repeat(201): { "fen": 1 },
            "string": "not a table",
            "null": null,
        }));
        let keys: Vec<&String> = kept.as_object().unwrap().keys().collect();
        assert_eq!(keys, [&"k".repeat(200)]);
    }

    #[test]
    fn joined_tournaments_keep_complete_entries() {
        let joined = decode_joined_tournaments(&json!([
            { "system": "arena", "id": "abc", "account": "alice", "name": "Arena", "until": 5 },
            { "system": "team", "id": "abc", "account": "alice", "name": "Arena", "until": 5 },
            { "system": "swiss", "id": "x".repeat(21), "account": "bob", "name": "S", "until": 1 },
            { "system": "swiss", "id": "s", "account": "bob", "name": "S", "until": "soon" },
            null,
        ]));
        assert_eq!(
            serde_json::to_value(joined).unwrap(),
            json!([{ "system": "arena", "id": "abc", "account": "alice", "name": "Arena",
                     "until": 5 }])
        );
        assert!(decode_joined_tournaments(&json!({ "0": {} })).is_empty());
    }
}
