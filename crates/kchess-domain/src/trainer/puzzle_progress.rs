use serde::{Deserialize, Serialize};

use crate::training::repetition::{self, Card, DAY_MS};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Solved,
    Hinted,
    Partial,
    Missed,
    Revealed,
}

impl Outcome {
    pub fn name(self) -> &'static str {
        match self {
            Outcome::Solved => "solved",
            Outcome::Hinted => "hinted",
            Outcome::Partial => "partial",
            Outcome::Missed => "missed",
            Outcome::Revealed => "revealed",
        }
    }

    pub fn parse(name: &str) -> Option<Outcome> {
        [
            Outcome::Solved,
            Outcome::Hinted,
            Outcome::Partial,
            Outcome::Missed,
            Outcome::Revealed,
        ]
        .into_iter()
        .find(|outcome| outcome.name() == name)
    }

    pub(crate) fn solved(self) -> bool {
        matches!(self, Outcome::Solved | Outcome::Hinted)
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    pub win: bool,
    #[serde(default)]
    pub revealed: bool,
    #[serde(default)]
    pub hinted: bool,
    #[serde(default)]
    pub found: u32,
    #[serde(default)]
    pub wrong: u32,
    #[serde(default)]
    pub total: u32,
}

pub fn classify(verdict: &Verdict) -> Outcome {
    if verdict.win {
        return if verdict.hinted {
            Outcome::Hinted
        } else {
            Outcome::Solved
        };
    }
    if verdict.revealed && verdict.wrong == 0 {
        return Outcome::Revealed;
    }
    if verdict.found > 0 {
        Outcome::Partial
    } else {
        Outcome::Missed
    }
}

pub fn moves(outcome: Outcome, verdict: &Verdict) -> (u32, u32) {
    if outcome.solved() {
        let all = verdict.total.max(verdict.found);
        return (all, all);
    }
    (verdict.found, verdict.found + verdict.wrong)
}

pub(crate) use crate::calendar::day_number;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DayStreak {
    pub current: u32,
    pub best: u32,
}

pub fn day_streak<'a>(days: impl IntoIterator<Item = &'a str>, today: &str) -> DayStreak {
    let mut numbers: Vec<i64> = days.into_iter().filter_map(day_number).collect();
    numbers.sort_unstable();
    numbers.dedup();
    let mut streak = DayStreak::default();
    let mut run = 0u32;
    let mut previous: Option<i64> = None;
    for &day in &numbers {
        run = if previous == Some(day - 1) {
            run + 1
        } else {
            1
        };
        streak.best = streak.best.max(run);
        previous = Some(day);
    }
    let Some(today) = day_number(today) else {
        return streak;
    };
    let Some(live_run_end) = [today, today - 1]
        .into_iter()
        .find(|day| numbers.binary_search(day).is_ok())
    else {
        return streak;
    };
    streak.current = (0..)
        .take_while(|back| numbers.binary_search(&(live_run_end - back)).is_ok())
        .count() as u32;
    streak
}

pub fn review_card(attempts: impl IntoIterator<Item = (Outcome, f64)>) -> Option<Card> {
    let mut missed = false;
    let mut card = repetition::replay(attempts.into_iter().map(|(outcome, at)| {
        missed |= !outcome.solved();
        (outcome.solved(), at)
    }))?;
    if !missed {
        return None;
    }
    if last_answer_was_wrong(&card) {
        card.due += DAY_MS;
    }
    Some(card)
}

fn last_answer_was_wrong(card: &Card) -> bool {
    card.reps == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_every_move_by_its_first_try() {
        let mixed = Verdict {
            found: 1,
            wrong: 2,
            total: 3,
            ..Verdict::default()
        };
        assert_eq!(classify(&mixed), Outcome::Partial);
        assert_eq!(moves(classify(&mixed), &mixed), (1, 3));
        let all_wrong = Verdict {
            wrong: 3,
            total: 3,
            ..Verdict::default()
        };
        assert_eq!(classify(&all_wrong), Outcome::Missed);
        assert_eq!(moves(classify(&all_wrong), &all_wrong), (0, 3));
        let shown = Verdict {
            revealed: true,
            wrong: 1,
            total: 3,
            ..Verdict::default()
        };
        assert_eq!(classify(&shown), Outcome::Missed);
        assert_eq!(moves(classify(&shown), &shown), (0, 1));
    }

    #[test]
    fn streak_survives_until_today_ends_and_breaks_on_a_missed_day() {
        let days = ["2026-10-16", "2026-10-17", "2026-10-18"];
        assert_eq!(day_streak(days, "2026-10-19").current, 3);
        assert_eq!(
            day_streak(days, "2026-10-20"),
            DayStreak {
                current: 0,
                best: 3
            }
        );
        let gap = [
            "2026-10-14",
            "2026-10-15",
            "2026-10-17",
            "2026-10-18",
            "2026-10-19",
        ];
        assert_eq!(
            day_streak(gap, "2026-10-19"),
            DayStreak {
                current: 3,
                best: 3
            }
        );
        assert_eq!(day_streak([], "2026-10-19"), DayStreak::default());
        assert_eq!(day_streak(["junk"], "2026-10-19"), DayStreak::default());
    }

    #[test]
    fn a_missed_puzzle_comes_back_the_next_day_then_further_apart() {
        const DAY: f64 = DAY_MS;
        let t = 1_800_000_000_000.0;
        let due = |attempts: &[(Outcome, f64)]| {
            review_card(attempts.iter().copied()).map(|card| (card.due, card.reps, card.lapses))
        };
        assert_eq!(due(&[(Outcome::Missed, t)]), Some((t + DAY, 0, 1)));
        assert_eq!(due(&[(Outcome::Revealed, t)]), Some((t + DAY, 0, 1)));
        let solved_next_day = [(Outcome::Partial, t), (Outcome::Solved, t + DAY)];
        assert_eq!(due(&solved_next_day), Some((t + 3.0 * DAY, 1, 1)));
        let twice = [
            (Outcome::Partial, t),
            (Outcome::Solved, t + DAY),
            (Outcome::Hinted, t + 3.0 * DAY),
        ];
        assert_eq!(due(&twice), Some((t + 9.0 * DAY, 2, 1)));
        let again = [
            (Outcome::Missed, t),
            (Outcome::Solved, t + DAY),
            (Outcome::Missed, t + 2.0 * DAY),
        ];
        assert_eq!(due(&again), Some((t + 3.0 * DAY, 0, 2)));
        assert_eq!(
            due(&[(Outcome::Solved, t), (Outcome::Hinted, t + DAY)]),
            None
        );
        assert_eq!(due(&[]), None);
    }
}
