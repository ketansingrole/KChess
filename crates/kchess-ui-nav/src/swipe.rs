use gpui_kit::TouchPhase;

const LOCK_TRAVEL: f32 = 10.;
const VERTICAL_TRAVEL: f32 = 20.;
const DOMINANT_AXIS_RATIO: f32 = 2.;
const DIAGONAL_SCROLL_TRAVEL: f32 = 56.;
pub(crate) const THRESHOLD: f32 = 100.;
const DISARM_RATIO: f32 = 0.8;
const SHIFT_MAX: f32 = 28.;
const BLOCKED_SHIFT_MAX: f32 = 8.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Pending,
    Horizontal,
    Armed,
    IgnoredUntilLift,
}

pub type Direction = i8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Nothing,
    Feedback {
        direction: Direction,
        progress: f32,
        ready: bool,
        blocked: bool,
        shift: f32,
    },
    Clear,
    Go(Direction),
}

#[derive(Debug)]
pub struct Swipe {
    state: State,
    dx: f32,
    dy: f32,
}

impl Default for Swipe {
    fn default() -> Swipe {
        Swipe {
            state: State::Pending,
            dx: 0.,
            dy: 0.,
        }
    }
}

impl Swipe {
    fn reset(&mut self) {
        *self = Swipe::default();
    }

    pub fn event(
        &mut self,
        phase: TouchPhase,
        dx: f32,
        dy: f32,
        can_go: impl Fn(Direction) -> bool,
    ) -> Outcome {
        match phase {
            TouchPhase::Started => {
                let was = self.state;
                self.reset();
                if was == State::Pending {
                    Outcome::Nothing
                } else {
                    Outcome::Clear
                }
            }
            TouchPhase::Ended => {
                let outcome = match self.state {
                    State::Armed => Outcome::Go(self.direction()),
                    State::Horizontal => Outcome::Clear,
                    _ => Outcome::Nothing,
                };
                self.state = State::IgnoredUntilLift;
                self.dx = 0.;
                self.dy = 0.;
                outcome
            }
            TouchPhase::Cancelled => {
                let shown = matches!(self.state, State::Horizontal | State::Armed);
                self.state = State::IgnoredUntilLift;
                if shown {
                    Outcome::Clear
                } else {
                    Outcome::Nothing
                }
            }
            TouchPhase::Moved => self.moved(dx, dy, can_go),
        }
    }

    fn direction(&self) -> Direction {
        if self.dx > 0. { -1 } else { 1 }
    }

    fn moved(&mut self, dx: f32, dy: f32, can_go: impl Fn(Direction) -> bool) -> Outcome {
        if self.state == State::IgnoredUntilLift {
            return Outcome::Nothing;
        }
        self.dx += dx;
        self.dy += dy;
        let (x, y) = (self.dx.abs(), self.dy.abs());
        if self.state == State::Pending {
            if y >= VERTICAL_TRAVEL && y > x * DOMINANT_AXIS_RATIO {
                self.state = State::IgnoredUntilLift;
                return Outcome::Nothing;
            }
            if x >= LOCK_TRAVEL && x > y * DOMINANT_AXIS_RATIO {
                self.state = State::Horizontal;
            } else if x.max(y) >= DIAGONAL_SCROLL_TRAVEL {
                self.state = State::IgnoredUntilLift;
                return Outcome::Nothing;
            } else {
                return Outcome::Nothing;
            }
        }
        let direction = self.direction();
        let allowed = can_go(direction);
        if allowed && x >= THRESHOLD {
            self.state = State::Armed;
        } else if self.state == State::Armed && x < THRESHOLD * DISARM_RATIO {
            self.state = State::Horizontal;
        }
        if !allowed {
            self.state = State::Horizontal;
        }
        let ratio = x / THRESHOLD;
        let reach = if allowed {
            SHIFT_MAX
        } else {
            BLOCKED_SHIFT_MAX
        };
        Outcome::Feedback {
            direction,
            progress: ratio.min(1.),
            ready: self.state == State::Armed,
            blocked: !allowed,
            shift: -f32::from(direction) * reach * (1. - (-ratio).exp()),
        }
    }
}

#[derive(Debug)]
pub struct History<T: Copy + PartialEq> {
    back: Vec<T>,
    forward: Vec<T>,
}

impl<T: Copy + PartialEq> Default for History<T> {
    fn default() -> History<T> {
        History {
            back: Vec::new(),
            forward: Vec::new(),
        }
    }
}

impl<T: Copy + PartialEq> History<T> {
    pub fn visit(&mut self, from: T, to: T) {
        if from == to {
            return;
        }
        self.back.push(from);
        self.forward.clear();
    }

    pub fn can_go(&self, direction: Direction) -> bool {
        if direction < 0 {
            !self.back.is_empty()
        } else {
            !self.forward.is_empty()
        }
    }

    pub fn go(&mut self, direction: Direction, current: T) -> Option<T> {
        let (from, to) = if direction < 0 {
            (&mut self.back, &mut self.forward)
        } else {
            (&mut self.forward, &mut self.back)
        };
        let page = from.pop()?;
        to.push(current);
        Some(page)
    }
}

#[cfg(test)]
mod tests {
    use super::History;
    use super::Outcome;
    use super::Swipe;
    use super::THRESHOLD;
    use gpui_kit::TouchPhase;

    fn swipe(steps: &[(f32, f32)], can_go: bool) -> Vec<Outcome> {
        let mut swipe = Swipe::default();
        let mut out = vec![swipe.event(TouchPhase::Started, 0., 0., |_| can_go)];
        for &(dx, dy) in steps {
            out.push(swipe.event(TouchPhase::Moved, dx, dy, |_| can_go));
        }
        out.push(swipe.event(TouchPhase::Ended, 0., 0., |_| can_go));
        out
    }

    #[test]
    fn a_long_swipe_right_goes_back() {
        let out = swipe(&[(20., 1.); 6], true);
        assert_eq!(*out.last().unwrap(), Outcome::Go(-1));
        let left = swipe(&[(-20., 0.); 6], true);
        assert_eq!(*left.last().unwrap(), Outcome::Go(1));
    }

    #[test]
    fn a_short_swipe_or_a_scroll_does_nothing() {
        let short = swipe(&[(20., 0.), (20., 0.)], true);
        assert_eq!(*short.last().unwrap(), Outcome::Clear);
        let scroll = swipe(&[(1., 30.), (60., 0.), (60., 0.)], true);
        assert!(scroll.iter().all(|o| *o == Outcome::Nothing));
    }

    #[test]
    fn nowhere_to_go_never_commits() {
        let out = swipe(&[(30., 0.); 6], false);
        assert_eq!(*out.last().unwrap(), Outcome::Clear);
        assert!(
            out.iter()
                .any(|o| matches!(o, Outcome::Feedback { blocked: true, .. }))
        );
    }

    #[test]
    fn coming_back_below_the_threshold_disarms() {
        let mut steps = vec![(30., 0.); 4];
        steps.push((-(120. - THRESHOLD * 0.7), 0.));
        let out = swipe(&steps, true);
        assert_eq!(*out.last().unwrap(), Outcome::Clear);
    }

    #[test]
    fn history_goes_back_and_forward() {
        let mut history = History::default();
        history.visit(1, 2);
        history.visit(2, 3);
        assert!(history.can_go(-1) && !history.can_go(1));
        assert_eq!(history.go(-1, 3), Some(2));
        assert_eq!(history.go(1, 2), Some(3));
        history.go(-1, 3);
        history.visit(2, 4);
        assert!(!history.can_go(1));
    }
}
