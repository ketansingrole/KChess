use kchess_contracts::check::{Bounded, Fen, Moves};
use kchess_contracts::types::{
    BestMoveOptions, LookupOptions, LookupOptionsFields, PositionLookup, PositionLookupKind, Speed,
};
use kchess_contracts::{CoreError, calls};
use kchess_domain::games::computer::{self, ComputerGame, Effect, Opponent, SearchRequest};
use kchess_domain::games::turns::{Source, Turns};
use kchess_domain::games::{Clock, Host, human};
use kchess_domain::misc::constants::EngineLevel;
use kchess_domain::refusal::Refusal;
use kchess_domain::replay::replay_setup;
use kchess_domain::variant::Setup;
use shakmaty::Color;

use crate::controller::{Controller, Outcome, Revision, SessionId, Verdict};

#[derive(Clone, Debug, PartialEq)]
pub struct NewGame {
    pub setup: Setup,
    pub clock: Option<Clock>,
    pub color: Color,
    pub level: EngineLevel,
    pub opponent: Opponent,
}

impl NewGame {
    pub fn like(game: &ComputerGame) -> NewGame {
        NewGame {
            setup: game.setup().clone(),
            clock: game.clock(),
            color: game.color(),
            level: game.level(),
            opponent: game.opponent(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Search {
    pub request: SearchRequest,
    pub source: Source,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    Lookup(Result<calls::PositionLookup, CoreError>),
    Human(Result<calls::HumanMove, CoreError>),
    Engine(Result<calls::BestMove, CoreError>),
}

impl Search {
    pub fn asked(&self, game: &ComputerGame) -> Asked {
        let moves = || Moves::new(self.request.moves.clone());
        let options = || BestMoveOptions::new((&self.request.options).into()).map(Some);
        match &self.source {
            Source::Games(sparring) => Asked::Lookup(self.lookup(
                game,
                PositionLookupKind::Database,
                LookupOptionsFields {
                    database: Some(sparring.database.clone()),
                    player: Some(sparring.player.clone()),
                    color: Some(!game.color()),
                    ..LookupOptionsFields::default()
                },
            )),
            Source::Explorer(band) => Asked::Lookup(self.lookup(
                game,
                PositionLookupKind::Opening,
                LookupOptionsFields {
                    speeds: Some(vec![Speed::Blitz, Speed::Rapid, Speed::Classical]),
                    ratings: Some(vec![*band]),
                    ..LookupOptionsFields::default()
                },
            )),
            Source::Human(band) => Asked::Human(calls::build(|| {
                Ok(calls::HumanMove {
                    moves: moves()?,
                    rating: Bounded::new(u64::from(*band))?,
                    options: options()?,
                })
            })),
            Source::Engine => Asked::Engine(calls::build(|| {
                Ok(calls::BestMove {
                    moves: moves()?,
                    level: self.request.level,
                    options: options()?,
                })
            })),
        }
    }

    fn lookup(
        &self,
        game: &ComputerGame,
        kind: PositionLookupKind,
        options: LookupOptionsFields,
    ) -> Result<calls::PositionLookup, CoreError> {
        let setup = game.setup();
        let fen = replay_setup(setup.variant, &setup.fen, &self.request.moves)
            .map(|replay| replay.fen)
            .unwrap_or_default();
        Ok(calls::PositionLookup {
            kind,
            fen: Fen::new(fen)?,
            options: Some(LookupOptions::new(options)?),
        })
    }

    pub fn found(&self, found: Option<PositionLookup>) -> Answer {
        match (&self.source, found) {
            (Source::Explorer(_), None) => Answer::Unavailable,
            (_, found) => Answer::Played(found.map(played_counts).unwrap_or_default()),
        }
    }
}

const SHORTEST_SEARCH_MS: f64 = 50.0;

pub fn search_that_opens_the_engine(game: &ComputerGame) -> Result<calls::BestMove, CoreError> {
    let options = game.search_options(Some(SHORTEST_SEARCH_MS));
    calls::build(|| {
        Ok(calls::BestMove {
            moves: Moves::new(game.moves().to_vec())?,
            level: game.level(),
            options: Some(BestMoveOptions::new((&options).into())?),
        })
    })
}

fn played_counts(lookup: PositionLookup) -> Vec<(String, u64)> {
    lookup
        .saved
        .moves
        .into_iter()
        .map(|played| {
            let games = [played.white, played.draws, played.black]
                .into_iter()
                .flatten()
                .sum::<i64>();
            (played.uci, u64::try_from(games).unwrap_or(0))
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Move(String),
    Played(Vec<(String, u64)>),
    Unavailable,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ComputerInput {
    Start(Box<NewGame>),
    Restart { color: Color },
    Move(String),
    Answered { search: Box<Search>, answer: Answer },
    Takeback,
    Redo,
    Resign,
    ShowPly(usize),
    SetLevel(EngineLevel),
    Tick,
    Availability,
    EngineMissing,
    TryAgain,
    Resumed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ComputerContext {
    pub host: Host,
    pub open: bool,
    pub roll: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ComputerEffect {
    Search(Box<Search>),
    StopEngine,
    Moved { san: String, computer: bool },
    LowTime,
    CheckEngine,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ComputerRefusal {
    NotOpen,
    Move,
    Setup(Refusal),
}

pub struct ComputerController {
    session: SessionId,
    revision: Revision,
    game: ComputerGame,
    turns: Turns,
}

type Acted = Result<Vec<ComputerEffect>, ComputerRefusal>;

impl ComputerController {
    pub fn new(session: SessionId, game: ComputerGame) -> ComputerController {
        ComputerController {
            session,
            revision: Revision::FIRST,
            game,
            turns: Turns::default(),
        }
    }

    pub fn game(&self) -> &ComputerGame {
        &self.game
    }

    pub fn stalled(&self) -> bool {
        self.turns.stalled()
    }

    pub fn out_of_their_games(&self) -> Option<bool> {
        self.game.opponent().sparring()?;
        Some(self.turns.out_of_their_games(self.game.moves().len()))
    }

    pub fn waits_for(&self, search: &Search) -> bool {
        self.game.thinking()
            && search.request.epoch == self.game.state().epoch
            && search.request.count == self.game.moves().len()
    }

    fn act(&mut self, input: ComputerInput, context: &ComputerContext) -> Acted {
        let host = &context.host;
        let effects = match input {
            ComputerInput::Start(chosen) => {
                let chosen = *chosen;
                let kept = (self.game.clone(), self.turns.clone());
                self.game.set_level(chosen.level);
                self.game.set_opponent(chosen.opponent);
                self.game.set_color(chosen.color);
                self.turns.new_game();
                let started = self
                    .game
                    .start(Some(chosen.setup), Some(chosen.clock), host);
                match started {
                    Ok(effects) => effects,
                    Err(refusal) => {
                        (self.game, self.turns) = kept;
                        return Err(ComputerRefusal::Setup(refusal));
                    }
                }
            }
            ComputerInput::Restart { color } => {
                self.game.set_color(color);
                self.turns.new_game();
                self.game
                    .start(None, None, host)
                    .map_err(ComputerRefusal::Setup)?
            }
            ComputerInput::Move(uci) => {
                if !context.open {
                    return Err(ComputerRefusal::NotOpen);
                }
                let (played, effects) = self.game.play(&uci, host);
                if !played && effects.is_empty() {
                    return Err(ComputerRefusal::Move);
                }
                effects
            }
            ComputerInput::Answered { search, answer } => {
                return Ok(self.answered(*search, answer, context));
            }
            ComputerInput::Takeback => self.game.takeback(host),
            ComputerInput::Redo => self.game.redo(host),
            ComputerInput::Resign => self.game.resign(),
            ComputerInput::ShowPly(ply) => {
                self.game.show_ply(ply);
                Vec::new()
            }
            ComputerInput::SetLevel(level) => {
                self.game.set_level(level);
                Vec::new()
            }
            ComputerInput::Tick => self.game.expire(host.now),
            ComputerInput::Availability => {
                let effects = self.game.availability_changed(host);
                return Ok(self.then_search(effects, context));
            }
            ComputerInput::EngineMissing => {
                self.turns.engine_missing();
                Vec::new()
            }
            ComputerInput::TryAgain => {
                self.turns.try_again();
                return Ok(self.then_search(Vec::new(), context));
            }
            ComputerInput::Resumed => return Ok(self.then_search(Vec::new(), context)),
        };
        Ok(self.issue(effects, context))
    }

    fn then_search(
        &mut self,
        effects: Vec<Effect>,
        context: &ComputerContext,
    ) -> Vec<ComputerEffect> {
        let mut issued = self.issue(effects, context);
        issued.extend(self.search(context));
        issued
    }

    fn issue(&mut self, effects: Vec<Effect>, context: &ComputerContext) -> Vec<ComputerEffect> {
        effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::StopEngine => Some(ComputerEffect::StopEngine),
                Effect::ComputerTurn => {
                    self.turns.began();
                    self.search(context)
                }
                Effect::Moved { san, computer } => Some(ComputerEffect::Moved { san, computer }),
                Effect::Flagged => Some(ComputerEffect::LowTime),
                Effect::Failed => {
                    self.turns.failed();
                    Some(ComputerEffect::CheckEngine)
                }
                Effect::Cancelled => None,
            })
            .collect()
    }

    fn search(&mut self, context: &ComputerContext) -> Option<ComputerEffect> {
        if !context.open || self.turns.stalled() {
            return None;
        }
        let request = self.game.search_start(&context.host)?;
        let source = self.turns.source(
            &self.game.opponent(),
            self.game.setup().is_standard_start(),
            request.count,
        );
        Some(ComputerEffect::Search(Box::new(Search { request, source })))
    }

    fn answered(
        &mut self,
        search: Search,
        answer: Answer,
        context: &ComputerContext,
    ) -> Vec<ComputerEffect> {
        if !self.waits_for(&search) {
            return Vec::new();
        }
        let Search { request, source } = search;
        let picked = match answer {
            Answer::Move(uci) => Some(uci),
            Answer::Played(moves) => match source {
                Source::Explorer(_) => human::from_games(&moves, context.roll),
                _ => computer::pick_from_games(&moves, context.roll),
            },
            Answer::Failed => {
                let effects = self.game.search_failed(&request);
                return self.issue(effects, context);
            }
            Answer::Unavailable => {
                let source = match source {
                    Source::Explorer(band) => self.turns.explorer_unavailable(band),
                    _ => self.turns.no_move_found(&source, request.count),
                };
                return vec![ComputerEffect::Search(Box::new(Search { request, source }))];
            }
        };
        let Some(uci) = picked else {
            let source = self.turns.no_move_found(&source, request.count);
            return vec![ComputerEffect::Search(Box::new(Search { request, source }))];
        };
        self.turns.answered();
        let effects = self.game.search_reply(&request, &uci, &context.host);
        self.issue(effects, context)
    }
}

impl Controller for ComputerController {
    type Input = ComputerInput;
    type Context = ComputerContext;
    type Effect = ComputerEffect;
    type Refusal = ComputerRefusal;

    fn session(&self) -> SessionId {
        self.session
    }

    fn revision(&self) -> Revision {
        self.revision
    }

    fn step(
        &mut self,
        input: ComputerInput,
        context: &ComputerContext,
    ) -> Outcome<ComputerEffect, ComputerRefusal> {
        let before = (self.game.state().clone(), self.turns.clone());
        let (verdict, effects) = match self.act(input, context) {
            Err(refusal) => (Verdict::Refused(refusal), Vec::new()),
            Ok(effects)
                if effects.is_empty()
                    && before.0 == *self.game.state()
                    && before.1 == self.turns =>
            {
                (Verdict::Unchanged, effects)
            }
            Ok(effects) => {
                self.revision = self.revision.next();
                (Verdict::Applied, effects)
            }
        };
        Outcome::issued(self.session, self.revision, verdict, effects)
    }
}

#[cfg(test)]
mod tests;
