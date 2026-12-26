use super::*;

union!(#[doc = "Where a spoken phrase was said."] VoiceSource {
    Computer = "computer",
    Coordinates = "coordinates",
    SquareColor = "squareColor",
    KnightPath = "knightPath",
    Analysis = "analysis",
    Editor = "editor",
    Local = "local",
    Puzzles = "puzzles",
    Endgames = "endgames",
    Repertoire = "repertoire",
    Guess = "guess",
});

union!(#[doc = "What became of a spoken phrase. Moves: `played` at once, `pending` a choice that then was"] #[doc = "`confirmed` (by voice), `picked` (clicked), `cancelled`, `replaced` by another phrase or"] #[doc = "`abandoned` (the position moved on). `invalid` matched no legal move, `unclear` was too uncertain"] #[doc = "to use, `command` was “confirm”/“cancel”. Coordinates and square colours: `correct` or `wrong`;"] #[doc = "knight paths: `played` for a jump, `invalid` for a square the knight cannot reach."] VoiceOutcome {
    Played = "played",
    Pending = "pending",
    Confirmed = "confirmed",
    Picked = "picked",
    Cancelled = "cancelled",
    Replaced = "replaced",
    Abandoned = "abandoned",
    Invalid = "invalid",
    Unclear = "unclear",
    Command = "command",
    Correct = "correct",
    Wrong = "wrong",
});

union!(#[doc = "OS permission state of the microphone."] MicrophoneStatus {
    Granted = "granted",
    Denied = "denied",
    Restricted = "restricted",
    NotDetermined = "not-determined",
    Unknown = "unknown",
});

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", expecting = "an object")]
pub struct VoiceWord {
    pub word: String,
    #[serde(with = "js_number")]
    #[schemars(with = "f64")]
    pub conf: f64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VoiceAttemptInput")]
pub struct VoiceAttemptInputFields {
    pub source: VoiceSource,
    pub heard: String,
    pub confidence: f64,
    pub words: Vec<VoiceWord>,
    pub outcome: VoiceOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parsed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_of: Option<i64>,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct VoiceAttemptInput(pub(crate) VoiceAttemptInputFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VoiceAttempt {
    pub id: i64,
    pub at: i64,
    #[serde(flatten)]
    pub input: VoiceAttemptInput,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VoiceUpdate")]
pub struct VoiceUpdateFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<VoiceOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct VoiceUpdate(pub(crate) VoiceUpdateFields);
