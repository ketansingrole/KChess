use super::*;
use serde::de::{self, Visitor};

wire_enum!(#[doc = "Everything the runs table (local scores) records."] RunKind, RUN_KINDS refused crate::said::CHECK_INVALID_KIND_OF_RUN {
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

#[derive(Debug, Clone, PartialEq, schemars::JsonSchema)]
#[schemars(untagged)]
pub enum RunDetailValue {
    Flag(bool),
    Number(f64),
    Text(String),
}

impl<'de> Deserialize<'de> for RunDetailValue {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Scalar;
        impl Visitor<'_> for Scalar {
            type Value = RunDetailValue;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a string, number or boolean")
            }
            fn visit_bool<E: de::Error>(self, b: bool) -> Result<RunDetailValue, E> {
                Ok(RunDetailValue::Flag(b))
            }
            fn visit_i64<E: de::Error>(self, n: i64) -> Result<RunDetailValue, E> {
                Ok(RunDetailValue::Number(n as f64))
            }
            fn visit_u64<E: de::Error>(self, n: u64) -> Result<RunDetailValue, E> {
                Ok(RunDetailValue::Number(n as f64))
            }
            fn visit_f64<E: de::Error>(self, n: f64) -> Result<RunDetailValue, E> {
                Ok(RunDetailValue::Number(n))
            }
            fn visit_str<E: de::Error>(self, text: &str) -> Result<RunDetailValue, E> {
                Ok(RunDetailValue::Text(text.to_owned()))
            }
        }
        deserializer.deserialize_any(Scalar)
    }
}

impl Serialize for RunDetailValue {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            RunDetailValue::Flag(flag) => serializer.serialize_bool(*flag),
            RunDetailValue::Number(number) => js_number::serialize(number, serializer),
            RunDetailValue::Text(text) => serializer.serialize_str(text),
        }
    }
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
