pub mod archive;
pub mod computer;
pub mod human;
pub mod human_model;
pub mod local;
pub mod otb_clock;
pub mod practice;
pub mod session;
pub mod turns;

use serde::{Deserialize, Serialize};
use shakmaty::Color;
use shakmaty::variant::VariantPosition;

use crate::position::{self, Info};
use crate::records::games::{self as results, GameEnd};
use crate::replay;
use crate::rules;

pub use crate::records::games::Outcome;
pub use crate::variant::Setup;

use crate::refusal::Refusal;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Host {
    pub now: f64,
    pub allowed: bool,
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Clock {
    pub minutes: f64,
    pub increment: f64,
}

impl Clock {
    pub fn fits(self) -> bool {
        let fits = |value: f64| (0.0..=180.0).contains(&value);
        fits(self.minutes) && fits(self.increment)
    }

    pub fn checked(self) -> Result<Clock, Refusal> {
        if self.fits() {
            Ok(self)
        } else {
            Err(Refusal::ClockOutOfRange)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Times {
    pub white: f64,
    pub black: f64,
}

impl Times {
    pub(crate) fn get(&self, color: Color) -> f64 {
        match color {
            Color::White => self.white,
            Color::Black => self.black,
        }
    }

    pub(crate) fn set(&mut self, color: Color, value: f64) {
        match color {
            Color::White => self.white = value,
            Color::Black => self.black = value,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Board {
    setup: Setup,
    moves: Vec<String>,
    sans: Vec<String>,
    position: VariantPosition,
    info: Info,
    draw: Option<crate::said::Said>,
    end: Option<GameEnd>,
}

impl Board {
    pub fn new(setup: Setup, moves: Vec<String>) -> Result<Board, Refusal> {
        let replayed =
            replay::replay_setup(setup.variant, &setup.fen, &moves).ok_or(Refusal::IllegalSetup)?;
        let position =
            rules::setup_start(setup.variant, &replayed.fen).ok_or(Refusal::IllegalSetup)?;
        let texts: Vec<&str> = moves.iter().map(String::as_str).collect();
        let draw = results::setup_draw_reason(setup.variant, &setup.fen, &texts);
        let end = results::board_result(&position, setup.variant, draw.as_ref());
        Ok(Board {
            info: position::info(&position),
            sans: replayed
                .played
                .into_iter()
                .map(|played| played.san)
                .collect(),
            setup,
            moves,
            position,
            draw,
            end,
        })
    }

    pub fn playable(setup: Setup, moves: Vec<String>) -> Result<Board, Refusal> {
        let board = Board::new(setup, moves)?;
        let played = board.sans.len();
        if played == board.moves.len() {
            return Ok(board);
        }
        let Board {
            setup, mut moves, ..
        } = board;
        moves.truncate(played);
        Board::new(setup, moves)
    }

    pub fn setup(&self) -> &Setup {
        &self.setup
    }

    pub fn moves(&self) -> &[String] {
        &self.moves
    }

    pub fn position(&self) -> &VariantPosition {
        &self.position
    }

    pub fn sans(&self) -> &[String] {
        &self.sans
    }

    pub(crate) fn info(&self) -> &Info {
        &self.info
    }

    pub fn turn(&self) -> Color {
        shakmaty::Position::turn(&self.position)
    }

    pub(crate) fn draw(&self) -> Option<&crate::said::Said> {
        self.draw.as_ref()
    }

    pub(crate) fn end(&self) -> Option<&GameEnd> {
        self.end.as_ref()
    }

    pub(crate) fn outcome_winner(&self) -> Option<Color> {
        self.end.as_ref().and_then(|end| end.winner)
    }

    pub(crate) fn timeout_winner(&self, flagged: Color) -> Option<Color> {
        results::timeout_winner(&self.position, flagged)
    }

    pub(crate) fn with_move(&self, uci: &str) -> Option<(Board, String)> {
        let mut next = self.moves.clone();
        next.push(uci.to_string());
        let replayed = replay::replay_setup(self.setup.variant, &self.setup.fen, &next)?;
        if replayed.played.len() != next.len() {
            return None;
        }
        let san = replayed.played.last()?.san.clone();
        Some((Board::new(self.setup.clone(), next).ok()?, san))
    }

    pub(crate) fn turn_after(&self, count: usize) -> Color {
        let moves = &self.moves[..count.min(self.moves.len())];
        replay::replay_setup_turn(self.setup.variant, &self.setup.fen, moves)
            .map_or(Color::White, |(_, turn)| turn)
    }
}

pub(crate) struct Clocking {
    pub times: Option<Times>,
    pub turn_started: f64,
    pub running: bool,
    pub turn: Color,
}

impl Clocking {
    pub(crate) fn remaining(&self, color: Color, at: f64) -> f64 {
        let left = self.times.map_or(0.0, |times| times.get(color));
        if self.running && self.turn == color {
            (left - (at - self.turn_started)).max(0.0)
        } else {
            left
        }
    }

    pub(crate) fn times_at(&self, at: f64) -> Times {
        Times {
            white: self.remaining(Color::White, at),
            black: self.remaining(Color::Black, at),
        }
    }

    pub(crate) fn out_of_time(&self, at: f64) -> Option<Color> {
        (self.running && self.remaining(self.turn, at) <= 0.0).then_some(self.turn)
    }

    pub(crate) fn charged(&self, mover: Color, at: f64, increment_ms: f64) -> Option<Times> {
        let mut times = self.times?;
        let spent = if self.running {
            at - self.turn_started
        } else {
            0.0
        };
        let left = (times.get(mover) - spent).max(0.0);
        times.set(mover, left + increment_ms);
        Some(times)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_reads_its_position_winner_and_draw() {
        let moves = |list: &[&str]| list.iter().map(|m| m.to_string()).collect();
        let mate = Board::new(Setup::standard(), moves(&["f2f3", "e7e5", "g2g4", "d8h4"])).unwrap();
        assert_eq!(mate.outcome_winner(), Some(Color::Black));
        assert_eq!(mate.draw(), None);
        assert_eq!(
            shakmaty::Position::board(mate.position()).to_string(),
            "rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR"
        );
        let knights = ["g1f3", "g8f6", "f3g1", "f6g8"];
        let repeated: Vec<&str> = knights.iter().chain(&knights).copied().collect();
        let draw = Board::new(Setup::standard(), moves(&repeated)).unwrap();
        assert!(draw.draw().is_some());
        assert_eq!(draw.outcome_winner(), None);
    }
}
