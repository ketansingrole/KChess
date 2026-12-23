use serde::{Deserialize, Serialize};

const WEIGHTS: [f64; 21] = [
    0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
    0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
];
const LEAST_STABILITY: f64 = 0.001;
const MOST_STABILITY: f64 = 36_500.;
const LEAST_DIFFICULTY: f64 = 1.;
const MOST_DIFFICULTY: f64 = 10.;
const REMEMBERED_WHEN_DUE: f64 = 0.9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Grade {
    Again = 1,
    Good = 3,
    Easy = 4,
}

impl Grade {
    fn number(self) -> f64 {
        f64::from(self as u8)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub stability: f64,
    pub difficulty: f64,
}

impl Memory {
    pub(crate) fn first(grade: Grade) -> Memory {
        Memory {
            stability: WEIGHTS[grade as usize - 1],
            difficulty: first_difficulty(grade),
        }
        .bounded()
    }

    pub(crate) fn from_sm2(ease: f64, interval_days: f64) -> Memory {
        let stability = interval_days.max(LEAST_STABILITY);
        let grown = WEIGHTS[8].exp()
            * stability.powf(-WEIGHTS[9])
            * ((1. - REMEMBERED_WHEN_DUE) * WEIGHTS[10]).exp_m1();
        Memory {
            stability,
            difficulty: 11. - (ease - 1.) / grown,
        }
        .bounded()
    }

    pub(crate) fn reviewed(self, grade: Grade, days: f64) -> Memory {
        let days = days.max(0.).round();
        let stability = if days == 0. {
            self.same_day(grade)
        } else if grade == Grade::Again {
            self.forgotten(days)
        } else {
            self.recalled(days)
        };
        Memory {
            stability,
            difficulty: self.next_difficulty(grade),
        }
        .bounded()
    }

    pub(crate) fn days_until_due(self) -> f64 {
        self.stability
    }

    pub(crate) fn is_valid(self) -> bool {
        self.stability.is_finite() && self.difficulty.is_finite() && self.bounded() == self
    }

    fn bounded(self) -> Memory {
        Memory {
            stability: self.stability.clamp(LEAST_STABILITY, MOST_STABILITY),
            difficulty: self.difficulty.clamp(LEAST_DIFFICULTY, MOST_DIFFICULTY),
        }
    }

    fn recall(self, days: f64) -> f64 {
        let decay = -WEIGHTS[20];
        let factor = REMEMBERED_WHEN_DUE.powf(1. / decay) - 1.;
        (days / self.stability * factor + 1.).powf(decay)
    }

    fn recalled(self, days: f64) -> f64 {
        let forgotten = 1. - self.recall(days);
        let growth = WEIGHTS[8].exp()
            * (11. - self.difficulty)
            * self.stability.powf(-WEIGHTS[9])
            * (forgotten * WEIGHTS[10]).exp_m1();
        self.stability * (growth + 1.)
    }

    fn forgotten(self, days: f64) -> f64 {
        let forgotten = 1. - self.recall(days);
        let left = WEIGHTS[11]
            * self.difficulty.powf(-WEIGHTS[12])
            * ((self.stability + 1.).powf(WEIGHTS[13]) - 1.)
            * (forgotten * WEIGHTS[14]).exp();
        left.min(self.stability / (WEIGHTS[17] * WEIGHTS[18]).exp())
    }

    fn same_day(self, grade: Grade) -> f64 {
        let change = (WEIGHTS[17] * (grade.number() - 3. + WEIGHTS[18])).exp()
            * self.stability.powf(-WEIGHTS[19]);
        self.stability
            * if grade == Grade::Again {
                change
            } else {
                change.max(1.)
            }
    }

    fn next_difficulty(self, grade: Grade) -> f64 {
        let change = -WEIGHTS[6] * (grade.number() - 3.);
        let moved = self.difficulty + (10. - self.difficulty) / 9. * change;
        WEIGHTS[7] * first_difficulty(Grade::Easy) + (1. - WEIGHTS[7]) * moved
    }
}

fn first_difficulty(grade: Grade) -> f64 {
    WEIGHTS[4] - (WEIGHTS[5] * (grade.number() - 1.)).exp() + 1.
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(memory: Memory, (stability, difficulty): (f64, f64), what: &str) {
        assert!(
            (memory.stability / stability - 1.).abs() < 1e-3
                && (memory.difficulty - difficulty).abs() < 1e-3,
            "{what}: {memory:?} for {stability} {difficulty}"
        );
    }

    #[test]
    fn a_card_is_due_when_nine_in_ten_are_still_remembered() {
        let memory = Memory::first(Grade::Good);
        assert!((memory.recall(memory.days_until_due()) - 0.9).abs() < 1e-12);
    }

    #[test]
    fn a_longer_wait_answered_right_is_remembered_longer() {
        let memory = Memory::first(Grade::Good);
        let soon = memory.reviewed(Grade::Good, 2.);
        let late = memory.reviewed(Grade::Good, 20.);
        assert!(memory.stability < soon.stability && soon.stability < late.stability);
        assert!(memory.reviewed(Grade::Again, 20.).stability < memory.stability);
    }

    #[test]
    fn memories_match_the_reference_implementation() {
        use Grade::{Again, Good};
        type Case<'a> = (&'a [(Grade, f64)], (f64, f64));
        let cases: [Case; 5] = [
            (&[(Good, 0.)], (2.3065, 2.118_104)),
            (&[(Again, 0.)], (0.212, 6.4133)),
            (
                &[(Good, 0.), (Good, 2.), (Good, 11.), (Good, 50.)],
                (169.960_02, 2.097_455_3),
            ),
            (
                &[(Good, 0.), (Good, 2.), (Again, 11.), (Good, 0.), (Good, 1.)],
                (3.595_69, 7.367_923),
            ),
            (
                &[
                    (Good, 0.),
                    (Good, 9.),
                    (Again, 60.),
                    (Again, 0.),
                    (Again, 3.),
                    (Good, 1.),
                ],
                (0.862_744_3, 9.684_163),
            ),
        ];
        for (answers, expected) in cases {
            let memory = answers[1..]
                .iter()
                .fold(Memory::first(answers[0].0), |memory, (grade, days)| {
                    memory.reviewed(*grade, *days)
                });
            close(memory, expected, &format!("{answers:?}"));
        }
    }

    #[test]
    fn an_sm2_card_keeps_its_interval_and_a_harder_one_is_harder() {
        let easy = Memory::from_sm2(2.5, 30.);
        let hard = Memory::from_sm2(1.3, 30.);
        assert_eq!(easy.stability, 30.);
        assert!(easy.difficulty < hard.difficulty);
        close(easy, (30., 6.093_398), "ease 2.5");
        close(hard, (30., 10.), "ease 1.3");
    }
}
