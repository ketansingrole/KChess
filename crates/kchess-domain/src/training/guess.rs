use serde::{Deserialize, Serialize};

use crate::review::js_exp;

pub(crate) const FULL_POINTS: u32 = 5;

const CLAMP_CP: i32 = 1000;
const MATE_CP: i32 = 100_000;

const BANDS: [(u32, Grade, u32); 3] = [
    (20, Grade::Best, 4),
    (50, Grade::Good, 2),
    (100, Grade::Fair, 1),
];

const FLAWS: [(f64, Flaw); 3] = [
    (0.3, Flaw::Blunder),
    (0.2, Flaw::Mistake),
    (0.1, Flaw::Inaccuracy),
];

const WENT_WRONG: Flaw = Flaw::Mistake;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Eval {
    Cp(i32),
    Mate(i32),
}

impl Eval {
    pub fn for_side(self, white: bool) -> Eval {
        if white {
            return self;
        }
        match self {
            Eval::Cp(cp) => Eval::Cp(-cp),
            Eval::Mate(moves) => Eval::Mate(-moves),
        }
    }

    fn centipawns(self) -> i32 {
        let raw = match self {
            Eval::Cp(cp) => cp,
            Eval::Mate(moves) if moves <= 0 => -MATE_CP - moves,
            Eval::Mate(moves) => MATE_CP - moves,
        };
        raw.clamp(-CLAMP_CP, CLAMP_CP)
    }

    fn chances(self) -> f64 {
        let curve = |cp: f64| 2. / (1. + js_exp(-0.003_682_08 * cp)) - 1.;
        match self {
            Eval::Mate(0) => -1.,
            Eval::Mate(moves) => {
                let cp = f64::from(21 - moves.abs().min(10)) * 100.;
                curve(if moves > 0 { cp } else { -cp })
            }
            Eval::Cp(cp) => curve(f64::from(cp.clamp(-CLAMP_CP, CLAMP_CP))),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Evals {
    pub best: Option<Eval>,
    pub guessed: Option<Eval>,
    pub played: Option<Eval>,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Flaw {
    Inaccuracy,
    Mistake,
    Blunder,
}

impl Flaw {
    pub fn glyph(self) -> &'static str {
        match self {
            Flaw::Inaccuracy => "?!",
            Flaw::Mistake => "?",
            Flaw::Blunder => "??",
        }
    }

    pub fn label(self) -> crate::said::Said {
        match self {
            Flaw::Inaccuracy => crate::said::AN_INACCURACY,
            Flaw::Mistake => crate::said::A_MISTAKE,
            Flaw::Blunder => crate::said::A_BLUNDER,
        }
    }

    pub fn went_wrong(self) -> bool {
        self >= WENT_WRONG
    }
}

pub(crate) fn flaw(best: Eval, after: Eval) -> Option<Flaw> {
    let lost = best.chances() - after.chances();
    FLAWS
        .iter()
        .find(|(most, _)| lost >= *most)
        .map(|(_, flaw)| *flaw)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Grade {
    Master,
    Played,
    Better,
    Best,
    Good,
    Fair,
    Miss,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Judged {
    pub grade: Grade,
    pub points: u32,
    pub loss: Option<u32>,
    pub flaw: Option<Flaw>,
}

pub(crate) fn loss(best: Eval, after: Eval) -> u32 {
    (best.centipawns() - after.centipawns())
        .max(0)
        .unsigned_abs()
}

fn banded(loss: u32) -> (Grade, u32) {
    BANDS
        .iter()
        .find(|(most, _, _)| loss <= *most)
        .map_or((Grade::Miss, 0), |(_, grade, points)| (*grade, *points))
}

pub fn judge(guess: &str, played: &str, evals: Evals) -> Judged {
    let flaw = evals
        .best
        .zip(evals.played)
        .and_then(|(best, after)| flaw(best, after));
    if guess == played {
        let lost = evals
            .best
            .zip(evals.played)
            .map(|(best, after)| loss(best, after));
        return match flaw.filter(|flaw| flaw.went_wrong()) {
            None => Judged {
                grade: Grade::Master,
                points: FULL_POINTS,
                loss: lost.or(Some(0)),
                flaw,
            },
            Some(_) => Judged {
                grade: Grade::Played,
                points: lost.map_or(0, |lost| banded(lost).1),
                loss: lost,
                flaw,
            },
        };
    }
    let Some((best, guessed)) = evals.best.zip(evals.guessed) else {
        return Judged {
            grade: Grade::Miss,
            points: 0,
            loss: None,
            flaw,
        };
    };
    let lost = loss(best, guessed);
    let (grade, points) = match banded(lost) {
        (Grade::Best, _) if flaw.is_some_and(Flaw::went_wrong) => (Grade::Better, FULL_POINTS),
        banded => banded,
    };
    Judged {
        grade,
        points,
        loss: Some(lost),
        flaw,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Closeness {
    None,
    Master,
    Close,
    Fair,
    Far,
}

impl Closeness {
    pub fn label(self) -> crate::said::Said {
        match self {
            Closeness::None => crate::said::NO_MOVES_GUESSED,
            Closeness::Master => crate::said::SPOT_ON,
            Closeness::Close => crate::said::CLOSE,
            Closeness::Fair => crate::said::SOME_WAY_OFF,
            Closeness::Far => crate::said::FAR_OFF,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub points: u32,
    pub most: u32,
    pub matched: u32,
    pub better: u32,
    pub flawed: u32,
    pub guesses: u32,
    pub percent: u32,
    pub closeness: Closeness,
}

pub fn summarize(guesses: &[Judged]) -> Summary {
    let count = |keep: fn(&Judged) -> bool| {
        u32::try_from(guesses.iter().filter(|guess| keep(guess)).count()).unwrap_or(u32::MAX)
    };
    let guessed = u32::try_from(guesses.len()).unwrap_or(u32::MAX);
    let points = guesses.iter().map(|guess| guess.points).sum::<u32>();
    let most = guessed.saturating_mul(FULL_POINTS);
    let percent = if most == 0 {
        0
    } else {
        ((f64::from(points) * 100. / f64::from(most)).round()) as u32
    };
    let closeness = match percent {
        _ if most == 0 => Closeness::None,
        80.. => Closeness::Master,
        60.. => Closeness::Close,
        35.. => Closeness::Fair,
        _ => Closeness::Far,
    };
    Summary {
        points,
        most,
        matched: count(|guess| matches!(guess.grade, Grade::Master | Grade::Played)),
        better: count(|guess| guess.grade == Grade::Better),
        flawed: count(|guess| guess.flaw.is_some_and(Flaw::went_wrong)),
        guesses: guessed,
        percent,
        closeness,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn castling_either_way_is_the_move_played() {
        let castles = crate::rules::standard_from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1")
            .expect("a position");
        let short = |uci| crate::position::canonical_uci(&castles, uci).expect("castling");
        assert_eq!(
            judge(&short("e1h1"), &short("e1g1"), Evals::default()).grade,
            Grade::Master
        );
        assert!(crate::position::same_move(&castles, "e1h1", "e1g1"));
        assert!(!crate::position::same_move(&castles, "e1g1", "e1c1"));
    }

    #[test]
    fn a_rook_move_is_not_castling() {
        let rook =
            crate::rules::standard_from_fen("1k6/8/8/8/8/8/8/K3R3 w - - 0 1").expect("a position");
        assert!(!crate::position::same_move(&rook, "e1h1", "e1g1"));
        let guessed = crate::position::canonical_uci(&rook, "e1h1").expect("a rook move");
        assert_ne!(
            judge(&guessed, "e1g1", Evals::default()).grade,
            Grade::Master
        );
    }
}
