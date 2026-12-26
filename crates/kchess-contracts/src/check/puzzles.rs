use serde::{Deserialize, Serialize};
use serde_json::Value;

use kchess_domain::misc::patterns;

use super::*;
use crate::types::{
    LocalLadderQuery, LocalLadderQueryFields, LocalPuzzleQuery, LocalPuzzleQueryFields, Puzzle,
    PuzzleAttemptInput, PuzzleAttemptInputFields, PuzzleProgressQuery, PuzzleProgressQueryFields,
    PuzzleRequest, PuzzleRequestFields, PuzzleSetAnswer, PuzzleSetAnswerFields, PuzzleSolveRequest,
    PuzzleSolveRequestFields, PuzzleTrainMode, PuzzleWrongMove, RunDetailValue, RunInput,
    RunInputFields, RunKind, VoiceAttemptInput, VoiceAttemptInputFields, VoiceUpdate,
    VoiceUpdateFields,
};

const ATTEMPT: crate::said::Said = crate::said::CHECK_INVALID_PUZZLE_ATTEMPT;
const VOICE: crate::said::Said = crate::said::CHECK_INVALID_VOICE_ENTRY;
const THEME: crate::said::Said = crate::said::CHECK_INVALID_PUZZLE_THEME;

fn angle(text: &str) -> Result<(), Refusal> {
    matches(text, patterns::puzzle_angle, Some(THEME), "", "")
}

fn local_day(text: &str, msg: crate::said::Said) -> Result<(), Refusal> {
    matches(text, patterns::local_day, Some(msg), "", "")
}

fn integer(value: Value, max: u64, msg: crate::said::Said) -> Result<u64, Refusal> {
    let n: u64 = decode(value, plain).map_err(|_| msg.clone())?;
    within(n, 1, max, Some(msg), "")?;
    Ok(n)
}

fn narrow(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PuzzleId(String);

impl TryFrom<Value> for PuzzleId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const MSG: crate::said::Said = crate::said::CHECK_INVALID_PUZZLE;
        let text: String = decode(value, |_| Some(MSG))?;
        matches(&text, patterns::puzzle_id, Some(MSG), "", "")?;
        Ok(PuzzleId(text))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PuzzleAngle(String);

impl TryFrom<Value> for PuzzleAngle {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(THEME))?;
        angle(&text)?;
        Ok(PuzzleAngle(text))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct RacerId(String);

impl TryFrom<Value> for RacerId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const MSG: crate::said::Said = crate::said::CHECK_INVALID_PUZZLE_RACE;
        let text: String = decode(value, |_| Some(MSG))?;
        matches(&text, patterns::racer_id, Some(MSG), "", "")?;
        Ok(RacerId(text))
    }
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct Days(u32);

impl TryFrom<Value> for Days {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        integer(value, 365, crate::said::CHECK_INVALID_NUMBER_OF_DAYS).map(|n| Days(narrow(n)))
    }
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct ActivityMax(u32);

impl TryFrom<Value> for ActivityMax {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        integer(value, 200, crate::said::CHECK_INVALID_NUMBER_OF_PUZZLES)
            .map(|n| ActivityMax(narrow(n)))
    }
}

impl TryFrom<Value> for PuzzleRequest {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let mut request: PuzzleRequestFields = decode(value, |keys| match keys {
            ["account"] => Some(crate::said::CHECK_INVALID_ACCOUNT),
            ["angle"] => Some(THEME),
            ["difficulty"] => Some(crate::said::CHECK_INVALID_DIFFICULTY),
            ["color"] => Some(crate::said::CHECK_INVALID_COLOUR),
            _ => Some(crate::said::CHECK_INVALID_PUZZLE_REQUEST),
        })?;
        if !request.account.is_empty() {
            request.account = username(&request.account)?;
        }
        angle(&request.angle)?;
        Ok(PuzzleRequest(request))
    }
}

impl TryFrom<Value> for PuzzleSolveRequest {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let mut solve: PuzzleSolveRequestFields = decode(value, |keys| match keys {
            ["account"] => Some(USERNAME),
            ["angle"] => Some(THEME),
            ["id"] => Some(crate::said::CHECK_INVALID_PUZZLE),
            _ => Some(crate::said::CHECK_INVALID_PUZZLE_RESULT),
        })?;
        solve.account = username(&solve.account)?;
        angle(&solve.angle)?;
        let msg = Some(crate::said::CHECK_INVALID_PUZZLE);
        matches(&solve.id, patterns::puzzle_id, msg, "", "")?;
        Ok(PuzzleSolveRequest(solve))
    }
}

impl TryFrom<Value> for LocalPuzzleQuery {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let query: LocalPuzzleQueryFields = decode(value, |keys| match keys {
            ["theme"] => Some(THEME),
            ["minRating" | "maxRating"] => Some(crate::said::CHECK_INVALID_RATING),
            ["count"] => Some(crate::said::CHECK_INVALID_PUZZLE_COUNT),
            _ => Some(crate::said::CHECK_INVALID_PUZZLE_QUERY),
        })?;
        if let Some(theme) = &query.theme {
            angle(theme)?;
        }
        for rating in query.min_rating.iter().chain(&query.max_rating) {
            within(
                *rating,
                0,
                4000,
                Some(crate::said::CHECK_INVALID_RATING),
                "",
            )?;
        }
        within(
            query.count,
            1,
            300,
            Some(crate::said::CHECK_INVALID_PUZZLE_COUNT),
            "",
        )?;
        Ok(LocalPuzzleQuery(query))
    }
}

impl TryFrom<Value> for LocalLadderQuery {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let query: LocalLadderQueryFields = decode(value, |keys| match keys {
            ["from" | "to"] => Some(crate::said::CHECK_INVALID_RATING),
            ["count"] => Some(crate::said::CHECK_INVALID_PUZZLE_COUNT),
            _ => Some(crate::said::CHECK_INVALID_PUZZLE_QUERY),
        })?;
        within(
            query.from,
            0,
            4000,
            Some(crate::said::CHECK_INVALID_RATING),
            "",
        )?;
        within(
            query.to,
            0,
            4000,
            Some(crate::said::CHECK_INVALID_RATING),
            "",
        )?;
        within(
            query.count,
            1,
            300,
            Some(crate::said::CHECK_INVALID_PUZZLE_COUNT),
            "",
        )?;
        Ok(LocalLadderQuery(query))
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object", rename_all = "camelCase")]
struct SentAttemptPuzzle {
    id: String,
    fen: String,
    last_move: Option<String>,
    solution: Vec<String>,
    rating: u64,
    themes: Vec<String>,
    plays: Option<u64>,
    game_id: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
struct SentAttempt {
    puzzle: SentAttemptPuzzle,
    mode: PuzzleTrainMode,
    retry: bool,
    win: bool,
    revealed: bool,
    hinted: bool,
    found: u32,
    wrong: u32,
    total: u32,
    day: String,
    #[serde(rename = "wrongMoves")]
    wrong_moves: Option<Vec<PuzzleWrongMove>>,
    #[serde(default)]
    key: Option<String>,
}

impl TryFrom<Value> for PuzzleAttemptInput {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const MSG: Msg = Some(ATTEMPT);
        let sent: SentAttempt = decode(value, |keys| match keys {
            ["puzzle", "lastMove"] | ["puzzle", "solution", "[]"] => {
                Some(crate::said::CHECK_INVALID_MOVE)
            }
            ["puzzle", "themes", "[]"] => Some(THEME),
            ["puzzle", "gameId"] => Some(crate::said::CHECK_INVALID_GAME_ID),
            _ => Some(ATTEMPT),
        })?;
        let puzzle = &sent.puzzle;
        matches(&puzzle.id, patterns::puzzle_id, MSG, "", "")?;
        fen(&puzzle.fen, MSG, MSG, "")?;
        if let Some(last) = &puzzle.last_move {
            uci(last)?;
        }
        puzzle.solution.iter().try_for_each(|m| uci(m))?;
        ensure(!puzzle.solution.is_empty(), MSG, "", String::new)?;
        max_items(&puzzle.solution, 64, MSG, "")?;
        within(puzzle.rating, 0, 4000, MSG, "")?;
        puzzle.themes.iter().try_for_each(|theme| angle(theme))?;
        max_items(&puzzle.themes, 40, MSG, "")?;
        if let Some(plays) = puzzle.plays {
            within(plays, 0, MAX_EXACT_JSON_INTEGER, MSG, "")?;
        }
        if let Some(id) = &puzzle.game_id {
            matches(
                id,
                patterns::game_id,
                Some(crate::said::CHECK_INVALID_GAME_ID),
                "",
                "",
            )?;
        }
        within(sent.found, 0, 32, MSG, "")?;
        within(sent.wrong, 0, 32, MSG, "")?;
        within(sent.total, 1, 32, MSG, "")?;
        local_day(&sent.day, ATTEMPT)?;
        if let Some(wrong) = &sent.wrong_moves {
            max_items(wrong, 32, MSG, "")?;
            for entry in wrong {
                within(entry.index, 0, 63, MSG, "")?;
                uci(&entry.uci)?;
            }
        }
        save_key(sent.key.as_deref(), MSG)?;
        let puzzle = sent.puzzle;
        Ok(PuzzleAttemptInput(PuzzleAttemptInputFields {
            puzzle: Puzzle {
                id: puzzle.id,
                fen: puzzle.fen,
                last_move: puzzle.last_move,
                solution: puzzle.solution,
                rating: puzzle.rating as f64,
                themes: puzzle.themes,
                plays: puzzle.plays.map(|plays| plays as f64),
                game_id: puzzle.game_id,
                variant: crate::Variant::Standard,
            },
            mode: sent.mode,
            retry: sent.retry,
            win: sent.win,
            revealed: sent.revealed,
            hinted: sent.hinted,
            found: sent.found,
            wrong: sent.wrong,
            total: sent.total,
            day: sent.day,
            wrong_moves: sent.wrong_moves,
            key: sent.key,
        }))
    }
}

impl TryFrom<Value> for PuzzleProgressQuery {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const MSG: crate::said::Said = crate::said::CHECK_INVALID_PUZZLE_HISTORY_QUERY;
        let query: PuzzleProgressQueryFields = decode(value, |_| Some(MSG))?;
        local_day(&query.today, MSG)?;
        within(query.limit, 1, 500, Some(MSG), "")?;
        Ok(PuzzleProgressQuery(query))
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
struct SentRun {
    kind: String,
    variant: String,
    score: f64,
    detail: crate::types::RunDetail,
    #[serde(default)]
    key: Option<String>,
}

pub(crate) fn save_key(key: Option<&str>, msg: Option<crate::said::Said>) -> Result<(), Refusal> {
    let Some(key) = key else {
        return Ok(());
    };
    ensure(
        (1..=64).contains(&key.len())
            && key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
        msg,
        "key",
        || "letters, digits and hyphens".into(),
    )
}

impl TryFrom<Value> for RunInput {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let sent: SentRun = decode(value, |keys| match keys {
            ["kind"] => Some(crate::said::CHECK_INVALID_KIND_OF_RUN),
            ["score"] => Some(crate::said::CHECK_INVALID_SCORE),
            ["detail", _] => None,
            _ => Some(crate::said::CHECK_INVALID_RUN),
        })?;
        let kind = RunKind::from_key(&sent.kind).ok_or(crate::said::CHECK_INVALID_KIND_OF_RUN)?;
        let msg = Some(crate::said::CHECK_INVALID_RUN);
        matches(&sent.variant, patterns::run_variant, msg.clone(), "", "")?;
        ensure(
            sent.score.is_finite(),
            Some(crate::said::CHECK_INVALID_SCORE),
            "",
            String::new,
        )?;
        within(sent.score, 0.0, 1_000_000.0, None, "score")?;
        for (key, value) in sent.detail.iter() {
            matches(key, patterns::run_detail_key, msg.clone(), "", "")?;
            let path = format!("detail.{key}");
            match value {
                RunDetailValue::Text(text) => max_chars(text, 80, None, &path)?,
                RunDetailValue::Number(n) => {
                    ensure(n.is_finite(), None, &path, || "a finite number".into())?;
                }
                RunDetailValue::Flag(_) => {}
            }
        }
        max_items(&sent.detail.0, 20, msg.clone(), "")?;
        save_key(sent.key.as_deref(), msg)?;
        Ok(RunInput(RunInputFields {
            kind,
            variant: sent.variant,
            score: sent.score,
            detail: sent.detail,
            key: sent.key,
        }))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PuzzleSetId(String);

impl TryFrom<Value> for PuzzleSetId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const MSG: crate::said::Said = crate::said::CHECK_INVALID_PUZZLE_SET;
        let text: String = decode(value, |_| Some(MSG))?;
        save_key(Some(&text), Some(MSG))?;
        Ok(PuzzleSetId(text))
    }
}

impl TryFrom<Value> for PuzzleSetAnswer {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let msg = || Some(crate::said::CHECK_INVALID_PUZZLE_RESULT);
        let answer: PuzzleSetAnswerFields =
            decode(value, |_| Some(crate::said::CHECK_INVALID_PUZZLE_RESULT))?;
        save_key(
            Some(&answer.set),
            Some(crate::said::CHECK_INVALID_PUZZLE_SET),
        )?;
        within(answer.round, 1, 1000, msg(), "")?;
        within(answer.place, 0, 299, msg(), "")?;
        within(answer.ms, 0, 3_600_000, msg(), "")?;
        Ok(PuzzleSetAnswer(answer))
    }
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct VoiceId(i64);

impl TryFrom<Value> for VoiceId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        integer(value, MAX_EXACT_JSON_INTEGER, VOICE).map(|n| VoiceId(n as i64))
    }
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct VoiceLimit(u32);

impl TryFrom<Value> for VoiceLimit {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        integer(value, 5000, crate::said::CHECK_INVALID_NUMBER_OF_ENTRIES)
            .map(|n| VoiceLimit(narrow(n)))
    }
}

fn score(n: f64, path: &str) -> Result<(), Refusal> {
    within(n, 0.0, 1.0, None, path)
}

impl TryFrom<Value> for VoiceAttemptInput {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let attempt: VoiceAttemptInputFields = decode(value, |keys| match keys {
            ["words"] | ["words", "[]"] => None,
            _ => Some(VOICE),
        })?;
        max_chars(&attempt.heard, 200, None, "heard")?;
        score(attempt.confidence, "confidence")?;
        for word in &attempt.words {
            max_chars(&word.word, 40, None, "words.word")?;
            score(word.conf, "words.conf")?;
        }
        max_items(&attempt.words, 40, Some(VOICE), "")?;
        if let Some(parsed) = &attempt.parsed {
            max_chars(parsed, 120, None, "parsed")?;
        }
        if let Some(expected) = &attempt.expected {
            max_chars(expected, 20, None, "expected")?;
        }
        if let Some(position) = &attempt.fen {
            fen(
                position,
                None,
                Some(crate::said::CHECK_INVALID_POSITION),
                "fen",
            )?;
        }
        if let Some(retry) = attempt.retry_of {
            within(retry, 1, MAX_EXACT_JSON_INTEGER as i64, Some(VOICE), "")?;
        }
        Ok(VoiceAttemptInput(attempt))
    }
}

impl TryFrom<Value> for VoiceUpdate {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let update: VoiceUpdateFields = decode(value, |_| Some(VOICE))?;
        if let Some(expected) = &update.expected {
            max_chars(expected, 20, None, "expected")?;
        }
        Ok(VoiceUpdate(update))
    }
}

parsed!(
    PuzzleId,
    PuzzleAngle,
    RacerId,
    Days,
    ActivityMax,
    PuzzleRequest,
    PuzzleSolveRequest,
    LocalPuzzleQuery,
    LocalLadderQuery,
    PuzzleAttemptInput,
    PuzzleProgressQuery,
    PuzzleSetId,
    PuzzleSetAnswer,
    RunInput,
    VoiceId,
    VoiceLimit,
    VoiceAttemptInput,
    VoiceUpdate
);

text!(PuzzleId, PuzzleAngle, RacerId, PuzzleSetId);

number!(Days: u32, ActivityMax: u32, VoiceId: i64, VoiceLimit: u32);

value!(
    PuzzleRequest: PuzzleRequestFields,
    PuzzleSolveRequest: PuzzleSolveRequestFields,
    LocalPuzzleQuery: LocalPuzzleQueryFields,
    LocalLadderQuery: LocalLadderQueryFields,
    PuzzleAttemptInput: PuzzleAttemptInputFields,
    PuzzleProgressQuery: PuzzleProgressQueryFields,
    PuzzleSetAnswer: PuzzleSetAnswerFields,
    RunInput: RunInputFields,
    VoiceAttemptInput: VoiceAttemptInputFields,
    VoiceUpdate: VoiceUpdateFields
);
