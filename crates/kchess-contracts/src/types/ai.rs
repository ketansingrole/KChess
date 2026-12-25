use super::*;

wire_enum!(#[doc = "How hard the model thinks; `auto` leaves it to the model."] #[derive(Default)] AiEffort, AI_EFFORTS refused crate::said::CHECK_INVALID_EFFORT {
    #[default]
    Auto = "auto",
    Low = "low",
    Medium = "medium",
    High = "high",
});

union!(#[doc = "Why an AI request came to nothing; each asks something different of the person: `connect`, sign in again (the token was refused for good); `limit`, the allowance ran out; `ineligible`, this plan, workspace or region cannot use it; `unsupported`, the model refuses the effort; `unavailable`, temporary (the credentials stay); `unverified`, the answer named something outside the facts, twice."] AiProblem {
    Connect = "connect",
    Limit = "limit",
    Ineligible = "ineligible",
    Unsupported = "unsupported",
    Unavailable = "unavailable",
    Unverified = "unverified",
});

union!(#[doc = "What an explanation is about: a played move, a hint, a puzzle's solution or a wrong puzzle move."] AiKind {
    Move = "move",
    Nudge = "nudge",
    Solution = "solution",
    Wrong = "wrong",
});

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AiConnection {
    pub connected: bool,
    pub registered: bool,
    pub email: Option<String>,
    pub model: Option<String>,
    pub effort: AiEffort,
    pub effort_refused: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
pub struct AiModel {
    pub slug: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(untagged)]
pub enum AiModelList {
    Listed { models: Vec<AiModel> },
    Refused { problem: AiProblem },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AiRequest")]
pub struct AiRequestFields {
    pub kind: AiKind,
    pub fen: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub played: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub best: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refutation: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mate_before: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mate_after: Option<f64>,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct AiRequest(pub(crate) AiRequestFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(untagged)]
pub enum AiExplanation {
    Told { text: String },
    Refused { problem: AiProblem },
}
