use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Top,
    Bottom,
}

impl Side {
    pub(crate) fn other(self) -> Side {
        match self {
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
        }
    }
}

pub(crate) const ENDINGS: [crate::said::Said; 3] = [
    crate::said::TOP_PLAYER_RAN_OUT_OF_TIME,
    crate::said::BOTTOM_PLAYER_RAN_OUT_OF_TIME,
    crate::said::CLOCK_SESSION,
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Faces<T> {
    pub top: T,
    pub bottom: T,
}

impl<T: Copy> Faces<T> {
    pub fn get(&self, side: Side) -> T {
        match side {
            Side::Top => self.top,
            Side::Bottom => self.bottom,
        }
    }

    pub(crate) fn set(&mut self, side: Side, value: T) {
        match side {
            Side::Top => self.top = value,
            Side::Bottom => self.bottom = value,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub minutes: f64,
    pub bottom_minutes: f64,
    pub increment: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OtbClock {
    pub config: Config,
    left: Faces<f64>,
    pub running: Option<Side>,
    pub flagged: Option<Side>,
    pub moves: Faces<u32>,
    started: f64,
    paused: Option<Side>,
    shown_start: Faces<f64>,
}

impl Default for OtbClock {
    fn default() -> OtbClock {
        OtbClock::new(Config {
            minutes: 5.,
            bottom_minutes: 5.,
            increment: 3.,
        })
    }
}

impl OtbClock {
    pub fn new(config: Config) -> OtbClock {
        let start = Faces {
            top: config.minutes * 60_000.,
            bottom: config.bottom_minutes * 60_000.,
        };
        OtbClock {
            config,
            left: start,
            running: None,
            flagged: None,
            moves: Faces { top: 0, bottom: 0 },
            started: 0.,
            paused: None,
            shown_start: start,
        }
    }

    pub fn left(&self, side: Side, at: f64) -> f64 {
        if self.running != Some(side) {
            return self.left.get(side);
        }
        (self.left.get(side) - (at - self.started)).max(0.)
    }

    pub fn expire(&mut self, at: f64) -> bool {
        let Some(side) = self.running else {
            return false;
        };
        if self.left(side, at) > 0. {
            return false;
        }
        self.left.set(side, 0.);
        self.flagged = Some(side);
        self.running = None;
        true
    }

    pub fn press(&mut self, side: Side, at: f64) -> bool {
        if self.flagged.is_some() {
            return false;
        }
        if self.expire(at) {
            return true;
        }
        if self.running.is_some_and(|running| running != side) {
            return false;
        }
        if self.running == Some(side) {
            let left = self.left(side, at) + self.config.increment * 1000.;
            self.left.set(side, left);
            self.moves.set(side, self.moves.get(side) + 1);
        }
        self.started = at;
        self.paused = None;
        self.running = Some(side.other());
        false
    }

    pub fn pause(&mut self, at: f64) -> bool {
        if self.expire(at) {
            return true;
        }
        let Some(side) = self.running else {
            return false;
        };
        self.left.set(side, self.left(side, at));
        self.paused = Some(side);
        self.running = None;
        false
    }

    pub fn reset(&mut self) {
        *self = OtbClock {
            started: self.started,
            ..OtbClock::new(self.config)
        };
    }

    pub fn start(&mut self, at: f64) -> bool {
        if self.flagged.is_some() {
            self.reset();
        }
        if self.running.is_some() {
            return false;
        }
        if let Some(side) = self.paused.take() {
            self.started = at;
            self.running = Some(side);
            return false;
        }
        self.press(Side::Top, at)
    }

    pub fn configure(&mut self, config: Config) {
        self.config = config;
        if self.running.is_some() || self.flagged.is_some() {
            return;
        }
        for (side, minutes) in [
            (Side::Top, config.minutes),
            (Side::Bottom, config.bottom_minutes),
        ] {
            let untouched =
                self.moves.get(side) == 0 && self.left.get(side) == self.shown_start.get(side);
            if minutes > 0. && untouched {
                self.left.set(side, minutes * 60_000.);
                self.shown_start.set(side, minutes * 60_000.);
            }
        }
    }

    pub fn has_play(&self) -> bool {
        self.moves.top + self.moves.bottom > 0 || self.flagged.is_some()
    }

    pub fn reason(&self) -> crate::said::Said {
        match self.flagged {
            Some(Side::Top) => crate::said::TOP_PLAYER_RAN_OUT_OF_TIME,
            Some(Side::Bottom) => crate::said::BOTTOM_PLAYER_RAN_OUT_OF_TIME,
            None => crate::said::CLOCK_SESSION,
        }
    }

    pub fn time_control(&self) -> String {
        format!(
            "{}+{} / {}+{}",
            self.config.bottom_minutes * 60.,
            self.config.increment,
            self.config.minutes * 60.,
            self.config.increment
        )
    }

    pub fn summary(&self) -> String {
        format!(
            "Bottom: {} moves · {}s left; Top: {} moves · {}s left",
            self.moves.bottom,
            (self.left.bottom / 1000.).ceil(),
            self.moves.top,
            (self.left.top / 1000.).ceil()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock() -> OtbClock {
        OtbClock::new(Config {
            minutes: 5.,
            bottom_minutes: 5.,
            increment: 3.,
        })
    }

    #[test]
    fn pressing_hands_the_turn_over_with_the_increment() {
        let mut clock = clock();
        assert!(!clock.start(0.));
        assert_eq!(clock.running, Some(Side::Bottom));
        assert_eq!(clock.left(Side::Bottom, 10_000.), 290_000.);
        assert!(!clock.press(Side::Top, 10_000.));
        assert_eq!(clock.running, Some(Side::Bottom));
        clock.press(Side::Bottom, 10_000.);
        assert_eq!(clock.left(Side::Bottom, 99_000.), 293_000.);
        assert_eq!(clock.moves.bottom, 1);
        assert_eq!(clock.running, Some(Side::Top));
    }

    #[test]
    fn a_pause_resumes_the_side_it_stopped() {
        let mut clock = clock();
        clock.start(0.);
        clock.press(Side::Bottom, 1_000.);
        clock.pause(2_000.);
        assert_eq!(clock.running, None);
        assert_eq!(clock.left(Side::Top, 50_000.), 299_000.);
        clock.start(50_000.);
        assert_eq!(clock.running, Some(Side::Top));
        assert_eq!(clock.left(Side::Top, 51_000.), 298_000.);
    }

    #[test]
    fn a_flag_falls_once_and_a_new_start_resets() {
        let mut clock = OtbClock::new(Config {
            minutes: 1.,
            bottom_minutes: 1.,
            increment: 0.,
        });
        clock.start(0.);
        assert!(clock.expire(60_000.));
        assert_eq!(clock.flagged, Some(Side::Bottom));
        assert!(!clock.expire(61_000.));
        assert!(!clock.press(Side::Bottom, 62_000.));
        assert_eq!(clock.reason(), crate::said::BOTTOM_PLAYER_RAN_OUT_OF_TIME);
        clock.start(70_000.);
        assert_eq!(clock.flagged, None);
        assert_eq!(clock.running, Some(Side::Bottom));
    }

    #[test]
    fn set_times_show_until_the_clock_is_used() {
        let mut clock = clock();
        clock.configure(Config {
            minutes: 10.,
            bottom_minutes: 3.,
            increment: 2.,
        });
        assert_eq!(clock.left(Side::Top, 0.), 600_000.);
        assert_eq!(clock.left(Side::Bottom, 0.), 180_000.);
        assert_eq!(clock.time_control(), "180+2 / 600+2");
        clock.start(0.);
        clock.configure(Config {
            minutes: 1.,
            bottom_minutes: 1.,
            increment: 0.,
        });
        assert_eq!(clock.left(Side::Top, 0.), 600_000.);
    }
}
