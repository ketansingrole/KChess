use std::time::{Duration, Instant};

use kchess_contracts::said::Said;
use kchess_contracts::types::{WatchFrame, WatchPhase};
use kchess_domain::variant::Setup;
use shakmaty::Color;

const MOST_EARLY_UPDATES_KEPT: usize = 8;

#[derive(Debug)]
enum FeedState<T> {
    Idle,
    Starting(Vec<(u64, T)>),
    Following(u64),
}

#[derive(Debug)]
pub struct Feed<T>(FeedState<T>);

impl<T> Default for Feed<T> {
    fn default() -> Self {
        Feed(FeedState::Idle)
    }
}

impl<T> Feed<T> {
    pub fn start(&mut self) -> Option<u64> {
        let before = self.stop();
        self.0 = FeedState::Starting(Vec::new());
        before
    }

    pub fn follow(&mut self, session: u64) -> Vec<T> {
        match std::mem::replace(&mut self.0, FeedState::Following(session)) {
            FeedState::Starting(early) => early
                .into_iter()
                .filter(|(of, _)| *of == session)
                .map(|(_, update)| update)
                .collect(),
            FeedState::Idle | FeedState::Following(_) => Vec::new(),
        }
    }

    pub fn stop(&mut self) -> Option<u64> {
        match std::mem::replace(&mut self.0, FeedState::Idle) {
            FeedState::Following(session) => Some(session),
            FeedState::Idle | FeedState::Starting(_) => None,
        }
    }

    pub fn admit(&mut self, session: u64, update: T) -> Option<T> {
        match &mut self.0 {
            FeedState::Following(current) if *current == session => Some(update),
            FeedState::Starting(early) => {
                early.push((session, update));
                if early.len() > MOST_EARLY_UPDATES_KEPT {
                    early.remove(0);
                }
                None
            }
            FeedState::Idle | FeedState::Following(_) => None,
        }
    }

    pub fn session(&self) -> Option<u64> {
        match self.0 {
            FeedState::Following(session) => Some(session),
            FeedState::Idle | FeedState::Starting(_) => None,
        }
    }

    pub fn starting(&self) -> bool {
        matches!(self.0, FeedState::Starting(_))
    }
}

pub fn reopening(ended: Option<bool>, error: &Option<Said>) -> Option<Said> {
    error.clone().filter(|_| ended != Some(true))
}

pub fn deliver<T: Clone>(
    first: &mut Feed<T>,
    second: &mut Feed<T>,
    session: u64,
    update: T,
) -> (Option<T>, Option<T>) {
    if first.session() == Some(session) {
        (first.admit(session, update), None)
    } else if second.session() == Some(session) {
        (None, second.admit(session, update))
    } else {
        (
            first.admit(session, update.clone()),
            second.admit(session, update),
        )
    }
}

pub struct WatchedGame {
    frame: Option<WatchFrame>,
    frame_at: Instant,
    phase: Option<WatchPhase>,
    ply: Option<usize>,
    flipped: bool,
}

impl WatchedGame {
    pub fn new(now: Instant) -> WatchedGame {
        WatchedGame {
            frame: None,
            frame_at: now,
            phase: None,
            ply: None,
            flipped: false,
        }
    }

    pub fn clear(&mut self) {
        self.frame = None;
        self.phase = None;
        self.ply = None;
    }

    pub fn show(&mut self, frame: WatchFrame, now: Instant) {
        if self.frame.as_ref().map(|old| &old.game_id) != Some(&frame.game_id) {
            self.ply = None;
            self.flipped = false;
        }
        self.frame = Some(frame);
        self.frame_at = now;
        self.phase = Some(WatchPhase::Connected);
    }

    pub fn connection(&mut self, phase: WatchPhase, now: Instant) {
        if self.connected() && phase != WatchPhase::Connected {
            self.freeze_clock(now);
        }
        self.phase = Some(phase);
    }

    pub fn phase(&self) -> Option<WatchPhase> {
        self.phase
    }

    pub fn connected(&self) -> bool {
        self.phase == Some(WatchPhase::Connected)
    }

    pub fn frame(&self) -> Option<&WatchFrame> {
        self.frame.as_ref()
    }

    fn running(&self) -> Option<Color> {
        let frame = self.frame.as_ref()?;
        (!frame.finished && frame.last_move.is_some())
            .then(|| kchess_domain::rules::fen_turn(&frame.fen))
    }

    fn freeze_clock(&mut self, now: Instant) {
        let running = self.running();
        let elapsed = now.saturating_duration_since(self.frame_at).as_secs_f64();
        if let (Some(color), Some(frame)) = (running, &mut self.frame) {
            let clock = match color {
                Color::White => &mut frame.white_clock,
                Color::Black => &mut frame.black_clock,
            };
            if let Some(left) = clock {
                *left = (*left - elapsed).max(0.);
            }
        }
        self.frame_at = now;
    }

    pub fn clock(&self, color: Color, now: Instant) -> Option<(Duration, bool)> {
        let frame = self.frame.as_ref()?;
        let base = match color {
            Color::White => frame.white_clock,
            Color::Black => frame.black_clock,
        }?;
        let running = self.connected() && self.running() == Some(color);
        let elapsed = if running {
            now.saturating_duration_since(self.frame_at).as_secs_f64()
        } else {
            0.
        };
        let left = Duration::try_from_secs_f64((base - elapsed).max(0.)).unwrap_or_default();
        Some((left, running))
    }

    pub fn setup(&self) -> Option<Setup> {
        let frame = self.frame.as_ref()?;
        let fen = frame.start_fen.clone()?;
        let variant = frame.variant.known()?;
        frame.moves.is_some().then_some(Setup { variant, fen })
    }

    pub fn moves(&self) -> &[String] {
        self.setup()
            .and(self.frame.as_ref())
            .and_then(|frame| frame.moves.as_deref())
            .unwrap_or_default()
    }

    pub fn behind(&self) -> u32 {
        self.setup()
            .and(self.frame.as_ref())
            .and_then(|frame| frame.moves_behind)
            .unwrap_or(0)
    }

    pub fn end(&self) -> usize {
        self.moves().len() + usize::from(self.behind() > 0)
    }

    pub fn shown_ply(&self) -> usize {
        let end = self.end();
        self.ply.unwrap_or(end).min(end)
    }

    pub fn browsing(&self) -> bool {
        self.setup().is_some() && self.ply.is_some() && self.shown_ply() < self.end()
    }

    pub fn select(&mut self, ply: usize) {
        self.ply = (ply < self.end()).then_some(ply);
    }

    pub fn back_to_live(&mut self) {
        self.ply = None;
    }

    pub fn flip(&mut self) {
        self.flipped = !self.flipped;
    }

    pub fn orientation(&self) -> Color {
        let side = self
            .frame
            .as_ref()
            .map_or(Color::White, |frame| frame.orientation);
        if self.flipped { !side } else { side }
    }
}

#[cfg(test)]
mod tests;
