use kchess_contracts::types::Puzzle;
use kchess_domain::training::rush::{RushConfig, RushEnd, RushState};

use crate::controller::{Controller, Outcome, Revision, SessionId, Verdict};

const LOW_TIME_MS: f64 = 10_000.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RushInput {
    Begin,
    Moved { correct: bool },
    Done { solved: bool },
    Next { after: usize },
    Skip,
    Tick,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RushContext {
    pub now: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RushEffect {
    Show(Box<Puzzle>),
    Pause { after: usize, solved: bool },
    Bonus(f64),
    LowTime,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RushRefusal {
    Over,
    BetweenPuzzles,
    NoSkipsLeft,
}

pub struct RushController {
    session: SessionId,
    revision: Revision,
    config: RushConfig,
    ladder: Vec<Puzzle>,
    index: usize,
    state: RushState,
    between: bool,
    warned: bool,
    started: f64,
    charged_to: f64,
    ended: Option<f64>,
}

impl RushController {
    pub fn new(
        session: SessionId,
        config: RushConfig,
        ladder: Vec<Puzzle>,
        now: f64,
    ) -> RushController {
        RushController {
            session,
            revision: Revision::FIRST,
            state: RushState::new(&config),
            config,
            ladder,
            index: 0,
            between: false,
            warned: false,
            started: now,
            charged_to: now,
            ended: None,
        }
    }

    pub fn state(&self) -> &RushState {
        &self.state
    }

    pub fn puzzle(&self) -> Option<&Puzzle> {
        self.ladder.get(self.index)
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn between_puzzles(&self) -> bool {
        self.between
    }

    pub fn over(&self) -> bool {
        self.state.over.is_some()
    }

    pub fn can_skip(&self) -> bool {
        !self.over() && !self.between && self.state.skips_left > 0.
    }

    pub fn elapsed(&self) -> f64 {
        self.ended.unwrap_or(self.charged_to) - self.started
    }

    fn charge(&mut self, now: f64) -> Vec<RushEffect> {
        let now = now.max(self.charged_to);
        self.state.tick(now - self.charged_to);
        self.charged_to = now;
        let low = self
            .state
            .time_left_ms
            .is_some_and(|left| left > 0. && left < LOW_TIME_MS);
        if low && !self.warned {
            self.warned = true;
            return vec![RushEffect::LowTime];
        }
        Vec::new()
    }

    fn next(&mut self) -> Option<RushEffect> {
        self.between = false;
        self.index += 1;
        if self.index >= self.ladder.len() {
            self.state.finish(RushEnd::Complete);
        }
        self.show()
    }

    fn show(&self) -> Option<RushEffect> {
        self.puzzle()
            .cloned()
            .map(|puzzle| RushEffect::Show(Box::new(puzzle)))
    }

    fn act(&mut self, input: RushInput, now: f64) -> Result<Vec<RushEffect>, RushRefusal> {
        if self.over() {
            return Err(RushRefusal::Over);
        }
        match input {
            RushInput::Next { after } if !self.between || after != self.index => {
                return Err(RushRefusal::BetweenPuzzles);
            }
            RushInput::Moved { .. } | RushInput::Done { .. } | RushInput::Skip if self.between => {
                return Err(RushRefusal::BetweenPuzzles);
            }
            RushInput::Skip if self.state.skips_left <= 0. => {
                return Err(RushRefusal::NoSkipsLeft);
            }
            _ => {}
        }
        let mut effects = self.charge(now);
        if self.over() {
            return Ok(effects);
        }
        match input {
            RushInput::Begin => effects.extend(self.show()),
            RushInput::Moved { correct: true } => {
                let bonus = self.state.correct_move(&self.config);
                if bonus > 0. {
                    effects.push(RushEffect::Bonus(bonus));
                }
            }
            RushInput::Moved { correct: false } => self.state.mistake(&self.config),
            RushInput::Done { solved } => {
                if solved && let Some(rating) = self.puzzle().map(|puzzle| puzzle.rating) {
                    self.state.puzzle_solved(rating);
                }
                self.between = true;
                effects.push(RushEffect::Pause {
                    after: self.index,
                    solved,
                });
            }
            RushInput::Next { .. } => effects.extend(self.next()),
            RushInput::Skip => {
                self.state.skip();
                effects.extend(self.next());
            }
            RushInput::Tick => {}
            RushInput::End => self.state.finish(RushEnd::Ended),
        }
        Ok(effects)
    }
}

impl Controller for RushController {
    type Input = RushInput;
    type Context = RushContext;
    type Effect = RushEffect;
    type Refusal = RushRefusal;

    fn session(&self) -> SessionId {
        self.session
    }

    fn revision(&self) -> Revision {
        self.revision
    }

    fn step(
        &mut self,
        input: RushInput,
        context: &RushContext,
    ) -> Outcome<RushEffect, RushRefusal> {
        let mut effects = match self.act(input, context.now) {
            Ok(effects) => effects,
            Err(refusal) => {
                return Outcome::issued(
                    self.session,
                    self.revision,
                    Verdict::Refused(refusal),
                    Vec::new(),
                );
            }
        };
        if self.over() {
            self.ended = Some(self.charged_to);
            effects.push(RushEffect::Ended);
        }
        self.revision = self.revision.next();
        Outcome::issued(self.session, self.revision, Verdict::Applied, effects)
    }
}

#[cfg(test)]
mod tests;
