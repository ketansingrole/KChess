use serde::{Deserialize, Serialize};
use serde_json::Value;
use shakmaty::variant::VariantPosition;
use shakmaty::{Color, Position};

use crate::js;
use crate::named::Named;
use crate::said::{self, Said};
use crate::variant::Variant;

use crate::{position, replay, rules};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GameEnd {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::color::option_by_name"
    )]
    #[schemars(with = "Option<crate::color::ColorName>")]
    pub winner: Option<Color>,
    #[serde(
        deserialize_with = "reason_as_read",
        serialize_with = "reason_as_written"
    )]
    #[schemars(with = "String")]
    pub reason: Said,
}

fn reason_as_written<S: serde::Serializer>(reason: &Said, write: S) -> Result<S::Ok, S::Error> {
    write.serialize_str(&reason.english())
}

fn reason_as_read<'de, D: serde::Deserializer<'de>>(read: D) -> Result<Said, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Written {
        Said(Said),
        Text(String),
    }
    Ok(match Written::deserialize(read)? {
        Written::Said(said) => said,
        Written::Text(text) => recorded(&text),
    })
}

const ENDINGS: [Said; 28] = [
    said::CHECKMATE,
    said::STALEMATE,
    said::INSUFFICIENT_MATERIAL,
    said::THREEFOLD_REPETITION,
    said::FIFTY_MOVE_RULE,
    said::GAME_OVER,
    said::KING_REACHED_THE_CENTRE,
    said::THIRD_CHECK,
    said::LOST_EVERY_PIECE,
    said::KING_EXPLODED,
    said::HORDE_CAPTURED,
    said::KING_REACHED_THE_EIGHTH_RANK,
    said::TIME_OUT,
    said::TIME_OUT_MATE_IMPOSSIBLE,
    said::DRAW_AGREED,
    said::RESIGNATION,
    said::LEFT_THE_GAME,
    said::DRAW_RESULT,
    said::ABORTED,
    said::DID_NOT_START,
    said::CHEAT_DETECTED,
    said::VARIANT_WIN,
    said::YOU_RESIGNED,
    said::TIME_RAN_OUT_MATE_IMPOSSIBLE,
    said::STOCKFISH_RAN_OUT_OF_TIME,
    said::OPPONENT_RAN_OUT_OF_TIME,
    said::YOU_RAN_OUT_OF_TIME,
    said::IN_PROGRESS,
];

pub fn recorded(text: &str) -> Said {
    let resigned = ["white", "black"].map(said::side_resigned);
    ENDINGS
        .iter()
        .chain(&crate::games::otb_clock::ENDINGS)
        .chain(&crate::games::archive::ENDINGS)
        .chain(&resigned)
        .find(|ending| ending.english() == text)
        .cloned()
        .unwrap_or_else(|| Said::data(text))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Wins(Color),
    Draw,
}

impl Outcome {
    pub fn of(over: bool, winner: Option<Color>) -> Option<Outcome> {
        over.then(|| winner.map_or(Outcome::Draw, Outcome::Wins))
    }
}

pub fn board_result(
    pos: &VariantPosition,
    variant: Variant,
    draw: Option<&Said>,
) -> Option<GameEnd> {
    let facts = position::info(pos);
    if let Some(outcome) = &facts.outcome {
        let reason = if facts.checkmate {
            said::CHECKMATE
        } else if facts.stalemate {
            said::STALEMATE
        } else if facts.variant_end {
            variant.win_reason().unwrap_or(said::GAME_OVER)
        } else {
            said::INSUFFICIENT_MATERIAL
        };
        return Some(GameEnd {
            winner: outcome.winner.and_then(crate::color::from_name),
            reason,
        });
    }
    draw.map(|reason| GameEnd {
        winner: None,
        reason: reason.clone(),
    })
}

pub fn timeout_winner(pos: &VariantPosition, flagged: Color) -> Option<Color> {
    let winner = !flagged;
    (!pos.has_insufficient_material(winner)).then_some(winner)
}

fn ended(pos: &VariantPosition) -> bool {
    pos.is_variant_end() || pos.is_insufficient_material() || pos.legal_moves().is_empty()
}

fn repetition(mut pos: VariantPosition, moves: &[&str]) -> Option<Said> {
    let mut seen = rules::Repetitions::starting_at(&rules::make_fen(&pos));
    for &uci in moves {
        let Some(m) = rules::parse_uci(uci).and_then(|u| rules::legal_move(&pos, u)) else {
            break;
        };
        pos.play_unchecked(m);
        if seen.reached(&rules::make_fen(&pos)) {
            return Some(said::THREEFOLD_REPETITION);
        }
    }
    (!ended(&pos) && pos.halfmoves() >= 100).then_some(said::FIFTY_MOVE_RULE)
}

pub fn setup_draw_reason(variant: Variant, fen: &str, moves: &[&str]) -> Option<Said> {
    let replayed = replay::replay_setup(variant, fen, moves)?;
    if !variant.counts_repetition() {
        return None;
    }
    let start = rules::setup_start(variant, fen)?;
    let played: Vec<&str> = replayed.played.iter().map(|m| m.uci.as_str()).collect();
    repetition(start, &played)
}

crate::union!(
    GameStatus {
        Created = "created",
        Started = "started",
        Aborted = "aborted",
        Mate = "mate",
        Resign = "resign",
        Stalemate = "stalemate",
        Timeout = "timeout",
        Draw = "draw",
        OutOfTime = "outoftime",
        Cheat = "cheat",
        NoStart = "noStart",
        UnknownFinish = "unknownFinish",
        InsufficientMaterialClaim = "insufficientMaterialClaim",
        VariantEnd = "variantEnd",
    }
);

impl GameStatus {
    pub const fn in_progress(self) -> bool {
        matches!(self, GameStatus::Created | GameStatus::Started)
    }

    pub const fn aborted(self) -> bool {
        matches!(self, GameStatus::Aborted | GameStatus::NoStart)
    }

    pub const fn label(self) -> Option<Said> {
        Some(match self {
            GameStatus::Mate => said::CHECKMATE,
            GameStatus::Resign => said::RESIGNATION,
            GameStatus::OutOfTime => said::TIME_OUT,
            GameStatus::Timeout => said::LEFT_THE_GAME,
            GameStatus::Draw => said::DRAW_RESULT,
            GameStatus::Stalemate => said::STALEMATE,
            GameStatus::Aborted => said::ABORTED,
            GameStatus::NoStart => said::DID_NOT_START,
            GameStatus::Cheat => said::CHEAT_DETECTED,
            GameStatus::VariantEnd => said::VARIANT_WIN,
            _ => return None,
        })
    }
}

pub fn is_game_in_progress(status: Option<&Value>) -> bool {
    js::falsy(status)
        || status
            .and_then(Value::as_str)
            .and_then(GameStatus::from_key)
            .is_some_and(GameStatus::in_progress)
}

pub fn status_label(status: &Named<GameStatus>) -> Said {
    status
        .known()
        .and_then(GameStatus::label)
        .unwrap_or_else(|| Said::data(status.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fifty_move_rule_draws_only_a_game_that_goes_on() {
        let reason = |fen: &str| setup_draw_reason(Variant::Standard, fen, &[]);
        assert_eq!(
            reason("4k3/8/8/8/8/8/8/R3K3 w - - 100 80"),
            Some(said::FIFTY_MOVE_RULE)
        );
        assert_eq!(reason("4k3/8/8/8/8/8/8/R3K3 w - - 99 80"), None);
        let bare_kings = "4k3/8/8/8/8/8/8/4K3 w - - 100 80";
        let black_stalemated = "7k/5Q2/6K1/8/8/8/8/8 b - - 100 90";
        let black_mated = "7k/5Q1R/6K1/8/8/8/8/8 b - - 100 90";
        assert_eq!(reason(bare_kings), None);
        assert_eq!(reason(black_stalemated), None);
        assert_eq!(reason(black_mated), None);
    }

    #[test]
    fn a_three_check_position_repeats_only_with_the_same_checks_left() {
        let start = "7k/8/8/8/8/8/8/R3K3 w - - 0 1";
        let checking_twice = [
            "a1a8", "h8h7", "a8a1", "h7h8", "a1a8", "h8h7", "a8a1", "h7h8",
        ];
        assert_eq!(
            setup_draw_reason(Variant::Standard, start, &checking_twice),
            Some(said::THREEFOLD_REPETITION)
        );
        assert_eq!(
            setup_draw_reason(Variant::ThreeCheck, start, &checking_twice),
            None
        );
    }
}
