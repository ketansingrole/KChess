use serde::{Deserialize, Serialize};

use crate::named::Named;
use crate::variant::Variant;

crate::union!(#[doc = "Severity of a move mistake in review."] Judgment {
    Inaccuracy = "inaccuracy",
    Mistake = "mistake",
    Blunder = "blunder",
});
crate::union!(#[doc = "Where a game review came from."] ReviewSource { Lichess = "lichess", Local = "local" });

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewEval {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cp: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mate: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pv: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tablebase: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewAccuracy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub white: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub black: Option<serde_json::Number>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StoredReview {
    pub key: String,
    pub fen: String,
    pub moves: Vec<String>,
    pub source: ReviewSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    pub evals: Vec<Option<ReviewEval>>,
    pub depth: u32,
    pub complete: bool,
    pub updated_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judgments: Option<Vec<Option<Judgment>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accuracy: Option<ReviewAccuracy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<Named<Variant>>,
    #[serde(flatten)]
    pub rest: Unread,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct Unread(serde_json::Map<String, serde_json::Value>);

impl Unread {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSide {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accuracy: Option<serde_json::Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acpl: Option<serde_json::Number>,
    pub inaccuracy: u32,
    pub mistake: u32,
    pub blunder: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSummary {
    pub key: String,
    pub source: ReviewSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    pub complete: bool,
    pub white: ReviewSide,
    pub black: ReviewSide,
}

pub fn review_key<S: AsRef<str>>(fen: &str, moves: &[S], variant: Option<Variant>) -> String {
    let moves: Vec<&str> = moves.iter().map(AsRef::as_ref).collect();
    match variant {
        Some(variant) if !variant.standard_rules() => {
            cyrb53(&format!("{}|{fen}", variant.as_str()), &moves.join(" "))
        }
        _ => cyrb53(fen, &moves.join(" ")),
    }
}

fn cyrb53(fen: &str, moves: &str) -> String {
    let text = format!("{fen}|{moves}");
    let mut h1 = 0xdeadbeefu32 as i32;
    let mut h2 = 0x41c6ce57u32 as i32;
    for unit in text.encode_utf16() {
        let code = i32::from(unit);
        h1 = (h1 ^ code).wrapping_mul(2_654_435_761u32 as i32);
        h2 = (h2 ^ code).wrapping_mul(1_597_334_677u32 as i32);
    }
    h1 = (h1 ^ zero_fill_shr(h1, 16)).wrapping_mul(2_246_822_507u32 as i32)
        ^ (h2 ^ zero_fill_shr(h2, 13)).wrapping_mul(3_266_489_909u32 as i32);
    h2 = (h2 ^ zero_fill_shr(h2, 16)).wrapping_mul(2_246_822_507u32 as i32)
        ^ (h1 ^ zero_fill_shr(h1, 13)).wrapping_mul(3_266_489_909u32 as i32);
    format!("{:08x}{:08x}", h2 as u32, h1 as u32)
}

fn zero_fill_shr(x: i32, n: u32) -> i32 {
    ((x as u32) >> n) as i32
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Score {
    Cp(f64),
    Mate(f64),
}

pub fn end_eval(end: &str, turn: &str) -> Score {
    match end {
        "won" => Score::Mate(if turn == "white" { 1.0 } else { -1.0 }),
        "checkmate" => Score::Mate(0.0),
        _ => Score::Cp(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_review_keeps_its_variant_key() {
        let stored = |variant: Option<&str>| {
            let mut review = json!({
                "key": "k", "fen": "8/8/8/8/8/8/8/K6k w - - 0 1", "moves": [], "source": "local",
                "evals": [null], "depth": 18, "complete": false, "updatedAt": 1,
            });
            if let Some(variant) = variant {
                review["variant"] = json!(variant);
            }
            let read: StoredReview = serde_json::from_value(review.clone()).unwrap();
            assert_eq!(serde_json::to_value(&read).unwrap(), review);
            read.variant
        };
        for variant in Variant::ALL {
            let read = stored(Some(variant.as_str())).unwrap();
            assert_eq!(read.known(), Some(*variant));
        }
        for key in ["", "bughouse"] {
            let read = stored(Some(key)).unwrap();
            assert_eq!((read.known(), read.as_str()), (None, key));
        }
        assert_eq!(stored(None), None);
    }
}
