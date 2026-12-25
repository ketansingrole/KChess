use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shakmaty::Color;

use super::computer::{ComputerGame, Effect, Runtime, SearchOptions, State};
use super::{Board, Host, Refusal};
use crate::training::guess::{self, Eval, Flaw};
use crate::variant::{Setup, Variant};

pub(crate) const MOVETIME: f64 = 1000.;

const BEST_LOSS: u32 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Rating {
    Best,
    Good,
    Inaccuracy,
    Mistake,
    Blunder,
}

impl Rating {
    pub fn label(self) -> crate::said::Said {
        match self {
            Rating::Best => crate::said::BEST_MOVE,
            Rating::Good => crate::said::GOOD_MOVE,
            Rating::Inaccuracy => crate::said::INACCURACY,
            Rating::Mistake => crate::said::MISTAKE,
            Rating::Blunder => crate::said::BLUNDER,
        }
    }

    pub fn classification(self) -> &'static str {
        match self {
            Rating::Best => "best",
            Rating::Good => "good",
            Rating::Inaccuracy => "inaccuracy",
            Rating::Mistake => "mistake",
            Rating::Blunder => "blunder",
        }
    }

    pub fn went_wrong(self) -> bool {
        matches!(self, Rating::Mistake | Rating::Blunder)
    }
}

pub(crate) fn rate(played: &str, best_move: &str, best: Eval, after: Eval) -> Rating {
    if played == best_move {
        return Rating::Best;
    }
    match guess::flaw(best, after) {
        Some(Flaw::Blunder) => Rating::Blunder,
        Some(Flaw::Mistake) => Rating::Mistake,
        Some(Flaw::Inaccuracy) => Rating::Inaccuracy,
        None if guess::loss(best, after) <= BEST_LOSS => Rating::Best,
        None => Rating::Good,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Look,
    Reply,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub kind: Kind,
    pub epoch: u64,
    pub moves: Vec<String>,
    pub options: SearchOptions,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub uci: String,
    pub score: Option<Eval>,
}

#[derive(Clone, Debug)]
pub struct Practice {
    game: ComputerGame,
    start: usize,
    looked: BTreeMap<usize, Line>,
    ratings: BTreeMap<usize, Rating>,
    after: BTreeMap<usize, Eval>,
    epoch: u64,
    looking: Option<(u64, usize)>,
    failed: bool,
}

impl Practice {
    pub fn new(setup: Setup, moves: Vec<String>, host: &Host) -> Result<Practice, Refusal> {
        if !setup.variant.standard_rules() {
            return Err(Refusal::VariantNotPractised);
        }
        if Board::new(setup.clone(), moves.clone())?.sans().len() != moves.len() {
            return Err(Refusal::PracticeLineUnplayable);
        }
        let state = State {
            ply: moves.len(),
            moves,
            level: crate::misc::constants::EngineLevel::Max,
            color: Color::White,
            resigned: false,
            setup,
            clock: None,
            times: None,
            flagged: None,
            thinking: false,
            epoch: 0,
            sparring: None,
            people: None,
        };
        let mut game = ComputerGame::new(state, Runtime::start(host))?;
        let turn = game.board().turn();
        game.set_color(turn);
        Ok(Practice {
            start: game.moves().len(),
            game,
            looked: BTreeMap::new(),
            ratings: BTreeMap::new(),
            after: BTreeMap::new(),
            epoch: 0,
            looking: None,
            failed: false,
        })
    }

    pub fn game(&self) -> &ComputerGame {
        &self.game
    }

    pub(crate) fn setup(&self) -> &Setup {
        self.game.setup()
    }

    pub fn moves(&self) -> &[String] {
        self.game.moves()
    }

    pub fn color(&self) -> Color {
        self.game.color()
    }

    pub fn busy(&self) -> bool {
        self.game.thinking() || self.looking.is_some()
    }

    pub fn engine_turn(&self) -> bool {
        !self.game.over() && self.game.board().turn() != self.game.color()
    }

    pub fn rating(&self, index: usize) -> Option<Rating> {
        self.ratings.get(&index).copied()
    }

    pub fn last_move(&self) -> Option<(usize, Option<Rating>)> {
        let board = self.game.board();
        let index = (self.start..self.moves().len())
            .rev()
            .find(|&index| board.turn_after(index) == self.color())?;
        Some((index, self.rating(index)))
    }

    pub fn best_at(&self, index: usize) -> Option<&str> {
        self.looked.get(&index).map(|line| line.uci.as_str())
    }

    pub fn hint(&self) -> Option<&str> {
        if self.engine_turn() || self.game.over() {
            return None;
        }
        self.best_at(self.moves().len())
    }

    pub fn next(&mut self, host: &Host) -> Option<Request> {
        if self.busy() || self.failed || self.game.over() || !host.ready || !host.allowed {
            return None;
        }
        if self.engine_turn() {
            return self.game.search_start(host).map(|request| Request {
                kind: Kind::Reply,
                epoch: request.epoch,
                moves: request.moves,
                options: SearchOptions {
                    movetime: Some(MOVETIME),
                    ..request.options
                },
            });
        }
        let count = self.moves().len();
        if self.looked.contains_key(&count) {
            return None;
        }
        self.looking = Some((self.epoch, count));
        Some(Request {
            kind: Kind::Look,
            epoch: self.epoch,
            moves: self.moves().to_vec(),
            options: self.options(),
        })
    }

    fn options(&self) -> SearchOptions {
        let setup = self.setup();
        SearchOptions {
            fen: (!setup.is_standard_start()).then(|| setup.fen.clone()),
            chess960: setup.variant == Variant::Chess960,
            variant: None,
            movetime: Some(MOVETIME),
        }
    }

    fn wanted_look(&self, request: &Request) -> bool {
        self.looking == Some((request.epoch, request.moves.len())) && request.epoch == self.epoch
    }

    pub fn answer(&mut self, request: &Request, line: Line, host: &Host) -> Vec<Effect> {
        match request.kind {
            Kind::Look => {
                if self.wanted_look(request) {
                    self.looking = None;
                    let count = request.moves.len();
                    self.looked.insert(count, line);
                    self.rate_at(count);
                }
                Vec::new()
            }
            Kind::Reply => {
                let count = request.moves.len();
                let current = request.epoch == self.game.state().epoch
                    && count == self.moves().len()
                    && !self.game.over();
                if current && let (Some(index), Some(score)) = (count.checked_sub(1), line.score) {
                    let for_player = score.for_side(false);
                    self.after.insert(index, for_player);
                    self.rate_at(index);
                }
                let effects = self.game.reply(request.epoch, count, &line.uci, host);
                self.game.search_end(request.epoch);
                effects
            }
        }
    }

    pub fn failed_search(&mut self, request: &Request) -> Vec<Effect> {
        match request.kind {
            Kind::Look => {
                if !self.wanted_look(request) {
                    return vec![Effect::Cancelled];
                }
                self.looking = None;
                self.failed = true;
                vec![Effect::Failed]
            }
            Kind::Reply => {
                let effect = self.game.failure(request.epoch);
                self.game.search_end(request.epoch);
                self.failed |= effect == Effect::Failed;
                vec![effect]
            }
        }
    }

    fn rate_at(&mut self, index: usize) {
        let (Some(look), Some(after)) = (self.looked.get(&index), self.after.get(&index)) else {
            return;
        };
        let (Some(best), Some(played)) = (look.score, self.moves().get(index)) else {
            return;
        };
        let rating = rate(played, &look.uci, best, *after);
        self.ratings.insert(index, rating);
    }

    pub fn play(&mut self, uci: &str, host: &Host) -> (bool, Vec<Effect>) {
        let (played, mut effects) = self.game.play(uci, host);
        if !played {
            return (false, effects);
        }
        let index = self.moves().len() - 1;
        if self.game.over() {
            effects.retain(|effect| *effect != Effect::ComputerTurn);
            if self.game.winner() == Some(self.color()) {
                self.ratings.insert(index, Rating::Best);
            } else {
                self.after.insert(index, Eval::Cp(0));
                self.rate_at(index);
            }
        }
        (true, effects)
    }

    pub fn takeback(&mut self, host: &Host) -> Vec<Effect> {
        if self.last_move().is_none() {
            return Vec::new();
        }
        let mut effects = self.game.takeback(host);
        if effects.is_empty() {
            return effects;
        }
        self.epoch += 1;
        self.looking = None;
        self.failed = false;
        let count = self.moves().len();
        self.ratings.retain(|index, _| *index < count);
        self.after.retain(|index, _| *index < count);
        self.looked.retain(|index, _| *index <= count);
        effects.retain(|effect| *effect != Effect::ComputerTurn || self.engine_turn());
        effects
    }

    pub fn stop(self) -> Vec<Effect> {
        if self.busy() {
            vec![Effect::StopEngine]
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> Host {
        Host {
            now: 0.,
            allowed: true,
            ready: true,
        }
    }

    fn line(uci: &str, cp: i32) -> Line {
        Line {
            uci: uci.into(),
            score: Some(Eval::Cp(cp)),
        }
    }

    #[test]
    fn moves_are_rated_against_the_engines_best() {
        let even = Eval::Cp(30);
        assert_eq!(rate("e2e4", "e2e4", even, Eval::Cp(-500)), Rating::Best);
        assert_eq!(rate("d2d4", "e2e4", even, Eval::Cp(20)), Rating::Best);
        assert_eq!(rate("g1f3", "e2e4", even, Eval::Cp(-20)), Rating::Good);
        assert_eq!(
            rate("b1c3", "e2e4", even, Eval::Cp(-40)),
            Rating::Inaccuracy
        );
        assert_eq!(rate("a2a4", "e2e4", even, Eval::Cp(-100)), Rating::Mistake);
        assert_eq!(rate("f2f3", "e2e4", even, Eval::Mate(-2)), Rating::Blunder);
        assert!(Rating::Mistake.went_wrong() && !Rating::Inaccuracy.went_wrong());
    }

    #[test]
    fn a_line_with_an_illegal_move_is_refused() {
        let moves = ["e2e4", "e7e5", "e2e5"].map(String::from).to_vec();
        assert!(Practice::new(Setup::standard(), moves, &host()).is_err());
    }

    #[test]
    fn mate_is_the_best_move_and_ends_the_game() {
        let fen = "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1";
        let mut practice = Practice::new(Setup::standard_at(fen), Vec::new(), &host()).unwrap();
        let look = practice.next(&host()).unwrap();
        practice.answer(&look, line("a1a8", 1000), &host());
        let (played, effects) = practice.play("a1a8", &host());
        assert!(played);
        assert!(!effects.contains(&Effect::ComputerTurn));
        assert_eq!(practice.rating(0), Some(Rating::Best));
        assert_eq!(practice.next(&host()), None);
    }
}
