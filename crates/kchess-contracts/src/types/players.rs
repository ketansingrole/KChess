use super::*;

wire_enum!(#[doc = "What a connected account can do about a player on Lichess."] RelationAction, RELATION_ACTIONS refused crate::said::CHECK_INVALID_ACTION {
    Follow = "follow",
    Unfollow = "unfollow",
    Block = "block",
    Unblock = "unblock",
});

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessUser {
    #[serde(default)]
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub perfs: BTreeMap<String, UserPerf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<UserCount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play_time: Option<PlayTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<UserBio>,
}

impl LichessUser {
    pub fn games(&self, key: &str) -> i64 {
        self.perfs
            .get(key)
            .and_then(|perf| perf.games)
            .unwrap_or_default()
    }

    pub fn played_seconds(&self) -> Option<i64> {
        self.play_time.as_ref()?.total
    }

    pub fn has_games_since(&self, synced: Option<i64>) -> bool {
        matches!((synced, self.played_seconds()), (Some(synced), Some(now)) if now > synced)
    }

    pub fn played<'a, T>(
        &self,
        perfs: impl IntoIterator<Item = (&'a str, T)>,
    ) -> Vec<(&'a str, T)> {
        let mut played: Vec<_> = perfs
            .into_iter()
            .filter(|(key, _)| self.games(key) > 0)
            .collect();
        played.sort_by_key(|(key, _)| std::cmp::Reverse(self.games(key)));
        played
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserPerf {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub games: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prog: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prov: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct UserCount {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub win: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct PlayTime {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct UserBio {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bio: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct PuzzleDashboard {
    #[serde(default)]
    pub global: PuzzleResults,
    #[serde(default)]
    pub themes: Keyed<PuzzleTheme>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct PuzzleTheme {
    #[serde(default)]
    pub results: PuzzleResults,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleResults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nb: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_wins: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replay_wins: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct StormDashboard {
    #[serde(default)]
    pub high: StormHighs,
    #[serde(default)]
    pub days: Vec<StormDay>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StormHighs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_time: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct StormDay {
    #[serde(rename = "_id", default)]
    pub id: String,
    #[serde(default)]
    pub runs: i64,
    #[serde(default)]
    pub score: i64,
    #[serde(default)]
    pub moves: i64,
    #[serde(default)]
    pub errors: i64,
    #[serde(default)]
    pub combo: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PerfResult {
    pub opponent: String,
    pub opponent_rating: f64,
    pub at: String,
    pub game_id: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PerfCount {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rated: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub win: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tour: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub berserk: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op_avg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PerfMark {
    pub rating: f64,
    pub at: String,
    pub game_id: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PerfStreak {
    pub current: i64,
    pub best: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PerfStats {
    pub perf: Perf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deviation: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provisional: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percentile: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<i64>,
    pub count: Option<PerfCount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highest: Option<PerfMark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lowest: Option<PerfMark>,
    pub best_wins: Vec<PerfResult>,
    pub worst_losses: Vec<PerfResult>,
    pub win_streak: PerfStreak,
    pub loss_streak: PerfStreak,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrosstableMatchup {
    pub users: BTreeMap<String, f64>,
    pub nb_games: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Crosstable {
    pub users: BTreeMap<String, f64>,
    pub nb_games: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matchup: Option<CrosstableMatchup>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessRelation {
    pub following: bool,
    pub blocking: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LeaderboardEntry {
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub rating: f64,
    pub progress: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online: Option<bool>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TopList {
    pub perf: Perf,
    pub players: Vec<LeaderboardEntry>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayerNote {
    pub text: String,
    pub date: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FidePlayer {
    pub id: u64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub federation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
    #[serde(default)]
    pub inactive: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rapid: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blitz: Option<u16>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FideRatingPoint {
    pub year: u16,
    pub month: u8,
    pub rating: u16,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FideRatingHistory {
    pub standard: Vec<FideRatingPoint>,
    pub rapid: Vec<FideRatingPoint>,
    pub blitz: Vec<FideRatingPoint>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSuggestion {
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online: Option<bool>,
}

union!(
    ActivityKind {
        Games = "games",
        Puzzles = "puzzles",
        Tournament = "tournament",
        Follow = "follow",
        Study = "study",
        Team = "team",
        Post = "post",
        Simul = "simul",
        Patron = "patron",
        Stream = "stream",
        Correspondence = "correspondence",
    }
);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActivityItem {
    pub kind: ActivityKind,
    pub text: crate::said::Said,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<RatingChange>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, schemars::JsonSchema)]
pub struct RatingChange {
    pub before: f64,
    pub after: f64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActivityDay {
    pub start: f64,
    pub items: Vec<ActivityItem>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEntry {
    pub date: f64,
    pub player: String,
    pub item: ActivityItem,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FollowedRatings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bullet: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blitz: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rapid: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classical: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FollowedUser {
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub ratings: FollowedRatings,
    pub followed_by: Vec<String>,
    pub already_added: bool,
    pub dismissed: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FollowingProblem {
    pub account: String,
    pub message: crate::said::Said,
    pub needs_reconnect: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FollowingReport {
    pub users: Vec<FollowedUser>,
    pub problems: Vec<FollowingProblem>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserPresence {
    pub online: bool,
    pub playing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playing_id: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PresenceReport {
    pub users: BTreeMap<String, UserPresence>,
    pub latency_ms: u64,
}
