use serde::{Deserialize, Serialize};
use shakmaty::Color;

use super::archive::Snapshot;
use super::session::ComputerSession;
use super::{Board, Clock, Clocking, Host, Outcome, Refusal, Setup, Times};
use crate::js;
use crate::misc::constants::{EngineLevel, HistoryKind};
use crate::result::GameResult;
use crate::said::{self, Said};
use crate::training::engine_levels;
use crate::variant::Variant;

pub const PLAYER: &str = "You";
pub const EVENT: &str = "Computer game (KChess)";

pub fn players(color: Color, engine: &str) -> (&str, &str) {
    match color {
        Color::White => (PLAYER, engine),
        Color::Black => (engine, PLAYER),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Sparring {
    pub database: String,
    pub player: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Opponent {
    #[default]
    Engine,
    Player(Sparring),
    People(u32),
}

impl Opponent {
    fn of(sparring: Option<Sparring>, people: Option<u32>) -> Opponent {
        match (sparring, people) {
            (Some(sparring), _) => Opponent::Player(sparring),
            (None, Some(band)) if super::human::is_band(band) => Opponent::People(band),
            _ => Opponent::Engine,
        }
    }

    pub fn sparring(&self) -> Option<&Sparring> {
        match self {
            Opponent::Player(sparring) => Some(sparring),
            _ => None,
        }
    }

    pub fn people(&self) -> Option<u32> {
        match self {
            Opponent::People(band) => Some(*band),
            _ => None,
        }
    }

    pub fn name(&self) -> Option<String> {
        match self {
            Opponent::Engine => None,
            Opponent::Player(sparring) => Some(sparring.player.clone()),
            Opponent::People(band) => Some(super::human::name(*band)),
        }
    }
}

pub fn pick_from_games(moves: &[(String, u64)], roll: f64) -> Option<String> {
    let total: u64 = moves.iter().map(|(_, count)| count).sum();
    if total == 0 {
        return None;
    }
    let mut target = (roll.clamp(0.0, 1.0) * total as f64) as u64;
    target = target.min(total - 1);
    for (uci, count) in moves {
        if target < *count {
            return Some(uci.clone());
        }
        target -= count;
    }
    None
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub moves: Vec<String>,
    pub ply: usize,
    pub level: EngineLevel,
    #[serde(with = "crate::color::by_name")]
    #[schemars(with = "crate::color::ColorName")]
    pub color: Color,
    pub resigned: bool,
    pub setup: Setup,
    pub clock: Option<Clock>,
    pub times: Option<Times>,
    #[serde(with = "crate::color::option_by_name")]
    #[schemars(with = "Option<crate::color::ColorName>")]
    pub flagged: Option<Color>,
    pub thinking: bool,
    pub epoch: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sparring: Option<Sparring>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub people: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Runtime {
    pub turn_started: f64,
    pub permitted: bool,
    pub disposed: bool,
}

impl Runtime {
    pub fn start(host: &Host) -> Runtime {
        Runtime {
            turn_started: host.now,
            permitted: host.allowed,
            disposed: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub moves: Option<Vec<String>>,
    pub ply: Option<usize>,
    #[serde(default, deserialize_with = "known_level")]
    pub level: Option<EngineLevel>,
    #[serde(default, with = "crate::color::option_by_name")]
    #[schemars(with = "Option<crate::color::ColorName>")]
    pub color: Option<Color>,
    pub resigned: Option<bool>,
    pub setup: Option<Setup>,
    pub clock: Option<Clock>,
    pub times: Option<Times>,
    #[serde(default, with = "crate::color::option_by_name")]
    #[schemars(with = "Option<crate::color::ColorName>")]
    pub flagged: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sparring: Option<Sparring>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub people: Option<u32>,
}

impl State {
    pub fn from_saved(saved: Saved) -> State {
        let opponent = Opponent::of(saved.sparring, saved.people);
        let mut state = State {
            moves: saved.moves.unwrap_or_default(),
            ply: saved.ply.unwrap_or(0),
            level: saved.level.unwrap_or(EngineLevel::Club),
            color: saved.color.unwrap_or(Color::White),
            resigned: saved.resigned.unwrap_or(false),
            setup: saved.setup.unwrap_or_else(Setup::standard),
            clock: saved.clock,
            times: saved.times,
            flagged: saved.flagged,
            thinking: false,
            epoch: 0,
            sparring: None,
            people: None,
        };
        state.set_opponent(opponent);
        state
    }

    fn set_opponent(&mut self, opponent: Opponent) {
        (self.sparring, self.people) = match opponent {
            Opponent::Engine => (None, None),
            Opponent::Player(sparring) => (Some(sparring), None),
            Opponent::People(band) => (None, Some(band)),
        };
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Effect {
    StopEngine,
    Flagged,
    Moved {
        san: String,
        computer: bool,
    },
    ComputerTurn,
    Failed,
    #[serde(rename = "debug")]
    Cancelled,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, schemars::JsonSchema)]
pub struct SearchOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fen: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub chess960: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<Variant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub movetime: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct SearchRequest {
    pub epoch: u64,
    pub count: usize,
    pub moves: Vec<String>,
    pub level: EngineLevel,
    pub options: SearchOptions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Win,
    Loss,
    Draw,
}

#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Verdict {
    pub kind: Kind,
    pub title: Said,
    pub detail: Said,
}

#[derive(Clone, Debug)]
pub struct ComputerGame {
    state: State,
    runtime: Runtime,
    board: Board,
    taken_back: Vec<String>,
}

impl ComputerGame {
    pub fn new(state: State, runtime: Runtime) -> Result<ComputerGame, Refusal> {
        let board = Board::new(state.setup.clone(), state.moves.clone())?;
        Ok(ComputerGame {
            state,
            runtime,
            board,
            taken_back: Vec::new(),
        })
    }

    pub fn resume(saved: Option<Saved>, host: &Host) -> Result<ComputerGame, Refusal> {
        let mut state = State::from_saved(saved.unwrap_or_default());
        let board = Board::playable(state.setup.clone(), std::mem::take(&mut state.moves))?;
        state.moves = board.moves().to_vec();
        state.ply = state.ply.min(state.moves.len());
        Ok(ComputerGame {
            state,
            runtime: Runtime::start(host),
            board,
            taken_back: Vec::new(),
        })
    }

    pub fn setup(&self) -> &Setup {
        &self.state.setup
    }

    pub fn moves(&self) -> &[String] {
        &self.state.moves
    }

    pub fn ply(&self) -> usize {
        self.state.ply.min(self.state.moves.len())
    }

    pub fn color(&self) -> Color {
        self.state.color
    }

    pub fn level(&self) -> EngineLevel {
        self.state.level
    }

    pub fn clock(&self) -> Option<Clock> {
        self.state.clock
    }

    pub fn timed(&self) -> bool {
        self.state.times.is_some()
    }

    pub fn thinking(&self) -> bool {
        self.state.thinking
    }

    pub fn flagged(&self) -> bool {
        self.state.flagged.is_some()
    }

    pub fn outcome(&self) -> Option<Outcome> {
        Outcome::of(self.over(), self.winner())
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    pub fn show_ply(&mut self, ply: usize) {
        self.state.ply = ply.min(self.state.moves.len());
    }

    pub fn set_color(&mut self, color: Color) {
        self.state.color = color;
    }

    pub fn set_level(&mut self, level: EngineLevel) {
        self.state.level = level;
    }

    pub fn opponent(&self) -> Opponent {
        Opponent::of(self.state.sparring.clone(), self.state.people)
    }

    pub fn set_opponent(&mut self, opponent: Opponent) {
        self.state.set_opponent(opponent);
    }

    pub(crate) fn engine_name(&self) -> String {
        if let Some(band) = self.state.people {
            return super::human::name(band);
        }
        let engine = format!(
            "Stockfish ({})",
            engine_levels::info(self.state.level).label
        );
        match &self.state.sparring {
            Some(sparring) => format!("{engine} as {}", sparring.player),
            None => engine,
        }
    }

    fn set_board(&mut self, board: Board) {
        self.state.moves = board.moves().to_vec();
        self.board = board;
    }

    pub fn over(&self) -> bool {
        self.state.resigned
            || self.state.flagged.is_some()
            || self.board.info().end
            || self.board.draw().is_some()
    }

    pub fn running(&self) -> bool {
        self.runtime.permitted
            && self.state.times.is_some()
            && !self.over()
            && self.state.moves.len() >= 2
    }

    fn clocking(&self) -> Clocking {
        Clocking {
            times: self.state.times,
            turn_started: self.runtime.turn_started,
            running: self.running(),
            turn: self.board.turn(),
        }
    }

    pub fn remaining(&self, color: Color, at: f64) -> f64 {
        self.clocking().remaining(color, at)
    }

    pub fn draw(&self) -> Option<&Said> {
        self.board.draw()
    }

    pub fn winner(&self) -> Option<Color> {
        if !self.over() {
            return None;
        }
        if self.state.resigned {
            return Some(!self.state.color);
        }
        match self.state.flagged {
            Some(flagged) => self.board.timeout_winner(flagged),
            None => self.board.outcome_winner(),
        }
    }

    pub fn result(&self) -> Option<Verdict> {
        if !self.over() {
            return None;
        }
        let (computer_won, computer_ran_out_of_time) = match self.opponent() {
            Opponent::Engine => (said::STOCKFISH_WON, said::STOCKFISH_RAN_OUT_OF_TIME),
            Opponent::Player(_) | Opponent::People(_) => {
                (said::YOU_LOST_NOTICE, said::OPPONENT_RAN_OUT_OF_TIME)
            }
        };
        if self.state.resigned {
            return Some(Verdict {
                kind: Kind::Loss,
                title: computer_won,
                detail: said::YOU_RESIGNED,
            });
        }
        let winner = self.winner();
        let won = winner == Some(self.state.color);
        let detail = if self.state.flagged.is_some() {
            if winner.is_none() {
                said::TIME_RAN_OUT_MATE_IMPOSSIBLE
            } else if won {
                computer_ran_out_of_time
            } else {
                said::YOU_RAN_OUT_OF_TIME
            }
        } else {
            self.board
                .end()
                .map_or(said::GAME_OVER, |end| end.reason.clone())
        };
        let (kind, title) = if winner.is_none() {
            (Kind::Draw, said::DRAW_RESULT)
        } else if won {
            (Kind::Win, said::YOU_WON_NOTICE)
        } else {
            (Kind::Loss, computer_won)
        };
        Some(Verdict {
            kind,
            title,
            detail,
        })
    }

    fn cancel_search(&mut self, fx: &mut Vec<Effect>) {
        self.state.epoch += 1;
        self.state.thinking = false;
        fx.push(Effect::StopEngine);
    }

    fn expire_into(&mut self, at: f64, fx: &mut Vec<Effect>) -> bool {
        let Some(turn) = self.clocking().out_of_time(at) else {
            return false;
        };
        if let Some(times) = self.state.times.as_mut() {
            times.set(turn, 0.0);
        }
        self.state.flagged = Some(turn);
        self.cancel_search(fx);
        fx.push(Effect::Flagged);
        true
    }

    pub fn expire(&mut self, at: f64) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.expire_into(at, &mut fx);
        fx
    }

    fn commit(&mut self, uci: &str, at: f64, computer: bool, fx: &mut Vec<Effect>) -> bool {
        let Some((board, san)) = self.board.with_move(uci) else {
            return false;
        };
        let mover = self.board.turn();
        let increment = if self.state.moves.len() >= 2 {
            self.state.clock.map_or(0.0, |clock| clock.increment) * 1000.0
        } else {
            0.0
        };
        if let Some(times) = self.clocking().charged(mover, at, increment) {
            self.state.times = Some(times);
        }
        self.runtime.turn_started = at;
        self.set_board(board);
        self.state.ply = self.state.moves.len();
        fx.push(Effect::Moved { san, computer });
        true
    }

    pub fn play(&mut self, uci: &str, host: &Host) -> (bool, Vec<Effect>) {
        let mut fx = Vec::new();
        if self.runtime.disposed || !host.allowed || !host.ready {
            return (false, fx);
        }
        if self.state.ply != self.state.moves.len()
            || self.over()
            || self.state.thinking
            || self.board.turn() != self.state.color
        {
            return (false, fx);
        }
        let at = host.now;
        if self.expire_into(at, &mut fx) || !self.commit(uci, at, false, &mut fx) {
            return (false, fx);
        }
        fx.push(Effect::ComputerTurn);
        (true, fx)
    }

    pub fn search_start(&mut self, host: &Host) -> Option<SearchRequest> {
        if self.runtime.disposed || self.state.thinking {
            return None;
        }
        if self.board.turn() == self.state.color || self.over() {
            return None;
        }
        if !host.ready || !host.allowed {
            return None;
        }
        self.state.thinking = true;
        let left = self.remaining(self.board.turn(), host.now);
        let movetime = match self.state.times {
            Some(_) => {
                let time = match self.state.people {
                    Some(band) => super::human::movetime(band) as f64,
                    None => engine_levels::info(self.state.level).time,
                };
                let increment = self.state.clock.map_or(0.0, |clock| clock.increment);
                let budget = (left / 30.0 + increment * 800.0).floor();
                Some(50.0_f64.max(5000.0_f64.min(time).min(budget)))
            }
            None => None,
        };
        let setup = &self.state.setup;
        let options = SearchOptions {
            fen: (!setup.is_standard_start()).then(|| setup.fen.clone()),
            chess960: setup.variant == Variant::Chess960,
            variant: (!setup.variant.standard_rules()).then_some(setup.variant),
            movetime,
        };
        Some(SearchRequest {
            epoch: self.state.epoch,
            count: self.state.moves.len(),
            moves: self.state.moves.clone(),
            level: self.state.level,
            options,
        })
    }

    pub fn reply(&mut self, epoch: u64, count: usize, reply: &str, host: &Host) -> Vec<Effect> {
        let mut fx = Vec::new();
        if self.runtime.disposed
            || epoch != self.state.epoch
            || count != self.state.moves.len()
            || self.over()
            || !host.allowed
        {
            return fx;
        }
        let at = host.now;
        if !self.expire_into(at, &mut fx) {
            self.commit(reply, at, true, &mut fx);
        }
        fx
    }

    pub fn search_reply(
        &mut self,
        request: &SearchRequest,
        reply: &str,
        host: &Host,
    ) -> Vec<Effect> {
        let effects = self.reply(request.epoch, request.count, reply, host);
        self.search_end(request.epoch);
        effects
    }

    pub fn failure(&self, epoch: u64) -> Effect {
        if epoch == self.state.epoch && !self.runtime.disposed {
            Effect::Failed
        } else {
            Effect::Cancelled
        }
    }

    pub fn search_failed(&mut self, request: &SearchRequest) -> Vec<Effect> {
        let effect = self.failure(request.epoch);
        self.search_end(request.epoch);
        vec![effect]
    }

    pub fn search_end(&mut self, epoch: u64) {
        if epoch == self.state.epoch {
            self.state.thinking = false;
        }
    }

    pub fn start(
        &mut self,
        setup: Option<Setup>,
        clock: Option<Option<Clock>>,
        host: &Host,
    ) -> Result<Vec<Effect>, Refusal> {
        let setup = setup.unwrap_or_else(|| self.state.setup.clone());
        let clock = clock.unwrap_or(self.state.clock);
        let clock = clock.map(Clock::checked).transpose()?;
        let mut fx = Vec::new();
        if self.runtime.disposed {
            return Ok(fx);
        }
        let board = Board::new(setup.clone(), Vec::new())?;
        self.cancel_search(&mut fx);
        self.state.setup = setup;
        self.state.clock = clock;
        self.set_board(board);
        self.taken_back.clear();
        self.state.ply = 0;
        self.state.resigned = false;
        self.state.flagged = None;
        self.state.times = clock.map(|clock| {
            let ms = clock.minutes * 60000.0;
            Times {
                white: ms,
                black: ms,
            }
        });
        self.runtime.turn_started = host.now;
        fx.push(Effect::ComputerTurn);
        Ok(fx)
    }

    pub fn takeback(&mut self, host: &Host) -> Vec<Effect> {
        let mut fx = Vec::new();
        if self.runtime.disposed || self.state.moves.is_empty() || self.state.flagged.is_some() {
            return fx;
        }
        self.cancel_search(&mut fx);
        self.state.resigned = false;
        self.state.flagged = None;
        if !self.taken_back.starts_with(&self.state.moves) {
            self.taken_back = self.state.moves.clone();
        }
        let players_last_turn = (1..self.state.moves.len())
            .rev()
            .find(|&ply| self.board.turn_after(ply) == self.state.color)
            .unwrap_or(0);
        let moves = self.state.moves[..players_last_turn].to_vec();
        if let Ok(board) = Board::new(self.state.setup.clone(), moves) {
            self.set_board(board);
        }
        self.state.ply = self.state.moves.len();
        self.runtime.turn_started = host.now;
        fx.push(Effect::ComputerTurn);
        fx
    }

    pub fn can_redo(&self) -> bool {
        !self.runtime.disposed
            && !self.over()
            && self.taken_back.len() > self.state.moves.len()
            && self.taken_back.starts_with(&self.state.moves)
    }

    pub fn redo(&mut self, host: &Host) -> Vec<Effect> {
        let mut fx = Vec::new();
        if !self.can_redo() {
            return fx;
        }
        let from = self.state.moves.len();
        let Ok(line) = Board::new(self.state.setup.clone(), self.taken_back.clone()) else {
            self.taken_back.clear();
            return fx;
        };
        let to = (from + 1..self.taken_back.len())
            .find(|&ply| line.turn_after(ply) == self.state.color)
            .unwrap_or(self.taken_back.len());
        let Ok(board) = Board::new(self.state.setup.clone(), self.taken_back[..to].to_vec()) else {
            return fx;
        };
        self.cancel_search(&mut fx);
        self.set_board(board);
        self.state.ply = self.state.moves.len();
        self.runtime.turn_started = host.now;
        fx.push(Effect::ComputerTurn);
        fx
    }

    pub fn resign(&mut self) -> Vec<Effect> {
        let mut fx = Vec::new();
        if self.runtime.disposed || self.state.moves.is_empty() || self.over() {
            return fx;
        }
        self.cancel_search(&mut fx);
        self.state.resigned = true;
        self.state.ply = self.state.moves.len();
        fx
    }

    pub fn availability_changed(&mut self, host: &Host) -> Vec<Effect> {
        let mut fx = Vec::new();
        let permitted = host.allowed;
        let at = host.now;
        if self.runtime.permitted && !permitted {
            if self.state.times.is_some() {
                self.state.times = Some(self.clocking().times_at(at));
            }
            self.cancel_search(&mut fx);
        }
        if permitted != self.runtime.permitted {
            self.runtime.turn_started = at;
        }
        self.runtime.permitted = permitted;
        fx
    }

    pub fn snapshot(&self, at: f64) -> Saved {
        Saved {
            moves: Some(self.state.moves.clone()),
            ply: Some(self.state.ply),
            level: Some(self.state.level),
            color: Some(self.state.color),
            resigned: Some(self.state.resigned),
            setup: Some(self.state.setup.clone()),
            clock: self.state.clock,
            times: self.state.times.map(|_| self.clocking().times_at(at)),
            flagged: self.state.flagged,
            sparring: self.state.sparring.clone(),
            people: self.state.people,
        }
    }

    pub fn session(&self, at: f64) -> ComputerSession {
        ComputerSession {
            moves: self.state.moves.clone(),
            ply: self.state.ply,
            level: self.state.level,
            color: self.state.color,
            resigned: self.state.resigned,
            setup: self.state.setup.clone(),
            clock: self.state.clock,
            times: self.state.times.map(|_| self.clocking().times_at(at)),
            flagged: self.state.flagged,
            sparring: self.state.sparring.clone(),
            people: self.state.people,
        }
    }

    pub fn archive_snapshot(&self) -> Snapshot {
        let engine = self.engine_name();
        let (white, black) = players(self.state.color, &engine);
        let (white, black) = (white.to_string(), black.to_string());
        let reason = self
            .result()
            .map_or(said::IN_PROGRESS, |verdict| verdict.detail)
            .english();
        let time_control = match self.state.clock {
            Some(clock) => format!(
                "{}+{}",
                js::number_to_string(clock.minutes * 60.0),
                js::number_to_string(clock.increment)
            ),
            None => "-".to_string(),
        };
        Snapshot {
            source: HistoryKind::Computer,
            setup: self.state.setup.clone(),
            moves: self.state.moves.clone(),
            white,
            black,
            result: GameResult::from(self.outcome()),
            reason,
            time_control,
            clock_summary: None,
        }
    }
}

fn known_level<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<EngineLevel>, D::Error> {
    let saved = Option::<String>::deserialize(deserializer)?;
    Ok(saved.as_deref().and_then(EngineLevel::from_key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn host(now: f64) -> Host {
        Host {
            now,
            allowed: true,
            ready: true,
        }
    }

    fn one_minute() -> Option<Option<Clock>> {
        Some(Some(Clock {
            minutes: 1.,
            increment: 0.,
        }))
    }

    #[test]
    fn a_move_hands_the_turn_to_the_engine_and_its_reply_is_played() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        let (played, effects) = game.play("e2e4", &host(10.));
        assert!(played);
        assert!(effects.contains(&Effect::ComputerTurn), "{effects:?}");
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::Moved { san, computer: false } if san == "e4"))
        );
        let request = game.search_start(&host(20.)).expect("a search");
        assert_eq!(request.moves, vec!["e2e4"]);
        assert!(game.thinking());
        assert!(game.search_start(&host(21.)).is_none());
        let effects = game.search_reply(&request, "e7e5", &host(30.));
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::Moved { san, computer: true } if san == "e5"))
        );
        assert_eq!(game.moves(), ["e2e4", "e7e5"]);
        assert!(!game.thinking());
    }

    #[test]
    fn a_time_out_is_not_taken_back() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        game.start(None, one_minute(), &host(0.)).unwrap();
        game.play("e2e4", &host(1.));
        let request = game.search_start(&host(2.)).expect("a search");
        game.search_reply(&request, "e7e5", &host(3.));
        game.expire(200_000.);
        assert!(game.flagged());
        game.takeback(&host(200_001.));
        assert!(game.flagged());
        assert_eq!(game.moves(), ["e2e4", "e7e5"]);
    }

    #[test]
    fn a_crazyhouse_game_searches_in_its_variant() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
        let setup = Setup {
            variant: Variant::Crazyhouse,
            fen: start.into(),
        };
        game.start(Some(setup), None, &host(0.)).unwrap();
        for (ply, mv) in ["e2e4", "d7d5", "e4d5", "d8d5"].iter().enumerate() {
            if ply % 2 == 0 {
                assert!(game.play(mv, &host(1.)).0, "{mv}");
            } else {
                let request = game.search_start(&host(2.)).expect("a search");
                assert_eq!(request.options.variant, Some(Variant::Crazyhouse));
                assert_eq!(request.options.fen.as_deref(), Some(start));
                game.search_reply(&request, mv, &host(3.));
            }
        }
        assert!(game.play("P@e3", &host(4.)).0);
        let request = game.search_start(&host(5.)).expect("a search");
        assert_eq!(request.moves, ["e2e4", "d7d5", "e4d5", "d8d5", "P@e3"]);
        assert_eq!(json!(request.options)["chess960"], Value::Null);
    }

    #[test]
    fn the_engines_flag_falls_on_its_turn() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        game.start(None, one_minute(), &host(0.)).unwrap();
        assert!(game.play("e2e4", &host(0.)).0);
        let request = game.search_start(&host(0.)).unwrap();
        game.search_reply(&request, "e7e5", &host(500.));
        assert_eq!(game.remaining(Color::White, 500.), 60_000.);
        assert!(game.play("d2d4", &host(1_000.)).0);
        assert_eq!(game.remaining(Color::White, 1_000.), 59_500.);
        assert_eq!(game.remaining(Color::Black, 31_000.), 30_000.);
        assert!(game.expire(30_000.).is_empty());
        assert!(!game.over());
        assert_eq!(game.result(), None);

        let effects = game.expire(61_000.);
        assert_eq!(effects, [Effect::StopEngine, Effect::Flagged]);
        assert!(game.over());
        assert_eq!(game.result().unwrap().kind, Kind::Win);
        let snapshot = json!(game.snapshot(61_000.));
        assert_eq!(snapshot["flagged"], "black");
        assert_eq!(snapshot["moves"], json!(["e2e4", "e7e5", "d2d4"]));
        let archived = json!(game.archive_snapshot());
        assert_eq!(archived["result"], "1-0");
        assert_eq!(archived["timeControl"], "60+0");
    }

    #[test]
    fn a_resigned_computer_game_is_a_loss_for_the_player() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        assert_eq!(GameResult::from(game.outcome()).as_str(), "*");
        assert!(game.play("e2e4", &host(1.)).0);
        game.resign();
        assert_eq!(game.outcome(), Some(Outcome::Wins(Color::Black)));
        assert_eq!(
            GameResult::from(game.outcome()),
            game.archive_snapshot().result
        );
        game.set_color(Color::Black);
        game.start(None, None, &host(4.)).unwrap();
        let request = game.search_start(&host(5.)).expect("White's search");
        game.search_reply(&request, "e2e4", &host(6.));
        game.resign();
        assert_eq!(GameResult::from(game.outcome()).as_str(), "1-0");
    }

    #[test]
    fn losing_permission_stops_the_engine() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        game.play("e2e4", &host(1.));
        game.search_start(&host(2.)).unwrap();
        let effects = game.availability_changed(&Host {
            now: 3.,
            allowed: false,
            ready: true,
        });
        assert_eq!(effects, [Effect::StopEngine]);
        assert!(!game.thinking());
    }

    #[test]
    fn a_failed_search_is_reported_unless_it_was_cancelled() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        game.play("e2e4", &host(1.));
        let request = game.search_start(&host(2.)).unwrap();
        assert_eq!(game.search_failed(&request), [Effect::Failed]);
        assert!(!game.thinking());
        let request = game.search_start(&host(4.)).unwrap();
        game.takeback(&host(5.));
        assert_eq!(game.search_failed(&request), [Effect::Cancelled]);
    }

    #[test]
    fn a_stored_session_reads_and_writes_as_before() {
        let stored = json!({
            "version": 2,
            "moves": ["e2e4", "e7e5"],
            "ply": 2,
            "level": "club",
            "color": "black",
            "resigned": false,
            "setup": { "variant": "standard", "fen": crate::rules::INITIAL_FEN },
            "clock": { "minutes": 3.0, "increment": 2.0 },
            "times": { "white": 170000.0, "black": 175000.0 },
            "flagged": null,
        });
        let game = ComputerGame::resume(
            Some(serde_json::from_value(stored.clone()).unwrap()),
            &host(0.),
        )
        .unwrap();
        assert_eq!(game.color(), Color::Black);
        assert!(!game.flagged());
        let mut written = json!(game.snapshot(0.));
        assert_eq!(written["color"], "black");
        assert_eq!(written["flagged"], Value::Null);
        written["version"] = json!(2);
        assert_eq!(written, stored);
        let flagged = json!({ "color": "white", "flagged": "white", "moves": ["e2e4"] });
        let game = ComputerGame::resume(Some(serde_json::from_value(flagged).unwrap()), &host(0.))
            .unwrap();
        assert_eq!(json!(game.snapshot(0.))["flagged"], "white");
    }

    #[test]
    fn a_session_saved_at_a_level_this_release_does_not_know_plays_at_club() {
        let saved = json!({ "level": "from-a-later-release", "moves": ["e2e4"] });
        let game =
            ComputerGame::resume(Some(serde_json::from_value(saved).unwrap()), &host(0.)).unwrap();
        assert_eq!(game.level(), EngineLevel::Club);
        assert_eq!(json!(game.snapshot(0.))["level"], "club");
    }

    #[test]
    fn a_saved_game_goes_on_from_its_last_legal_move() {
        let saved = Saved {
            moves: Some(["e2e4", "e7e5", "e2e5", "g1f3"].map(String::from).to_vec()),
            ply: Some(4),
            ..Saved::default()
        };
        let mut game = ComputerGame::resume(Some(saved), &host(0.)).unwrap();
        assert_eq!(game.moves(), ["e2e4", "e7e5"]);
        assert_eq!(game.ply(), 2);
        let (played, _) = game.play("g1f3", &host(1.));
        assert!(played, "your move is played");
        let request = game.search_start(&host(2.)).expect("a search");
        assert_eq!(request.moves, ["e2e4", "e7e5", "g1f3"]);
        game.search_reply(&request, "b8c6", &host(3.));
        assert_eq!(game.board().sans(), ["e4", "e5", "Nf3", "Nc6"]);
    }

    fn game_of(moves: &[&str], color: Color) -> ComputerGame {
        let state = State {
            moves: moves.iter().map(|m| m.to_string()).collect(),
            ply: moves.len(),
            color,
            ..State::from_saved(Saved::default())
        };
        ComputerGame::new(state, Runtime::start(&host(0.))).unwrap()
    }

    #[test]
    fn a_takeback_returns_to_the_players_last_turn() {
        let table: [(&[&str], Color, &[&str]); 4] = [
            (&["e2e4"], Color::White, &[]),
            (&["e2e4", "e7e5"], Color::White, &[]),
            (
                &["e2e4", "e7e5", "g1f3", "b8c6"],
                Color::White,
                &["e2e4", "e7e5"],
            ),
            (&["e2e4", "e7e5", "g1f3"], Color::Black, &["e2e4"]),
        ];
        for (moves, color, kept) in table {
            let mut game = game_of(moves, color);
            assert_eq!(
                game.takeback(&host(1.)),
                [Effect::StopEngine, Effect::ComputerTurn]
            );
            assert_eq!(game.moves(), kept, "{moves:?} as {color:?}");
            assert_eq!(game.ply(), kept.len());
        }
    }

    #[test]
    fn an_engine_reply_to_a_position_taken_back_is_not_played() {
        let mut game = game_of(&["e2e4"], Color::White);
        let old = game.search_start(&host(1.)).expect("the computer thinks");
        game.takeback(&host(2.));
        let (played, _) = game.play("e2e4", &host(3.));
        assert!(played, "the same move is played again");
        let new = game
            .search_start(&host(4.))
            .expect("the computer thinks again");
        assert_eq!(old.moves, new.moves);

        game.search_reply(&old, "c7c5", &host(5.));
        assert_eq!(
            game.moves(),
            ["e2e4"],
            "the old search's move is not played"
        );
        game.search_reply(&new, "e7e5", &host(6.));
        assert_eq!(game.moves(), ["e2e4", "e7e5"]);
    }

    #[test]
    fn a_takeback_is_redone_along_its_line() {
        let mut game = game_of(&["e2e4", "e7e5", "g1f3", "b8c6"], Color::White);
        assert!(!game.can_redo());
        game.takeback(&host(1.));
        game.takeback(&host(2.));
        assert_eq!(game.moves(), [] as [&str; 0]);
        assert_eq!(
            game.redo(&host(3.)),
            [Effect::StopEngine, Effect::ComputerTurn]
        );
        assert_eq!(game.moves(), ["e2e4", "e7e5"]);
        game.redo(&host(4.));
        assert_eq!(game.moves(), ["e2e4", "e7e5", "g1f3", "b8c6"]);
        assert!(!game.can_redo());
        game.takeback(&host(5.));
        assert!(game.can_redo());
        game.play("d2d4", &host(6.));
        assert!(!game.can_redo());
        assert_eq!(game.redo(&host(7.)), []);
    }

    #[test]
    fn mate_and_repetition_end_the_game() {
        let mate = game_of(&["f2f3", "e7e5", "g2g4", "d8h4"], Color::White);
        assert!(mate.over());
        assert_eq!(mate.draw(), None);
        assert_eq!(mate.result().unwrap().kind, Kind::Loss);
        let shuffle = ["g1f3", "g8f6", "f3g1", "f6g8"].repeat(2);
        let repeated = game_of(&shuffle, Color::White);
        assert!(repeated.draw().is_some());
        assert!(!repeated.board().info().end);
        assert!(repeated.over());
        assert_eq!(repeated.result().unwrap().kind, Kind::Draw);
    }

    #[test]
    fn a_move_is_refused_unless_it_is_the_players_turn_to_make() {
        let played = |game: &mut ComputerGame, host: Host| game.play("g1f3", &host).0;
        let fresh = || game_of(&["e2e4", "e7e5"], Color::White);
        assert!(played(&mut fresh(), host(1.)));

        let mut disposed = fresh();
        disposed.runtime.disposed = true;
        assert!(!played(&mut disposed, host(1.)));
        let refused = Host {
            allowed: false,
            ..host(1.)
        };
        assert!(!played(&mut fresh(), refused));
        let busy = Host {
            ready: false,
            ..host(1.)
        };
        assert!(!played(&mut fresh(), busy));
        let mut looking_back = fresh();
        looking_back.show_ply(1);
        assert!(!played(&mut looking_back, host(1.)));
        let mut thinking = fresh();
        thinking.state.thinking = true;
        assert!(!played(&mut thinking, host(1.)));
        let mut black = game_of(&["e2e4", "e7e5"], Color::Black);
        assert!(!played(&mut black, host(1.)));
        let mut resigned = fresh();
        resigned.resign();
        assert!(!played(&mut resigned, host(1.)));
    }

    #[test]
    fn a_search_starts_only_when_due() {
        let fresh = || game_of(&["e2e4"], Color::White);
        let starts = |game: &mut ComputerGame, host: Host| game.search_start(&host).is_some();
        assert!(starts(&mut fresh(), host(1.)));

        let mut disposed = fresh();
        disposed.runtime.disposed = true;
        assert!(!starts(&mut disposed, host(1.)));
        let mut thinking = fresh();
        thinking.state.thinking = true;
        assert!(!starts(&mut thinking, host(1.)));
        assert!(!starts(&mut game_of(&["e2e4"], Color::Black), host(1.)));
        let mut resigned = fresh();
        resigned.state.resigned = true;
        assert!(!starts(&mut resigned, host(1.)));
        let not_ready = Host {
            ready: false,
            ..host(1.)
        };
        assert!(!starts(&mut fresh(), not_ready));
        let refused = Host {
            allowed: false,
            ..host(1.)
        };
        assert!(!starts(&mut fresh(), refused));
    }

    #[test]
    fn a_reply_is_played_only_while_wanted() {
        let searching = || {
            let mut game = game_of(&["e2e4"], Color::White);
            let request = game.search_start(&host(1.)).unwrap();
            (game, request)
        };
        let played = |game: &mut ComputerGame, epoch: u64, count: usize, host: Host| {
            game.reply(epoch, count, "e7e5", &host);
            game.moves().len() == 2
        };
        let (mut game, request) = searching();
        assert!(played(&mut game, request.epoch, request.count, host(2.)));

        let (mut game, request) = searching();
        game.runtime.disposed = true;
        assert!(!played(&mut game, request.epoch, request.count, host(2.)));
        let (mut game, request) = searching();
        assert!(!played(
            &mut game,
            request.epoch + 1,
            request.count,
            host(2.)
        ));
        let (mut game, request) = searching();
        assert!(!played(
            &mut game,
            request.epoch,
            request.count + 1,
            host(2.)
        ));
        let (mut game, request) = searching();
        game.state.resigned = true;
        assert!(!played(&mut game, request.epoch, request.count, host(2.)));
        let (mut game, request) = searching();
        let refused = Host {
            allowed: false,
            ..host(2.)
        };
        assert!(!played(&mut game, request.epoch, request.count, refused));
    }

    #[test]
    fn a_reply_to_the_game_before_a_new_one_is_not_played_in_it() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        game.set_color(Color::Black);
        game.start(None, None, &host(0.)).unwrap();
        let before = game.search_start(&host(1.)).expect("the engine opens");
        game.start(None, None, &host(2.)).unwrap();
        assert_eq!(before.count, 0);
        assert!(game.search_reply(&before, "e2e4", &host(3.)).is_empty());
        assert!(game.moves().is_empty());
        let now = game.search_start(&host(4.)).expect("the new game's search");
        game.search_reply(&now, "d2d4", &host(5.));
        assert_eq!(game.moves(), ["d2d4"]);
    }

    #[test]
    fn a_reply_after_the_engines_flag_fell_during_its_search_is_not_played() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        game.start(None, one_minute(), &host(0.)).unwrap();
        assert!(game.play("e2e4", &host(0.)).0);
        let opening = game.search_start(&host(0.)).unwrap();
        game.search_reply(&opening, "e7e5", &host(500.));
        assert!(game.play("d2d4", &host(1_000.)).0);
        let request = game.search_start(&host(1_000.)).unwrap();
        let effects = game.search_reply(&request, "d7d5", &host(61_000.));
        assert_eq!(effects, [Effect::StopEngine, Effect::Flagged]);
        assert_eq!(game.moves(), ["e2e4", "e7e5", "d2d4"]);
        assert!(!game.thinking());
        assert!(game.search_start(&host(61_001.)).is_none());
    }

    #[test]
    fn a_search_stopped_while_assistance_is_refused_starts_again_once_allowed() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        assert!(game.play("e2e4", &host(0.)).0);
        let stopped = game.search_start(&host(1.)).unwrap();
        let refused = Host {
            allowed: false,
            ..host(2.)
        };
        assert_eq!(game.availability_changed(&refused), [Effect::StopEngine]);
        assert!(game.search_reply(&stopped, "e7e5", &host(3.)).is_empty());
        assert!(game.search_start(&refused).is_none());
        assert!(game.availability_changed(&host(4.)).is_empty());
        let again = game.search_start(&host(4.)).expect("the search again");
        assert_ne!(again.epoch, stopped.epoch);
        game.search_reply(&again, "e7e5", &host(5.));
        assert_eq!(game.moves(), ["e2e4", "e7e5"]);
    }

    #[test]
    fn the_imitated_player_is_kept_with_the_game_and_names_the_computer() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        assert_eq!(game.opponent(), Opponent::Engine);
        assert_eq!(game.engine_name(), "Stockfish (Club Player)");
        let sparring = Sparring {
            database: "player-lichess-carlsen".into(),
            player: "Carlsen".into(),
        };
        game.set_opponent(Opponent::Player(sparring.clone()));
        assert_eq!(game.engine_name(), "Stockfish (Club Player) as Carlsen");
        let session = game.session(0.);
        assert_eq!(session.sparring.as_ref(), Some(&sparring));
        assert_eq!(session.people, None);
        let resumed = ComputerGame::resume(Some(session.into()), &host(0.)).unwrap();
        assert_eq!(resumed.opponent(), Opponent::Player(sparring));
        game.set_opponent(Opponent::Engine);
        let plain = serde_json::to_value(game.session(0.)).unwrap();
        assert!(plain.get("sparring").is_none(), "{plain}");
        assert!(plain.get("people").is_none(), "{plain}");
    }

    #[test]
    fn a_result_calls_only_stockfish_itself_stockfish() {
        let sparring = Sparring {
            database: "player-lichess-carlsen".into(),
            player: "Carlsen".into(),
        };
        for (opponent, lost, flagged) in [
            (
                Opponent::Engine,
                "Stockfish won",
                "Stockfish ran out of time",
            ),
            (
                Opponent::Player(sparring),
                "You lost",
                "Opponent ran out of time",
            ),
            (
                Opponent::People(1600),
                "You lost",
                "Opponent ran out of time",
            ),
        ] {
            let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
            game.set_opponent(opponent.clone());
            game.state.resigned = true;
            let resigned = game.result().unwrap();
            assert_eq!(resigned.title.english(), lost, "{opponent:?}");
            game.state.resigned = false;
            game.state.flagged = Some(Color::Black);
            let reason = game.archive_snapshot().reason;
            assert_eq!(reason, flagged);
            assert_ne!(
                crate::records::games::recorded(&reason),
                Said::data(&reason),
                "a saved game's reason is still a sentence every language has"
            );
            game.state.flagged = Some(Color::White);
            assert_eq!(game.result().unwrap().title.english(), lost);
        }
    }

    #[test]
    fn people_of_a_band_are_kept_with_the_game_and_name_the_computer() {
        let mut game = ComputerGame::resume(None, &host(0.)).unwrap();
        game.set_opponent(Opponent::People(1600));
        assert_eq!(game.engine_name(), "Players rated 1600");
        let session = game.session(0.);
        assert_eq!(
            (session.people, session.sparring.as_ref()),
            (Some(1600), None)
        );
        let text = serde_json::to_value(&session).unwrap();
        let read: ComputerSession = serde_json::from_value(text).unwrap();
        let resumed = ComputerGame::resume(Some(read.into()), &host(0.)).unwrap();
        assert_eq!(resumed.opponent(), Opponent::People(1600));
        assert_eq!(resumed.archive_snapshot().black, "Players rated 1600");
        let sparring = Sparring {
            database: "player-lichess-carlsen".into(),
            player: "Carlsen".into(),
        };
        game.set_opponent(Opponent::Player(sparring.clone()));
        assert_eq!(game.state().people, None);
        let mut old =
            serde_json::to_value(ComputerGame::resume(None, &host(0.)).unwrap().session(0.))
                .unwrap();
        old["sparring"] = serde_json::to_value(&sparring).unwrap();
        let read: ComputerSession = serde_json::from_value(old).unwrap();
        let resumed = ComputerGame::resume(Some(read.into()), &host(0.)).unwrap();
        assert_eq!(resumed.opponent(), Opponent::Player(sparring));
        let odd = Saved {
            people: Some(1500),
            ..Saved::default()
        };
        let resumed = ComputerGame::resume(Some(odd), &host(0.)).unwrap();
        assert_eq!(resumed.opponent(), Opponent::Engine);
    }
}
