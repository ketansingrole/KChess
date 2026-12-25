use serde::{Deserialize, Serialize};

use super::puzzle_progress::{Outcome, Verdict, classify, moves};
use crate::color::Color;
use crate::js;
use crate::misc::constants::ErrorKind;
use crate::said::Said;
use crate::training::puzzle::{Puzzle, PuzzleColor, PuzzleDifficulty, PuzzleTrainMode};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    pub account: String,
    pub angle: String,
    pub difficulty: PuzzleDifficulty,
    pub color: PuzzleColor,
    pub mode: PuzzleTrainMode,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Tally {
    pub solved: f64,
    pub hinted: f64,
    pub partial: f64,
    pub missed: f64,
    pub revealed: f64,
    pub moves_found: f64,
    pub moves_tried: f64,
    pub rating_change: f64,
}

impl Tally {
    fn count(&mut self, outcome: Outcome, found: u32, tried: u32) {
        let slot = match outcome {
            Outcome::Solved => &mut self.solved,
            Outcome::Hinted => &mut self.hinted,
            Outcome::Partial => &mut self.partial,
            Outcome::Missed => &mut self.missed,
            Outcome::Revealed => &mut self.revealed,
        };
        *slot += 1.0;
        self.moves_found += f64::from(found);
        self.moves_tried += f64::from(tried);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub win: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating_diff: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::said::some_or_text"
    )]
    pub failed: Option<Said>,
}

crate::union!(
    Phase {
        Idle = "idle",
        Loading = "loading",
        Ready = "ready",
        Exhausted = "exhausted",
        NoDatabase = "nodb",
        NoAccount = "noaccount",
        Reconnect = "reconnect",
        Error = "error",
    }
);

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub phase: Phase,
    #[serde(default)]
    pub current: Option<Puzzle>,
    pub puzzle_key: u64,
    pub is_retry: bool,
    #[serde(default, deserialize_with = "crate::said::some_or_text")]
    pub train_error: Option<Said>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    pub session: Tally,
    #[serde(default)]
    pub last_report: Option<Report>,
    #[serde(default)]
    pub attempt_outcome: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replay: Option<Replay>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Replay {
    pub days: u32,
    pub theme: String,
    pub name: String,
    pub remaining: Vec<String>,
    pub total: usize,
    pub listed: bool,
    base: Selection,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Attempt {
    key: u64,
    account: String,
    angle: String,
    mode: PuzzleTrainMode,
    #[serde(default)]
    anonymous: bool,
    #[serde(default)]
    retry: bool,
    #[serde(default)]
    tries: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    wrong_moves: Vec<WrongMove>,
    #[serde(default)]
    verdict: Option<VerdictFacts>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttemptRecord {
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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub wrong_moves: Vec<WrongMove>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WrongMove {
    pub index: usize,
    pub uci: String,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
struct VerdictFacts {
    win: bool,
    revealed: bool,
    hinted: bool,
    total: u32,
}

fn counts_for_rating(mode: PuzzleTrainMode, hinted: bool) -> bool {
    mode == PuzzleTrainMode::Rated && !hinted
}

const MAX_TRIES: usize = 32;

fn solution_index_of_player_move(player_move: usize) -> usize {
    2 * player_move
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Internal {
    load_gen: u64,
    session_version: u64,
    attempt: Option<Attempt>,
}

crate::union!(
    Stage {
        Offline = "offline",
        Draw = "draw",
        Anonymous = "anonymous",
        Solve = "solve",
        Replay = "replay",
    }
);

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Resume {
    stage: Stage,
    generation: u64,
    #[serde(default)]
    version: u64,
    #[serde(default)]
    key: u64,
    #[serde(default)]
    win: bool,
    #[serde(default)]
    puzzle_id: Option<String>,
    selection: Selection,
}

#[derive(Clone, Debug)]
pub struct Call {
    pub request: Request,
    pub resume: Resume,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    LocalPuzzles(LocalQuery),
    PuzzleNext(Draw),
    PuzzleSolve(Solve),
    PuzzleReplay(ReplayQuery),
    PuzzleById(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct ReplayQuery {
    pub account: String,
    pub days: u32,
    pub theme: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LocalQuery {
    pub theme: String,
    pub min_rating: f64,
    pub max_rating: f64,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Draw {
    pub account: String,
    pub angle: String,
    pub difficulty: PuzzleDifficulty,
    #[serde(
        skip_serializing_if = "Option::is_none",
        with = "crate::color::option_by_name"
    )]
    #[schemars(with = "Option<crate::color::ColorName>")]
    pub color: Option<Color>,
}

#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Solve {
    pub account: String,
    pub angle: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub win: bool,
    pub rated: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Step {
    pub call: Option<Call>,
    pub record: Option<AttemptRecord>,
    pub warn: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PuzzleSession {
    state: State,
    internal: Internal,
}

struct Session<'a> {
    state: &'a mut State,
    internal: &'a mut Internal,
    call: Option<Call>,
    record: Option<AttemptRecord>,
    warn: bool,
    day: &'a str,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    #[serde(default)]
    pub revealed: bool,
    #[serde(default)]
    pub hinted: bool,
    #[serde(default)]
    pub total: u32,
}

fn initial_state() -> State {
    State {
        phase: Phase::Idle,
        current: None,
        puzzle_key: 0,
        is_retry: false,
        train_error: None,
        rating: None,
        session: Tally::default(),
        last_report: None,
        attempt_outcome: None,
        replay: None,
    }
}

fn effective(state: &mut State, selection: &Selection) -> Selection {
    let Some(replay) = &state.replay else {
        return selection.clone();
    };
    if replay.base != *selection {
        state.replay = None;
        return selection.clone();
    }
    Selection {
        angle: replay.theme.clone(),
        mode: match selection.mode {
            PuzzleTrainMode::Offline => PuzzleTrainMode::Practice,
            mode => mode,
        },
        ..selection.clone()
    }
}

fn syncs_to_lichess(state: &State, selection: &Selection) -> bool {
    matches!(
        selection.mode,
        PuzzleTrainMode::Rated | PuzzleTrainMode::Practice
    ) && !state.is_retry
        && !selection.account.is_empty()
}

fn draw_args(account: &str, selection: &Selection) -> Request {
    Request::PuzzleNext(Draw {
        account: account.to_string(),
        angle: selection.angle.clone(),
        difficulty: selection.difficulty,
        color: selection.color.side(),
    })
}

fn resume(stage: Stage, generation: u64, selection: &Selection) -> Resume {
    Resume {
        stage,
        generation,
        version: 0,
        key: 0,
        win: false,
        puzzle_id: None,
        selection: selection.clone(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Local(Vec<Puzzle>),
    Drawn {
        puzzle: Option<Puzzle>,
        rating: Option<f64>,
    },
    Solved {
        rating_diff: Option<f64>,
    },
    Replay {
        remaining: Vec<String>,
        name: String,
    },
    NeedsReconnect,
}

pub type Reply = Result<Answer, Failure>;

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub message: Said,
    pub kind: Option<ErrorKind>,
}

impl Session<'_> {
    fn invalidate(&mut self) {
        self.end_attempt();
        self.internal.load_gen += 1;
        self.internal.attempt = None;
        self.state.phase = Phase::Idle;
    }

    fn show(&mut self, puzzle: Puzzle, selection: &Selection, retry: bool) {
        self.end_attempt();
        self.state.is_retry = retry;
        self.state.current = Some(puzzle);
        self.state.puzzle_key += 1;
        self.state.attempt_outcome = None;
        self.internal.attempt = Some(Attempt {
            key: self.state.puzzle_key,
            account: selection.account.clone(),
            angle: selection.angle.clone(),
            mode: selection.mode,
            anonymous: false,
            retry,
            tries: Vec::new(),
            wrong_moves: Vec::new(),
            verdict: None,
        });
        self.state.phase = Phase::Ready;
    }

    fn retry(&mut self, puzzle: Puzzle, selection: &Selection) {
        self.end_attempt();
        self.internal.load_gen += 1;
        self.state.last_report = None;
        self.show(puzzle, selection, true);
    }

    fn exhausted(&mut self) {
        self.state.phase = Phase::Exhausted;
    }

    fn fail(&mut self, selection: &Selection, message: Said, kind: Option<ErrorKind>) {
        self.warn = true;
        if selection.mode == PuzzleTrainMode::Offline && kind == Some(ErrorKind::NoPuzzleDatabase) {
            self.state.phase = Phase::NoDatabase;
        } else {
            self.state.train_error = Some(message);
            self.state.phase = Phase::Error;
        }
    }

    fn load_begin(&mut self, selection: &Selection, online: bool) {
        self.end_attempt();
        self.internal.load_gen += 1;
        let generation = self.internal.load_gen;
        self.state.phase = Phase::Loading;
        self.state.train_error = None;
        self.state.last_report = None;
        self.state.is_retry = false;
        if let Some(replay) = &self.state.replay {
            if selection.account.is_empty() {
                self.state.phase = Phase::NoAccount;
                return;
            }
            if !online {
                self.fail(
                    selection,
                    crate::said::YOU_ARE_OFFLINE_CHOOSE_DOWNLOADED,
                    Some(ErrorKind::Offline),
                );
                return;
            }
            let request = if !replay.listed {
                Request::PuzzleReplay(ReplayQuery {
                    account: selection.account.clone(),
                    days: replay.days,
                    theme: replay.theme.clone(),
                })
            } else if let Some(id) = replay.remaining.first() {
                Request::PuzzleById(id.clone())
            } else {
                self.exhausted();
                return;
            };
            let stage = match request {
                Request::PuzzleReplay(_) => Stage::Replay,
                _ => Stage::Draw,
            };
            self.call = Some(Call {
                request,
                resume: resume(stage, generation, selection),
            });
            return;
        }
        if selection.mode == PuzzleTrainMode::Offline {
            let centre = self.state.rating.unwrap_or(1500.0) + selection.difficulty.offset();
            self.call = Some(Call {
                request: Request::LocalPuzzles(LocalQuery {
                    theme: selection.angle.clone(),
                    min_rating: (centre - 150.0).max(0.0),
                    max_rating: centre + 150.0,
                    count: 1,
                }),
                resume: resume(Stage::Offline, generation, selection),
            });
            return;
        }
        if selection.mode == PuzzleTrainMode::Rated && selection.account.is_empty() {
            self.state.phase = Phase::NoAccount;
            return;
        }
        if !online {
            self.fail(
                selection,
                crate::said::YOU_ARE_OFFLINE_CHOOSE_DOWNLOADED,
                Some(ErrorKind::Offline),
            );
            return;
        }
        self.call = Some(Call {
            request: draw_args(&selection.account, selection),
            resume: resume(Stage::Draw, generation, selection),
        });
    }

    fn load_settled(&mut self, token: Resume, reply: Reply, now: &Selection) {
        if token.generation != self.internal.load_gen || token.selection != *now {
            return;
        }
        let selection = token.selection.clone();
        let answer = match reply {
            Ok(answer) => answer,
            Err(failure) => return self.fail(&selection, failure.message, failure.kind),
        };
        match token.stage {
            Stage::Offline => match answer {
                Answer::Local(mut puzzles) if !puzzles.is_empty() => {
                    self.show(puzzles.swap_remove(0), &selection, false)
                }
                _ => self.exhausted(),
            },
            Stage::Draw => {
                if answer == Answer::NeedsReconnect {
                    if selection.mode == PuzzleTrainMode::Rated {
                        self.state.phase = Phase::Reconnect;
                        return;
                    }
                    self.call = Some(Call {
                        request: draw_args("", &selection),
                        resume: resume(Stage::Anonymous, token.generation, &selection),
                    });
                    return;
                }
                let Answer::Drawn { puzzle, rating } = answer else {
                    return self.exhausted();
                };
                if let Some(rating) = rating {
                    self.state.rating = Some(js::round(rating));
                }
                match puzzle {
                    Some(puzzle) => {
                        if let Some(replay) = self.state.replay.as_mut() {
                            replay.remaining.retain(|id| *id != puzzle.id);
                        }
                        self.show(puzzle, &selection, false)
                    }
                    None => self.exhausted(),
                }
            }
            Stage::Solve => {}
            Stage::Replay => match answer {
                Answer::Replay { remaining, name } => {
                    let Some(replay) = self.state.replay.as_mut() else {
                        return;
                    };
                    replay.total = remaining.len();
                    replay.remaining = remaining;
                    replay.name = name;
                    replay.listed = true;
                    self.load_begin(&selection, true);
                }
                Answer::NeedsReconnect => self.state.phase = Phase::Reconnect,
                _ => self.exhausted(),
            },
            Stage::Anonymous => {
                if answer == Answer::NeedsReconnect {
                    return;
                }
                match answer {
                    Answer::Drawn {
                        puzzle: Some(puzzle),
                        ..
                    } => {
                        self.show(puzzle, &selection, false);
                        if let Some(attempt) = self.internal.attempt.as_mut() {
                            attempt.anonymous = true;
                        }
                    }
                    _ => self.exhausted(),
                }
            }
        }
    }

    fn played(&mut self, index: usize, correct: bool, uci: Option<&str>) {
        if self.state.phase != Phase::Ready || index >= MAX_TRIES {
            return;
        }
        let Some(attempt) = self.internal.attempt.as_mut() else {
            return;
        };
        if attempt.tries.len() <= index {
            attempt.tries.resize(index + 1, 0);
        }
        if attempt.tries[index] == 0 {
            attempt.tries[index] = if correct { 1 } else { 2 };
            if let (false, Some(uci)) = (correct, uci) {
                attempt.wrong_moves.push(WrongMove {
                    index: solution_index_of_player_move(index),
                    uci: uci.to_string(),
                });
            }
        }
    }

    fn end_attempt(&mut self) {
        let puzzle = self.state.current.clone();
        let Some(attempt) = self.internal.attempt.as_mut() else {
            return;
        };
        let (Some(facts), Some(puzzle)) = (attempt.verdict.take(), puzzle) else {
            return;
        };
        let count = |score: u8| attempt.tries.iter().filter(|&&t| t == score).count() as u32;
        let verdict = Verdict {
            win: facts.win,
            revealed: facts.revealed,
            hinted: facts.hinted,
            found: count(1),
            wrong: count(2),
            total: facts.total,
        };
        let (mode, retry) = (attempt.mode, attempt.retry);
        let wrong_moves = std::mem::take(&mut attempt.wrong_moves);
        let outcome = classify(&verdict);
        let (found, tried) = moves(outcome, &verdict);
        self.record = Some(AttemptRecord {
            puzzle,
            mode,
            retry,
            win: verdict.win,
            revealed: verdict.revealed,
            hinted: verdict.hinted,
            found: verdict.found,
            wrong: verdict.wrong,
            total: verdict.total,
            day: self.day.to_string(),
            wrong_moves,
        });
        if !retry {
            self.state.session.count(outcome, found, tried);
        }
    }

    fn report_begin(&mut self, win: bool, detail: Option<Detail>, selection: &Selection) {
        let attempt = self.internal.attempt.clone();
        let puzzle = self.state.current.clone();
        let (Some(puzzle), Some(started)) = (puzzle, attempt) else {
            return;
        };
        if self.state.phase != Phase::Ready
            || self.state.attempt_outcome.is_some()
            || started.account != selection.account
            || started.mode != selection.mode
            || started.angle != selection.angle
        {
            return;
        }
        self.state.attempt_outcome = Some(win);
        let detail = detail.unwrap_or_default();
        if let Some(attempt) = self.internal.attempt.as_mut() {
            attempt.verdict = Some(VerdictFacts {
                win,
                revealed: detail.revealed,
                hinted: detail.hinted,
                total: detail.total,
            });
        }
        if self.state.is_retry {
            return;
        }
        if !syncs_to_lichess(self.state, selection) || started.anonymous {
            return;
        }
        let solve = Solve {
            account: started.account.clone(),
            angle: started.angle.clone(),
            id: Some(puzzle.id.clone()),
            win,
            rated: counts_for_rating(started.mode, detail.hinted),
        };
        let mut token = resume(Stage::Solve, self.internal.load_gen, selection);
        token.version = self.internal.session_version;
        token.key = started.key;
        token.win = win;
        token.puzzle_id = Some(puzzle.id);
        self.call = Some(Call {
            request: Request::PuzzleSolve(solve),
            resume: token,
        });
    }

    fn report_settled(&mut self, token: Resume, reply: Reply, now: &Selection) {
        let attempt_current = self
            .internal
            .attempt
            .as_ref()
            .is_some_and(|attempt| attempt.key == token.key);
        let current = token.generation == self.internal.load_gen
            && attempt_current
            && now.account == token.selection.account
            && now.mode == token.selection.mode
            && now.angle == token.selection.angle;
        if !current {
            return;
        }
        let win = token.win;
        let answer = match reply {
            Ok(answer) => answer,
            Err(failure) => {
                self.warn = true;
                self.state.last_report = Some(Report {
                    win,
                    rating_diff: None,
                    failed: Some(failure.message),
                });
                return;
            }
        };
        let rated = token.selection.mode == PuzzleTrainMode::Rated;
        if answer == Answer::NeedsReconnect {
            if rated {
                self.state.phase = Phase::Reconnect;
            }
            self.state.last_report = Some(Report {
                win,
                rating_diff: None,
                failed: Some(crate::said::LICHESS_DID_NOT_ACCEPT_THE_RESULT),
            });
            return;
        }
        let rating_diff = match answer {
            Answer::Solved { rating_diff } => rating_diff,
            _ => None,
        };
        if let Some(diff) = rating_diff {
            if token.version == self.internal.session_version {
                self.state.session.rating_change += diff;
            }
            if let Some(rating) = self.state.rating {
                self.state.rating = Some(rating + diff);
            }
        }
        let same_puzzle = self
            .state
            .current
            .as_ref()
            .is_some_and(|puzzle| Some(&puzzle.id) == token.puzzle_id.as_ref());
        if same_puzzle && rated {
            self.state.last_report = Some(Report {
                win,
                rating_diff,
                failed: None,
            });
        }
    }

    fn finish(self) -> Step {
        Step {
            call: self.call,
            record: self.record,
            warn: self.warn,
        }
    }
}

impl Default for PuzzleSession {
    fn default() -> Self {
        Self::new()
    }
}

impl PuzzleSession {
    pub fn new() -> PuzzleSession {
        PuzzleSession {
            state: initial_state(),
            internal: Internal::default(),
        }
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn phase(&self) -> Phase {
        self.state.phase
    }

    pub fn current(&self) -> Option<&Puzzle> {
        self.state.current.as_ref()
    }

    pub fn puzzle_key(&self) -> u64 {
        self.state.puzzle_key
    }

    fn step(&mut self, day: &str, body: impl FnOnce(&mut Session)) -> Step {
        let mut session = Session {
            state: &mut self.state,
            internal: &mut self.internal,
            call: None,
            record: None,
            warn: false,
            day,
        };
        body(&mut session);
        session.finish()
    }

    pub fn invalidate(&mut self, day: &str) -> Step {
        self.step(day, |session| session.invalidate())
    }

    pub fn load_begin(&mut self, selection: &Selection, online: bool, day: &str) -> Step {
        let selection = &effective(&mut self.state, selection);
        self.step(day, |session| session.load_begin(selection, online))
    }

    pub fn start_replay(
        &mut self,
        days: u32,
        theme: &str,
        selection: &Selection,
        online: bool,
        day: &str,
    ) -> Step {
        self.state.replay = Some(Replay {
            days,
            theme: theme.to_string(),
            name: String::new(),
            remaining: Vec::new(),
            total: 0,
            listed: false,
            base: selection.clone(),
        });
        self.load_begin(selection, online, day)
    }

    pub fn stop_replay(&mut self, day: &str) -> Step {
        self.state.replay = None;
        self.invalidate(day)
    }

    pub fn replay(&self) -> Option<&Replay> {
        self.state.replay.as_ref()
    }

    pub fn load_settled(
        &mut self,
        resume: Resume,
        reply: Reply,
        selection: &Selection,
        day: &str,
    ) -> Step {
        let selection = &effective(&mut self.state, selection);
        self.step(day, |session| {
            session.load_settled(resume, reply, selection)
        })
    }

    pub fn retry(&mut self, puzzle: Puzzle, selection: &Selection, day: &str) -> Step {
        let selection = &effective(&mut self.state, selection);
        self.step(day, |session| session.retry(puzzle, selection))
    }

    pub fn show(&mut self, puzzle: Puzzle, selection: &Selection, day: &str) -> Step {
        let selection = &effective(&mut self.state, selection);
        self.step(day, |session| {
            session.internal.load_gen += 1;
            session.show(puzzle, selection, false);
        })
    }

    pub fn report_begin(
        &mut self,
        win: bool,
        detail: Option<Detail>,
        selection: &Selection,
    ) -> Step {
        let selection = &effective(&mut self.state, selection);
        self.step("", |session| session.report_begin(win, detail, selection))
    }

    pub fn played(&mut self, index: usize, correct: bool, uci: Option<&str>) -> Step {
        self.step("", |session| session.played(index, correct, uci))
    }

    pub fn end(&mut self, day: &str) -> Step {
        self.step(day, |session| session.end_attempt())
    }

    pub fn report_settled(&mut self, resume: Resume, reply: Reply, selection: &Selection) -> Step {
        let selection = &effective(&mut self.state, selection);
        self.step("", |session| {
            session.report_settled(resume, reply, selection)
        })
    }

    pub fn reset_session(&mut self) -> Step {
        self.step("", |session| {
            session.internal.session_version += 1;
            session.state.session = Tally::default();
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn selection() -> Selection {
        Selection {
            account: String::new(),
            angle: "mix".into(),
            difficulty: PuzzleDifficulty::Normal,
            color: PuzzleColor::Random,
            mode: PuzzleTrainMode::Offline,
        }
    }

    fn puzzle(id: &str) -> Puzzle {
        serde_json::from_value(json!({
            "id": id,
            "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "solution": ["e2e4", "e7e5"],
            "rating": 1500,
            "themes": ["mix"],
            "plays": 1,
        }))
        .unwrap()
    }

    #[test]
    fn a_retry_marks_only_its_own_attempt() {
        let mut session = PuzzleSession::new();
        session.retry(puzzle("old"), &selection(), "");
        assert!(session.state().is_retry);
        session.show(puzzle("new"), &selection(), "");
        assert!(!session.state().is_retry);
        assert!(session.internal.attempt.as_ref().is_some_and(|a| !a.retry));
    }

    #[test]
    fn a_shown_puzzle_is_not_replaced_by_an_earlier_load() {
        let mut session = PuzzleSession::new();
        let call = session.load_begin(&selection(), true, "").call.unwrap();
        session.show(puzzle("chosen"), &selection(), "");
        let late = Ok(Answer::Local(vec![puzzle("loaded")]));
        session.load_settled(call.resume, late, &selection(), "");
        assert_eq!(session.state().current.as_ref().unwrap().id, "chosen");
    }

    #[test]
    fn a_session_reports_the_puzzle_shown() {
        let mut session = PuzzleSession::new();
        assert_eq!(session.current(), None);
        let first = session.puzzle_key();
        session.show(puzzle("one"), &selection(), "");
        assert_eq!(session.phase(), Phase::Ready);
        assert_eq!(session.current().map(|p| p.id.as_str()), Some("one"));
        session.show(puzzle("two"), &selection(), "");
        assert_eq!(session.current().map(|p| p.id.as_str()), Some("two"));
        assert_eq!(session.puzzle_key(), first + 2);
        let call = session.load_begin(&selection(), true, "").call.unwrap();
        assert_eq!(session.phase(), Phase::Loading);
        session.load_settled(call.resume, Ok(Answer::Local(Vec::new())), &selection(), "");
        assert_eq!(session.phase(), Phase::Exhausted);
    }

    #[test]
    fn a_missing_database_is_told_by_its_kind_not_its_words() {
        let failed = |message: &str, kind| {
            let message = Said::data(message);
            let mut session = PuzzleSession::new();
            let call = session.load_begin(&selection(), true, "").call.unwrap();
            let failure = Failure { message, kind };
            session.load_settled(call.resume, Err(failure), &selection(), "");
            session.phase()
        };
        let missing = Some(ErrorKind::NoPuzzleDatabase);
        assert_eq!(failed("No puzzles here yet.", missing), Phase::NoDatabase);
        assert_eq!(
            failed("Download the puzzle database first.", None),
            Phase::Error
        );
    }

    #[test]
    fn a_reply_settles_only_the_call_of_its_stage() {
        let names = [Stage::Offline, Stage::Draw, Stage::Anonymous, Stage::Solve].map(|stage| {
            serde_json::to_value(resume(stage, 0, &selection())).unwrap()["stage"].clone()
        });
        assert_eq!(
            names,
            ["offline", "draw", "anonymous", "solve"].map(|name| json!(name))
        );
        let mut session = PuzzleSession::new();
        session.show(puzzle("shown"), &selection(), "");
        let token = resume(Stage::Solve, session.internal.load_gen, &selection());
        let drawn = Answer::Drawn {
            puzzle: Some(puzzle("other")),
            rating: None,
        };
        session.load_settled(token, Ok(drawn), &selection(), "");
        assert_eq!(session.current().map(|p| p.id.as_str()), Some("shown"));
    }

    fn signed_in(mode: PuzzleTrainMode) -> Selection {
        Selection {
            account: "alice".into(),
            mode,
            ..selection()
        }
    }

    #[test]
    fn a_replay_plays_the_failed_puzzles_one_by_one() {
        let chosen = signed_in(PuzzleTrainMode::Rated);
        let mut session = PuzzleSession::new();
        let call = session
            .start_replay(30, "fork", &chosen, true, "")
            .call
            .unwrap();
        assert_eq!(
            call.request,
            Request::PuzzleReplay(ReplayQuery {
                account: "alice".into(),
                days: 30,
                theme: "fork".into(),
            })
        );
        let listed = Ok(Answer::Replay {
            remaining: vec!["one".into(), "two".into()],
            name: "Fork".into(),
        });
        let call = session
            .load_settled(call.resume, listed, &chosen, "")
            .call
            .unwrap();
        assert_eq!(call.request, Request::PuzzleById("one".into()));
        let drawn = Ok(Answer::Drawn {
            puzzle: Some(puzzle("one")),
            rating: None,
        });
        session.load_settled(call.resume, drawn, &chosen, "");
        assert_eq!(session.current().map(|p| p.id.as_str()), Some("one"));
        let replay = session.replay().unwrap();
        assert_eq!((replay.remaining.len(), replay.total), (1, 2));
        let solve = session.report_begin(true, None, &chosen).call.unwrap();
        let Request::PuzzleSolve(solve) = solve.request else {
            panic!("a result for Lichess");
        };
        assert_eq!(
            (solve.angle.as_str(), solve.id.as_deref()),
            ("fork", Some("one"))
        );
        assert!(solve.rated);
        let call = session.load_begin(&chosen, true, "").call.unwrap();
        assert_eq!(call.request, Request::PuzzleById("two".into()));
        let drawn = Ok(Answer::Drawn {
            puzzle: Some(puzzle("two")),
            rating: None,
        });
        session.load_settled(call.resume, drawn, &chosen, "");
        assert!(session.load_begin(&chosen, true, "").call.is_none());
        assert_eq!(session.phase(), Phase::Exhausted);
        assert!(session.replay().is_some(), "the page says they are done");
    }

    #[test]
    fn another_choice_ends_a_replay() {
        let chosen = signed_in(PuzzleTrainMode::Practice);
        let mut session = PuzzleSession::new();
        let call = session
            .start_replay(30, "fork", &chosen, true, "")
            .call
            .unwrap();
        let harder = Selection {
            difficulty: PuzzleDifficulty::Harder,
            ..chosen.clone()
        };
        let late = Ok(Answer::Replay {
            remaining: vec!["one".into()],
            name: "Fork".into(),
        });
        assert!(
            session
                .load_settled(call.resume, late, &harder, "")
                .call
                .is_none()
        );
        assert!(session.replay().is_none());
        let call = session.load_begin(&harder, true, "").call.unwrap();
        assert!(matches!(call.request, Request::PuzzleNext(_)));
    }

    #[test]
    fn a_replay_sends_results_unrated_when_offline_was_chosen() {
        let chosen = signed_in(PuzzleTrainMode::Offline);
        let mut session = PuzzleSession::new();
        let call = session
            .start_replay(7, "mix", &chosen, true, "")
            .call
            .unwrap();
        let listed = Ok(Answer::Replay {
            remaining: vec!["one".into()],
            name: "Healthy mix".into(),
        });
        let call = session
            .load_settled(call.resume, listed, &chosen, "")
            .call
            .unwrap();
        let drawn = Ok(Answer::Drawn {
            puzzle: Some(puzzle("one")),
            rating: None,
        });
        session.load_settled(call.resume, drawn, &chosen, "");
        let solve = session.report_begin(false, None, &chosen).call.unwrap();
        let Request::PuzzleSolve(solve) = solve.request else {
            panic!("a result for Lichess");
        };
        assert!(!solve.rated);
        let mut session = PuzzleSession::new();
        let call = session
            .start_replay(7, "mix", &chosen, true, "")
            .call
            .unwrap();
        session.load_settled(call.resume, Ok(Answer::NeedsReconnect), &chosen, "");
        assert_eq!(session.phase(), Phase::Reconnect);
    }

    #[test]
    fn a_hint_takes_an_attempt_off_the_rating() {
        assert!(counts_for_rating(PuzzleTrainMode::Rated, false));
        assert!(!counts_for_rating(PuzzleTrainMode::Rated, true));
        assert!(!counts_for_rating(PuzzleTrainMode::Practice, false));
        assert!(!counts_for_rating(PuzzleTrainMode::Offline, false));
    }

    #[test]
    fn a_selection_reads_and_writes_its_old_strings() {
        let old = json!({
            "account": "alice", "angle": "fork",
            "difficulty": "hardest", "color": "black", "mode": "rated",
        });
        let read: Selection = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(
            (read.difficulty, read.color, read.mode),
            (
                PuzzleDifficulty::Hardest,
                PuzzleColor::Black,
                PuzzleTrainMode::Rated
            )
        );
        assert_eq!(serde_json::to_value(&read).unwrap(), old);
        let unknown = json!({
            "account": "", "angle": "mix",
            "difficulty": "tough", "color": "random", "mode": "practice",
        });
        assert!(serde_json::from_value::<Selection>(unknown).is_err());
    }

    #[test]
    fn a_draw_names_the_side_only_when_one_was_chosen() {
        let drawn = |color| {
            let selection = Selection {
                color,
                ..signed_in(PuzzleTrainMode::Practice)
            };
            let Request::PuzzleNext(draw) = draw_args("alice", &selection) else {
                panic!("a draw");
            };
            serde_json::to_value(draw).unwrap()
        };
        assert_eq!(
            drawn(PuzzleColor::Random),
            json!({ "account": "alice", "angle": "mix", "difficulty": "normal" })
        );
        assert_eq!(drawn(PuzzleColor::White)["color"], json!("white"));
        assert_eq!(drawn(PuzzleColor::Black)["color"], json!("black"));
    }

    #[test]
    fn a_move_is_scored_only_while_a_puzzle_is_shown() {
        let tries =
            |session: &PuzzleSession| session.internal.attempt.as_ref().unwrap().tries.len();
        let mut session = PuzzleSession::new();
        session.show(puzzle("one"), &selection(), "");
        session.played(MAX_TRIES, false, Some("e2e4"));
        assert_eq!(tries(&session), 0);
        session.played(0, true, None);
        assert_eq!(tries(&session), 1);
        session.state.phase = Phase::Exhausted;
        session.played(1, false, Some("e2e4"));
        assert_eq!(tries(&session), 1);
    }

    #[test]
    fn a_result_that_answers_after_a_reset_is_shown_but_not_tallied() {
        let rated = signed_in(PuzzleTrainMode::Rated);
        let mut session = PuzzleSession::new();
        session.show(puzzle("first"), &rated, "");
        session.state.rating = Some(1500.0);
        let sent = session.report_begin(true, None, &rated);
        let call = sent.call.expect("a rated result is sent to Lichess");
        session.reset_session();
        let late = Ok(Answer::Solved {
            rating_diff: Some(12.0),
        });
        session.report_settled(call.resume, late, &rated);
        let state = session.state();
        let report = state.last_report.as_ref().expect("the answer");
        assert_eq!(report.rating_diff, Some(12.0));
        assert_eq!(state.rating, Some(1512.0));
        assert_eq!(state.session.rating_change, 0.0);
    }

    #[test]
    fn a_result_that_answers_after_the_puzzle_was_skipped_scores_nothing() {
        let rated = signed_in(PuzzleTrainMode::Rated);
        let mut session = PuzzleSession::new();
        session.show(puzzle("first"), &rated, "");
        let sent = session.report_begin(true, None, &rated);
        let call = sent.call.expect("a rated result is sent to Lichess");
        session.show(puzzle("second"), &rated, "");
        let late = Ok(Answer::Solved {
            rating_diff: Some(12.0),
        });
        let step = session.report_settled(call.resume, late, &rated);
        assert!(step.record.is_none());
        assert!(step.call.is_none());
        assert!(
            session
                .state()
                .last_report
                .as_ref()
                .is_none_or(|report| report.rating_diff.is_none()),
            "the second puzzle shows no score from the first"
        );
        assert_eq!(session.current().map(|p| p.id.as_str()), Some("second"));
    }
}
