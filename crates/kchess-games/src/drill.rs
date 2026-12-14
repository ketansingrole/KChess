use std::time::{Duration, Instant};

use kchess_domain::training::rush::format_run_clock;

const LOW_TIME: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Stage {
    #[default]
    Idle,
    Running,
    Over,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunTurn(u64);

#[derive(Default)]
pub struct TimedRun {
    stage: Stage,
    started: Option<Instant>,
    total: Option<Duration>,
    stopped_at: Option<Duration>,
    turn: u64,
    best: bool,
}

impl TimedRun {
    pub fn begin(&mut self, seconds: u32, now: Instant) {
        *self = TimedRun {
            stage: Stage::Running,
            started: Some(now),
            total: (seconds > 0).then(|| Duration::from_secs(u64::from(seconds))),
            stopped_at: None,
            turn: self.turn + 1,
            best: false,
        };
    }

    pub fn end(&mut self, now: Instant) -> bool {
        if !self.running() {
            return false;
        }
        let elapsed = self.elapsed(now);
        self.stopped_at = Some(self.total.map_or(elapsed, |total| total.min(elapsed)));
        self.stage = Stage::Over;
        true
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    pub fn running(&self) -> bool {
        self.stage == Stage::Running
    }

    pub fn takes_answers(&self, now: Instant) -> bool {
        self.running() && !self.expired(now)
    }

    pub fn untimed(&self) -> bool {
        self.total.is_none()
    }

    pub fn expired(&self, now: Instant) -> bool {
        self.left(now).is_some_and(|left| left.is_zero())
    }

    pub fn low(&self, now: Instant) -> bool {
        self.left(now).is_some_and(|left| left < LOW_TIME)
    }

    pub fn clock(&self, now: Instant) -> String {
        let shown = self.left(now).unwrap_or_else(|| self.elapsed(now));
        format_run_clock(shown.as_millis() as f64)
    }

    pub fn turn(&self) -> RunTurn {
        RunTurn(self.turn)
    }

    pub fn saved(&mut self, turn: RunTurn, best: bool) {
        if turn == self.turn() {
            self.best = best;
        }
    }

    pub fn is_best(&self) -> bool {
        self.best && !self.untimed()
    }

    fn elapsed(&self, now: Instant) -> Duration {
        self.stopped_at
            .or_else(|| {
                self.started
                    .map(|started| now.saturating_duration_since(started))
            })
            .unwrap_or_default()
    }

    fn left(&self, now: Instant) -> Option<Duration> {
        self.started?;
        Some(self.total?.saturating_sub(self.elapsed(now)))
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Tally {
    pub score: u32,
    pub mistakes: u32,
}

impl Tally {
    pub fn record(&mut self, correct: bool) {
        if correct {
            self.score += 1;
        } else {
            self.mistakes += 1;
        }
    }

    pub fn accuracy(&self) -> u32 {
        let total = self.score + self.mistakes;
        if total == 0 {
            0
        } else {
            (f64::from(self.score) / f64::from(total) * 100.).round() as u32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn begun(seconds: u32) -> (TimedRun, Instant) {
        let now = Instant::now();
        let mut run = TimedRun::default();
        run.begin(seconds, now);
        (run, now)
    }

    #[test]
    fn an_answer_after_the_time_is_up_is_not_taken() {
        let (mut run, start) = begun(30);
        assert!(run.takes_answers(start + Duration::from_millis(29_999)));
        assert!(!run.takes_answers(start + Duration::from_secs(30)));
        assert!(run.running(), "the run still has to be ended and saved");
        assert!(run.end(start + Duration::from_secs(31)));
        assert!(!run.end(start + Duration::from_secs(31)), "a run ends once");
        assert!(!run.takes_answers(start));
    }

    #[test]
    fn an_untimed_run_counts_up_and_never_runs_out() {
        let (mut run, start) = begun(0);
        let later = start + Duration::from_secs(3_600);
        assert!(run.takes_answers(later) && !run.low(later));
        run.end(start + Duration::from_secs(75));
        assert_eq!(run.clock(later), "1:15");
    }

    #[test]
    fn a_late_save_says_nothing_about_the_next_run() {
        let (mut run, start) = begun(30);
        let first = run.turn();
        run.end(start + Duration::from_secs(30));
        run.begin(30, start + Duration::from_secs(31));
        run.saved(first, true);
        assert!(!run.is_best());
        run.saved(run.turn(), true);
        assert!(run.is_best());
    }

    #[test]
    fn accuracy_is_the_share_answered_right() {
        let mut tally = Tally::default();
        assert_eq!(tally.accuracy(), 0);
        for right in [true, true, false] {
            tally.record(right);
        }
        assert_eq!(tally.accuracy(), 67);
    }
}
