use serde::{Deserialize, Serialize};

use super::data::data;
use crate::js;
use crate::misc::constants::EngineLevel;

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EngineLevelInfo {
    pub id: EngineLevel,
    pub label: String,
    pub elo: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uci_elo: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub random_move: Option<f64>,
    pub time: f64,
}

pub fn ladder() -> &'static [EngineLevelInfo] {
    &data().engine_ladder
}

pub fn default_levels() -> &'static [EngineLevel] {
    &data().default_engine_levels
}

pub fn info(level: EngineLevel) -> &'static EngineLevelInfo {
    ladder()
        .iter()
        .find(|entry| entry.id == level)
        .unwrap_or_else(|| panic!("the built-in engine ladder has no {}", level.as_str()))
}

pub fn label(level: EngineLevel) -> crate::said::Said {
    let entry = info(level);
    match entry.elo {
        Some(elo) => {
            crate::said::engine_level_rated(entry.label.as_str(), js::number_to_string(elo))
        }
        None => crate::said::engine_level_full_strength(entry.label.as_str()),
    }
}

pub fn normalize(levels: &[EngineLevel]) -> Vec<EngineLevel> {
    let kept: Vec<EngineLevel> = ladder()
        .iter()
        .filter(|entry| levels.contains(&entry.id))
        .map(|entry| entry.id)
        .collect();
    if kept.is_empty() {
        default_levels().to_vec()
    } else {
        kept
    }
}

pub fn nearest(levels: &[EngineLevel], rating: u32) -> Option<EngineLevel> {
    let rated = levels
        .iter()
        .filter_map(|level| Some((*level, info(*level).elo?)));
    rated
        .min_by(|(_, a), (_, b)| {
            let (a, b) = ((a - f64::from(rating)).abs(), (b - f64::from(rating)).abs());
            a.total_cmp(&b)
        })
        .map(|(level, _)| level)
        .or_else(|| levels.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ladder_has_every_level_once_weakest_first() {
        let ids: Vec<EngineLevel> = ladder().iter().map(|entry| entry.id).collect();
        assert_eq!(ids, EngineLevel::ALL);
    }
}
