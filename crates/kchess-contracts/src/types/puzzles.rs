use super::*;

union!(#[doc = "What a training attempt counts as, each move scored by its first try: every move found (`solved`, or `hinted`"] #[doc = "after a hint), `partial` (some found, some wrong), `missed` (none found) or `revealed` (the solution shown"] #[doc = "before any wrong move). Local only: Lichess results stay a win or a loss."] PuzzleAttemptOutcome {
    Solved = "solved",
    Hinted = "hinted",
    Partial = "partial",
    Missed = "missed",
    Revealed = "revealed",
});

union!(#[doc = "Progress stage of the puzzle database download."] PuzzleDbPhase {
    Downloading = "downloading",
    Importing = "importing",
    Done = "done",
    Cancelled = "cancelled",
    Failed = "failed",
});

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleGlicko {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number::option"
    )]
    #[schemars(with = "Option<f64>")]
    pub rating: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number::option"
    )]
    #[schemars(with = "Option<f64>")]
    pub deviation: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provisional: Option<bool>,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PuzzleRequest")]
pub struct PuzzleRequestFields {
    pub account: String,
    pub angle: String,
    pub difficulty: PuzzleDifficulty,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "kchess_domain::color::option_by_name"
    )]
    #[schemars(with = "Option<kchess_domain::color::ColorName>")]
    pub color: Option<Color>,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PuzzleRequest(pub(crate) PuzzleRequestFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleDraw {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub puzzle: Option<Puzzle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glicko: Option<PuzzleGlicko>,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PuzzleSolveRequest")]
pub struct PuzzleSolveRequestFields {
    pub account: String,
    pub angle: String,
    pub id: String,
    pub win: bool,
    pub rated: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PuzzleSolveRequest(pub(crate) PuzzleSolveRequestFields);

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleSolveResult {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_or_null"
    )]
    pub rating_diff: Option<Option<i64>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleActivityEntry {
    pub date: Option<i64>,
    pub win: bool,
    pub puzzle: Puzzle,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleWrongMove {
    pub index: u32,
    pub uci: String,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PuzzleAttemptInput")]
pub struct PuzzleAttemptInputFields {
    pub puzzle: Puzzle,
    pub mode: PuzzleTrainMode,
    pub retry: bool,
    pub win: bool,
    pub revealed: bool,
    pub hinted: bool,
    pub found: u32,
    pub wrong: u32,
    pub total: u32,
    pub day: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrong_moves: Option<Vec<PuzzleWrongMove>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PuzzleAttemptInput(pub(crate) PuzzleAttemptInputFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleAttempt {
    pub id: i64,
    pub at: i64,
    pub day: String,
    pub puzzle: Puzzle,
    pub mode: PuzzleTrainMode,
    pub retry: bool,
    pub outcome: PuzzleAttemptOutcome,
    pub hinted: bool,
    pub found: u32,
    pub wrong: u32,
    pub total: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrong_moves: Option<Vec<PuzzleWrongMove>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleTotals {
    pub attempts: i64,
    pub solved: i64,
    pub hinted: i64,
    pub partial: i64,
    pub missed: i64,
    pub revealed: i64,
    pub moves_found: i64,
    pub moves_tried: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleProgress {
    pub recent: Vec<PuzzleAttempt>,
    pub day_streak: u32,
    pub best_day_streak: u32,
    pub today: PuzzleTotals,
    pub all: PuzzleTotals,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct PuzzleCard {
    pub puzzle: Puzzle,
    pub card: kchess_domain::training::repetition::Card,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PuzzleProgressQuery")]
pub struct PuzzleProgressQueryFields {
    pub today: String,
    pub limit: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PuzzleProgressQuery(pub(crate) PuzzleProgressQueryFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleDbProgress {
    pub phase: PuzzleDbPhase,
    pub received: u64,
    pub kept: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<crate::said::Said>,
}

impl PuzzleDbPhase {
    pub fn is_terminal(self) -> bool {
        match self {
            PuzzleDbPhase::Done | PuzzleDbPhase::Cancelled | PuzzleDbPhase::Failed => true,
            PuzzleDbPhase::Downloading | PuzzleDbPhase::Importing => false,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleDbStatus {
    pub installed: bool,
    pub count: i64,
    pub bytes: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_at: Option<i64>,
    pub busy: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "LocalPuzzleQuery")]
pub struct LocalPuzzleQueryFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_rating: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rating: Option<u32>,
    pub count: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct LocalPuzzleQuery(pub(crate) LocalPuzzleQueryFields);

#[derive(Serialize, Debug, Clone, Copy, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "LocalLadderQuery")]
pub struct LocalLadderQueryFields {
    pub from: u32,
    pub to: u32,
    pub count: u32,
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct LocalLadderQuery(pub(crate) LocalLadderQueryFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleSet {
    pub id: String,
    pub theme: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_rating: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rating: Option<u32>,
    pub puzzles: u32,
    pub created_at: i64,
    pub rounds: Vec<PuzzleSetRound>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleSetRound {
    pub answered: u32,
    pub solved: u32,
    pub ms: i64,
    pub last_at: i64,
}

impl PuzzleSet {
    pub fn round(&self) -> u32 {
        match self.rounds.last() {
            Some(last) if last.answered < self.puzzles => self.rounds.len() as u32,
            _ => self.rounds.len() as u32 + 1,
        }
    }

    pub fn place(&self) -> u32 {
        self.rounds
            .last()
            .map(|last| last.answered)
            .filter(|answered| *answered < self.puzzles)
            .unwrap_or(0)
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PuzzleSetAnswer")]
pub struct PuzzleSetAnswerFields {
    pub set: String,
    pub round: u32,
    pub place: u32,
    pub solved: bool,
    pub ms: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PuzzleSetAnswer(pub(crate) PuzzleSetAnswerFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleReplay {
    pub days: u32,
    pub theme: String,
    pub name: String,
    pub remaining: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleRace {
    pub id: String,
    pub owner: String,
    pub players: Vec<RacePlayer>,
    pub puzzles: u32,
    pub starts_at: i64,
    pub finishes_at: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RacePlayer {
    pub name: String,
    pub score: i64,
    pub user: bool,
}
