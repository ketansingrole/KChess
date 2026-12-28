use super::*;

union!(#[doc = "Connection state while watching a game."] WatchPhase { Connecting = "connecting", Connected = "connected", Ended = "ended", Error = "error" });

union!(#[doc = "Whether watching Lichess TV or a specific game."] WatchSource { Tv = "tv", Game = "game" });

union!(#[doc = "Time section of a broadcast list."] BroadcastSection { Active = "active", Upcoming = "upcoming", Past = "past" });

union!(PictureFormat { Png = "png", Jpeg = "jpeg", Gif = "gif", Webp = "webp" });

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessPicture {
    pub format: PictureFormat,
    pub base64: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WatchState {
    pub session: u64,
    pub phase: WatchPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<crate::said::Said>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<crate::ErrorKind>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WatchClock {
    pub initial: f64,
    pub increment: f64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TvPastGame {
    pub game_id: String,
    pub white: WatchPlayer,
    pub black: WatchPlayer,
    pub fen: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_move: Option<String>,
    #[serde(with = "kchess_domain::color::by_name")]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub orientation: Color,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Named<GameStatus>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "kchess_domain::color::option_by_name"
    )]
    #[schemars(with = "Option<kchess_domain::color::ColorName>")]
    pub winner: Option<Color>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WatchFrame {
    pub session: u64,
    pub source: WatchSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    pub game_id: String,
    pub white: WatchPlayer,
    pub black: WatchPlayer,
    #[serde(with = "kchess_domain::color::by_name")]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub orientation: Color,
    pub fen: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_move: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub white_clock: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub black_clock: Option<f64>,
    pub variant: Named<Variant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<Named<Speed>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<WatchClock>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Named<GameStatus>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "kchess_domain::color::option_by_name"
    )]
    #[schemars(with = "Option<kchess_domain::color::ColorName>")]
    pub winner: Option<Color>,
    pub finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_fen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moves: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moves_behind: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moves_error: Option<crate::said::Said>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<Vec<TvPastGame>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastGame {
    pub id: String,
    pub name: String,
    pub white: WatchPlayer,
    pub black: WatchPlayer,
    pub result: GameResult,
    pub start_fen: String,
    pub moves: Vec<String>,
    pub fen: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_move: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub white_clock: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub black_clock: Option<f64>,
    pub ongoing: bool,
    pub pgn: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastUpdate {
    pub session: u64,
    pub round_id: String,
    pub games: Vec<BroadcastGame>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<crate::said::Said>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconnecting: Option<crate::said::Said>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[schemars(rename = "WatchTarget")]
pub enum WatchTargetFields {
    #[serde(rename = "channel")]
    Channel(String),
    #[serde(rename = "gameId")]
    Game(String),
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct WatchTarget(pub(crate) WatchTargetFields);

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WatchPlayer {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct TvChannel {
    pub key: String,
    pub label: crate::said::Said,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<WatchPlayer>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub players: Option<String>,
    pub tour_id: String,
    pub tour_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_name: Option<String>,
    pub ongoing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<i64>,
    pub section: BroadcastSection,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastRoundRef {
    pub id: String,
    pub name: String,
    pub ongoing: bool,
    pub finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastTourDetail {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub rounds: Vec<BroadcastRoundRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_round_id: Option<String>,
    #[serde(default, skip_serializing_if = "BroadcastInfo::is_empty")]
    pub info: BroadcastInfo,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub team_table: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<BroadcastGroup>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastRoundPlace {
    pub tour_id: String,
    pub round_id: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastAlert {
    pub tour_id: String,
    pub tour_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_name: Option<String>,
    #[serde(default)]
    pub told: Vec<String>,
}

impl BroadcastAlert {
    pub fn readable(&self) -> bool {
        let lichess_id = |id: &str| !id.is_empty() && id.len() <= 12;
        lichess_id(&self.tour_id)
            && self.round_id.as_deref().is_none_or(lichess_id)
            && self.tour_name.len() <= 200
            && self
                .round_name
                .as_ref()
                .is_none_or(|name| name.len() <= 120)
            && self.told.len() <= 100
            && self.told.iter().all(|told| lichess_id(told))
    }

    pub fn covers(&self, tour: &str, round: &str) -> bool {
        self.tour_id == tour && self.round_id.as_deref().is_none_or(|id| id == round)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FollowedGameStarted {
    pub username: String,
    pub game_id: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastRoundStarted {
    pub tour_id: String,
    pub tour_name: String,
    pub round_id: String,
    pub round_name: String,
}

pub const FEATURED_CHANNEL: &str = "featured";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayerGame {
    pub game_id: String,
    pub ongoing: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LiveGame {
    pub id: String,
    pub white: WatchPlayer,
    pub black: WatchPlayer,
    pub variant: Named<Variant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<Named<Speed>>,
    pub finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Named<GameStatus>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "kchess_domain::color::option_by_name"
    )]
    #[schemars(with = "Option<kchess_domain::color::ColorName>")]
    pub winner: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_move: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GamesUpdate {
    pub session: u64,
    pub games: Vec<LiveGame>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<crate::said::Said>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconnecting: Option<crate::said::Said>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LiveStreamer {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headline: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Simul {
    pub id: String,
    pub name: String,
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_game: Option<String>,
    pub variants: Vec<String>,
    pub running: bool,
    pub applicants: i64,
    pub pairings: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<i64>,
}
