use super::*;

union!(#[doc = "`opening` is the Lichess games database, `masters` over-the-board master games, `player` one player's games, `database` a game database on this computer (`gameDbImport`)."] PositionLookupKind refused {
    Opening = "opening",
    Masters = "masters",
    Player = "player",
    Tablebase = "tablebase",
    Database = "database",
});

pub use kchess_domain::perf::{SPEEDS, Speed};

union!(#[doc = "Whether play is rated or casual."] LookupMode { Rated = "rated", Casual = "casual" });

union!(
    TablebaseCategory {
        Win = "win",
        Unknown = "unknown",
        SyzygyWin = "syzygy-win",
        MaybeWin = "maybe-win",
        CursedWin = "cursed-win",
        Draw = "draw",
        BlessedLoss = "blessed-loss",
        MaybeLoss = "maybe-loss",
        SyzygyLoss = "syzygy-loss",
        Loss = "loss",
    }
);

impl TablebaseCategory {
    pub const fn for_opponent(self) -> TablebaseCategory {
        use TablebaseCategory::*;
        match self {
            Win => Loss,
            SyzygyWin => SyzygyLoss,
            MaybeWin => MaybeLoss,
            CursedWin => BlessedLoss,
            BlessedLoss => CursedWin,
            MaybeLoss => MaybeWin,
            SyzygyLoss => SyzygyWin,
            Loss => Win,
            Unknown => Unknown,
            Draw => Draw,
        }
    }

    pub const fn label(self) -> &'static str {
        use TablebaseCategory::*;
        match self {
            Win => "win",
            Unknown => "unknown",
            SyzygyWin => "syzygy win",
            MaybeWin => "maybe win",
            CursedWin => "cursed win",
            Draw => "draw",
            BlessedLoss => "blessed loss",
            MaybeLoss => "maybe loss",
            SyzygyLoss => "syzygy loss",
            Loss => "loss",
        }
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "LookupOptions")]
pub struct LookupOptionsFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speeds: Option<Vec<Speed>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratings: Option<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<String>,
    #[serde(
        default,
        with = "kchess_domain::color::option_by_name",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Option<kchess_domain::color::ColorName>")]
    pub color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modes: Option<Vec<LookupMode>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_elo: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<Variant>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct LookupOptions(pub(crate) LookupOptionsFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExplorerGame {
    pub id: String,
    pub white: String,
    pub black: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub white_rating: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub black_rating: Option<f64>,
    #[serde(
        default,
        with = "kchess_domain::color::option_by_name",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Option<kchess_domain::color::ColorName>")]
    pub winner: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub san: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LookupMove {
    pub uci: String,
    pub san: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub white: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draws: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub black: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<TablebaseCategory>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_or_null"
    )]
    pub dtz: Option<Option<i64>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SavedLookup {
    pub kind: PositionLookupKind,
    pub fen: String,
    pub fetched_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<TablebaseCategory>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_or_null"
    )]
    pub dtz: Option<Option<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub games: Option<Vec<ExplorerGame>>,
    pub moves: Vec<LookupMove>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PositionLookup {
    #[serde(flatten)]
    pub saved: SavedLookup,
    pub cached: bool,
    pub stale: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<crate::said::Said>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CloudEval {
    pub fen: String,
    pub depth: u64,
    pub knodes: u64,
    pub lines: Vec<CloudLine>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CloudLine {
    pub rank: u32,
    pub depth: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mate: Option<i64>,
    pub pv: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DescriptionBlock {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub heading: bool,
    pub text: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OpeningDescription {
    pub title: String,
    pub url: String,
    pub blocks: Vec<DescriptionBlock>,
    pub fetched_at: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct PopularityMonth {
    pub month: String,
    pub share: f64,
    pub games: i64,
}
