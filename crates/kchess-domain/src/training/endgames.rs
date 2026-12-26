use serde::{Deserialize, Serialize};

use crate::color::{self, Color};
use crate::said::{self, Said};
use crate::{position, rules};

crate::union!(
    EndgameGoal {
        Win = "win",
        Draw = "draw",
    }
);

crate::union!(
    SlippedTo {
        Draw = "draw",
        Loss = "loss",
    }
);

pub mod group {
    pub const BASIC_MATES: &str = "Basic mates";
    pub const PAWN_ENDINGS: &str = "Pawn endings";
    pub const ROOK_ENDINGS: &str = "Rook endings";
    pub const WINS_LET_GO: &str = "wins-let-go";
    pub const DRAWS_LET_GO: &str = "draws-let-go";
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EndgameDrill {
    pub id: String,
    pub title: String,
    pub group: String,
    pub fen: String,
    #[serde(with = "color::by_name")]
    #[schemars(with = "color::ColorName")]
    pub player: Color,
    pub goal: EndgameGoal,
    pub level: String,
    pub idea: String,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub over: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub success: Option<bool>,
    pub title: Said,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Said>,
    pub turn: &'static str,
    pub fen: String,
}

pub fn evaluate<S: AsRef<str>>(
    fen: &str,
    moves: &[S],
    player: Color,
    goal: EndgameGoal,
) -> Result<Status, crate::refusal::Refusal> {
    let player = color::name(player);
    let start =
        rules::standard_from_fen(fen).ok_or(crate::refusal::Refusal::InvalidDrillPosition)?;
    let mut seen = rules::Repetitions::starting_at(&rules::make_fen(&start));
    let (after, line) = position::line(start, moves, false);
    let mut repeated = false;
    for step in &line {
        repeated |= seen.reached(&step.fen);
    }
    let pos = match line.last() {
        Some(last) => rules::standard_from_fen(&last.fen)
            .ok_or(crate::refusal::Refusal::InvalidDrillPosition)?,
        None => after,
    };
    let info = position::info(&pos);
    let turn = info.turn;
    if info.checkmate {
        let won = turn != player;
        return Ok(Status {
            over: true,
            success: Some(won),
            title: if won {
                said::CHECKMATE_WELL_DONE
            } else {
                said::YOU_WERE_CHECKMATED
            },
            detail: (!won).then_some(said::TRY_THE_POSITION_AGAIN),
            turn,
            fen: info.fen,
        });
    }
    let drawn = if info.stalemate {
        Some("stalemate")
    } else if info.insufficient {
        Some("insufficient")
    } else if repeated {
        Some("repetition")
    } else if info.halfmoves >= 100 {
        Some("fifty")
    } else {
        None
    };
    if let Some(drawn) = drawn {
        let success = goal == EndgameGoal::Draw;
        return Ok(Status {
            over: true,
            success: Some(success),
            title: if success {
                said::draw_held_by(drawn)
            } else {
                said::drawn_by(drawn)
            },
            detail: Some(if success {
                said::THAT_IS_THE_RESULT_TO_AIM_FOR
            } else {
                said::THIS_POSITION_IS_WINNING_TRY_AGAIN
            }),
            turn,
            fen: info.fen,
        });
    }
    Ok(Status {
        over: false,
        success: None,
        title: if info.check {
            said::CHECK
        } else {
            said::side_to_play(turn)
        },
        detail: None,
        turn,
        fen: info.fen,
    })
}

pub fn san_from<S: AsRef<str>>(fen: &str, moves: &[S]) -> Vec<String> {
    rules::standard_from_fen(fen)
        .map(|start| {
            position::line(start, moves, false)
                .1
                .into_iter()
                .map(|step| step.san)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moves(list: &[&str]) -> Vec<String> {
        list.iter().map(|m| (*m).to_string()).collect()
    }

    #[test]
    fn mate_stalemate_and_repetition() {
        let mated = evaluate(
            "7k/5Q2/6K1/8/8/8/8/8 w - - 0 1",
            &moves(&["f7g7"]),
            Color::White,
            EndgameGoal::Win,
        )
        .unwrap();
        assert_eq!((mated.over, mated.success), (true, Some(true)));
        let stale = evaluate(
            "7k/8/6K1/8/8/8/8/5Q2 w - - 0 1",
            &moves(&["f1f7"]),
            Color::White,
            EndgameGoal::Win,
        )
        .unwrap();
        assert_eq!((stale.over, stale.success), (true, Some(false)));
        let held = evaluate(
            "7k/8/6K1/8/8/8/8/5Q2 w - - 0 1",
            &moves(&["f1f7"]),
            Color::Black,
            EndgameGoal::Draw,
        )
        .unwrap();
        assert_eq!((held.over, held.success), (true, Some(true)));
        let repeated = evaluate(
            "4k3/8/8/8/8/8/8/3QK3 w - - 0 1",
            &moves(&[
                "d1d2", "e8f8", "d2d1", "f8e8", "d1d2", "e8f8", "d2d1", "f8e8",
            ]),
            Color::White,
            EndgameGoal::Win,
        )
        .unwrap();
        assert!(repeated.title.english().contains("repetition"));
    }
}
