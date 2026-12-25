pub const EVERY_SECONDS: f64 = 15.0;

#[derive(Debug, Clone, Copy)]
struct Asked {
    at: f64,
    after_finish: bool,
}

#[derive(Debug, Clone)]
pub struct WatchChat<T> {
    game: Option<String>,
    finished: bool,
    lines: Vec<T>,
    asked: Option<Asked>,
    turn: u64,
}

impl<T> Default for WatchChat<T> {
    fn default() -> Self {
        WatchChat {
            game: None,
            finished: false,
            lines: Vec::new(),
            asked: None,
            turn: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    pub game: String,
    turn: u64,
}

impl<T> WatchChat<T> {
    pub fn frame(&mut self, game: &str, finished: bool, now: f64) -> Option<Read> {
        if self.game.as_deref() != Some(game) {
            self.game = Some(game.to_string());
            self.lines.clear();
            self.asked = None;
        }
        self.finished = finished;
        self.tick(now)
    }

    pub fn tick(&mut self, now: f64) -> Option<Read> {
        let game = self.game.clone()?;
        let due = match self.asked {
            None => true,
            Some(asked) if self.finished => !asked.after_finish,
            Some(asked) => now - asked.at >= EVERY_SECONDS,
        };
        if !due {
            return None;
        }
        self.asked = Some(Asked {
            at: now,
            after_finish: self.finished,
        });
        self.turn += 1;
        Some(Read {
            game,
            turn: self.turn,
        })
    }

    pub fn next_due(&self) -> Option<f64> {
        match self.asked {
            Some(Asked {
                after_finish: true, ..
            }) => None,
            Some(_) if self.finished => Some(0.0),
            Some(asked) => Some(asked.at + EVERY_SECONDS),
            None => self.game.as_ref().map(|_| 0.0),
        }
    }

    pub fn settle(&mut self, read: &Read, answer: Option<Vec<T>>) -> bool {
        if read.turn != self.turn || self.game.as_deref() != Some(read.game.as_str()) {
            return false;
        }
        match answer {
            Some(lines) => {
                self.lines = lines;
                true
            }
            None => false,
        }
    }

    pub fn lines(&self) -> &[T] {
        &self.lines
    }

    pub fn clear(&mut self) {
        self.game = None;
        self.finished = false;
        self.lines.clear();
        self.asked = None;
        self.turn += 1;
    }
}
