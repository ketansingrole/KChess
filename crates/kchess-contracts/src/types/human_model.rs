use super::*;

pub use kchess_domain::games::human_model::HumanChance;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HumanModelStatus {
    pub installed: bool,
    pub bytes: u64,
    pub busy: bool,
}
