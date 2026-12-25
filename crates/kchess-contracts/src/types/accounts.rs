use super::*;

union!(#[doc = "Which app area a metered action belongs to."] UsageKind {
    Games = "games",
    Profile = "profile",
    Play = "play",
    Presence = "presence",
    Puzzles = "puzzles",
    Database = "database",
    Watch = "watch",
    Tournament = "tournament",
    Analysis = "analysis",
    Study = "study",
    Other = "other",
});

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub username: String,
    pub connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced_play_time: Option<i64>,
    #[serde(default = "alerted", skip_serializing_if = "is_alerted")]
    pub game_alerts: bool,
}

fn alerted() -> bool {
    true
}

fn is_alerted(on: &bool) -> bool {
    *on
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginCheck {
    pub username: String,
    pub missing: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessServer {
    pub date: String,
    pub commit: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppData {
    pub settings: CoreSettings,
    pub accounts: Vec<Account>,
    pub game_count: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct ConnectedLichess {
    pub data: AppData,
    pub username: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChesscomAccount {
    pub username: String,
    pub added_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<i64>,
}

union!(#[doc = "A Chess.com rating category: its three live speeds, daily, and daily Chess960."] ChesscomSpeed {
    Bullet = "bullet",
    Blitz = "blitz",
    Rapid = "rapid",
    Daily = "daily",
    Daily960 = "daily960",
});

impl ChesscomSpeed {
    pub fn label(self) -> &'static str {
        match self {
            ChesscomSpeed::Bullet => "Bullet",
            ChesscomSpeed::Blitz => "Blitz",
            ChesscomSpeed::Rapid => "Rapid",
            ChesscomSpeed::Daily => "Daily",
            ChesscomSpeed::Daily960 => "Daily 960",
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChesscomPlayer {
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joined_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_at: Option<i64>,
    pub ratings: Vec<ChesscomRating>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChesscomRating {
    pub speed: ChesscomSpeed,
    pub rating: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deviation: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rated_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_at: Option<i64>,
    pub win: i64,
    pub draw: i64,
    pub loss: i64,
}

impl ChesscomRating {
    pub fn games(&self) -> i64 {
        self.win + self.draw + self.loss
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CachedProfile {
    pub profile: Option<LichessUser>,
    pub rating_history: Option<Vec<RatingSeries>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_fetched_at: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UsageCell {
    pub requests: i64,
    pub bytes_in: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountUsage {
    pub total: UsageCell,
    pub by_kind: Keyed<UsageCell>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountStorage {
    pub games: i64,
    pub bytes: i64,
    pub cache_bytes: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UsageReport {
    pub accounts: Keyed<AccountUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<f64>,
    pub db_bytes: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessPreferences {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub premove: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_queen: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coords: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zen: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blindfold: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece_set: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board_theme: Option<String>,
}
