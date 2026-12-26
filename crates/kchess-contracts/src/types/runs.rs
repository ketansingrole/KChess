use super::*;

union!(#[doc = "Everything the runs table (local scores) records."] RunKind refused crate::said::CHECK_INVALID_KIND_OF_RUN {
    Storm = "storm",
    Streak = "streak",
    Rush = "rush",
    Coordinates = "coordinates",
    SquareColor = "squareColor",
    KnightPath = "knightPath",
    Visualise = "visualise",
    Endgame = "endgame",
    Lesson = "lesson",
});

impl From<kchess_domain::training::rush::RushMode> for RunKind {
    fn from(mode: kchess_domain::training::rush::RushMode) -> RunKind {
        use kchess_domain::training::rush::RushMode;
        match mode {
            RushMode::Storm => RunKind::Storm,
            RushMode::Streak => RunKind::Streak,
            RushMode::Rush => RunKind::Rush,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct RunCard {
    pub variant: String,
    pub card: kchess_domain::training::repetition::Card,
}

pub type RunDetail = Keyed<RunDetailValue>;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(untagged, expecting = "a string, number or boolean")]
pub enum RunDetailValue {
    Flag(bool),
    Number(
        #[serde(with = "js_number")]
        #[schemars(with = "f64")]
        f64,
    ),
    Text(String),
}

impl RunDetailValue {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            RunDetailValue::Number(number) => Some(*number),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            RunDetailValue::Text(text) => Some(text),
            _ => None,
        }
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RunInput")]
pub struct RunInputFields {
    pub kind: RunKind,
    pub variant: String,
    #[serde(with = "js_number")]
    #[schemars(with = "f64")]
    pub score: f64,
    pub detail: RunDetail,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct RunInput(pub(crate) RunInputFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunRecord {
    pub id: i64,
    pub kind: RunKind,
    pub variant: String,
    #[serde(with = "js_number")]
    #[schemars(with = "f64")]
    pub score: f64,
    pub detail: RunDetail,
    pub played_at: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunBest {
    #[serde(with = "js_number")]
    #[schemars(with = "f64")]
    pub score: f64,
    pub played_at: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunSummary {
    pub kind: RunKind,
    pub best: Keyed<RunBest>,
    pub recent: Vec<RunRecord>,
    pub total: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunSaved {
    pub summary: RunSummary,
    pub is_best: bool,
}

impl From<f64> for RunDetailValue {
    fn from(number: f64) -> RunDetailValue {
        RunDetailValue::Number(number)
    }
}

impl From<u32> for RunDetailValue {
    fn from(number: u32) -> RunDetailValue {
        RunDetailValue::Number(f64::from(number))
    }
}

impl From<usize> for RunDetailValue {
    fn from(number: usize) -> RunDetailValue {
        RunDetailValue::Number(number as f64)
    }
}

impl From<bool> for RunDetailValue {
    fn from(flag: bool) -> RunDetailValue {
        RunDetailValue::Flag(flag)
    }
}

impl From<&str> for RunDetailValue {
    fn from(text: &str) -> RunDetailValue {
        RunDetailValue::Text(text.to_string())
    }
}

impl From<String> for RunDetailValue {
    fn from(text: String) -> RunDetailValue {
        RunDetailValue::Text(text)
    }
}
