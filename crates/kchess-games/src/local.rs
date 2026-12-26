use kchess_domain::games::archive::Snapshot;
use kchess_domain::games::local::{LocalClock, LocalGame};
use kchess_domain::games::session::LocalSession;
use kchess_domain::games::{Outcome as GameOutcome, Setup};
use kchess_domain::refusal::Refusal;
use kchess_domain::variant::Variant;
use shakmaty::Color;

use crate::controller::{Controller, Outcome, Revision, SessionId, Verdict};

#[derive(Clone, Debug, PartialEq)]
pub enum LocalInput {
    Start {
        setup: Setup,
        clock: Option<LocalClock>,
    },
    Move {
        uci: String,
        seen: Revision,
    },
    Takeback,
    Redo,
    Resign(Color),
    AgreeDraw,
    TogglePause,
    Tick,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalContext {
    pub now: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LocalEffect {
    MoveSound { san: String, variant: Variant },
    LowTimeSound,
    Finished(GameOutcome),
    ResetHistory { previous: Snapshot, had_play: bool },
    SaveSession(LocalSession),
    SaveHistory { snapshot: Snapshot, has_play: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub enum LocalRefusal {
    StaleBoard { seen: Revision, current: Revision },
    Setup(Refusal),
}

pub struct LocalController {
    session: SessionId,
    revision: Revision,
    game: LocalGame,
}

impl LocalController {
    pub fn new(session: SessionId, game: LocalGame) -> LocalController {
        LocalController {
            session,
            revision: Revision::FIRST,
            game,
        }
    }

    pub fn game(&self) -> &LocalGame {
        &self.game
    }

    fn has_play(&self) -> bool {
        !self.game.moves().is_empty() || self.game.result().is_some()
    }

    fn act(&mut self, input: LocalInput, now: f64) -> Result<Vec<LocalEffect>, LocalRefusal> {
        let mut effects = Vec::new();
        match input {
            LocalInput::Start { setup, clock } => {
                let previous = self.game.archive_snapshot();
                let had_play = self.has_play();
                self.game
                    .start(setup, clock, now)
                    .map_err(LocalRefusal::Setup)?;
                effects.push(LocalEffect::ResetHistory { previous, had_play });
            }
            LocalInput::Move { uci, seen } => {
                if seen != self.revision {
                    return Err(LocalRefusal::StaleBoard {
                        seen,
                        current: self.revision,
                    });
                }
                let (san, flagged) = self.game.play(&uci, now);
                if let Some(san) = san {
                    let variant = self.game.setup().variant;
                    effects.push(LocalEffect::MoveSound { san, variant });
                }
                if flagged {
                    effects.push(LocalEffect::LowTimeSound);
                }
            }
            LocalInput::Takeback => self.game.takeback(now),
            LocalInput::Redo => {
                self.game.redo(now);
            }
            LocalInput::Resign(color) => self.game.resign(color),
            LocalInput::AgreeDraw => self.game.agree_draw(),
            LocalInput::TogglePause => {
                if self.game.toggle_pause(now) {
                    effects.push(LocalEffect::LowTimeSound);
                }
            }
            LocalInput::Tick => {
                if self.game.expire(now) {
                    effects.push(LocalEffect::LowTimeSound);
                }
            }
        }
        Ok(effects)
    }
}

impl Controller for LocalController {
    type Input = LocalInput;
    type Context = LocalContext;
    type Effect = LocalEffect;
    type Refusal = LocalRefusal;

    fn session(&self) -> SessionId {
        self.session
    }

    fn revision(&self) -> Revision {
        self.revision
    }

    fn step(
        &mut self,
        input: LocalInput,
        context: &LocalContext,
    ) -> Outcome<LocalEffect, LocalRefusal> {
        let before = self.game.state().clone();
        let ended_before = self.game.outcome();
        let mut effects = match self.act(input, context.now) {
            Ok(effects) => effects,
            Err(refusal) => {
                return Outcome::issued(
                    self.session,
                    self.revision,
                    Verdict::Refused(refusal),
                    Vec::new(),
                );
            }
        };
        if *self.game.state() == before {
            return Outcome::issued(self.session, self.revision, Verdict::Unchanged, Vec::new());
        }
        self.revision = self.revision.next();
        if let (None, Some(ended)) = (ended_before, self.game.outcome()) {
            effects.push(LocalEffect::Finished(ended));
        }
        effects.push(LocalEffect::SaveSession(self.game.session(context.now)));
        effects.push(LocalEffect::SaveHistory {
            snapshot: self.game.archive_snapshot(),
            has_play: self.has_play(),
        });
        Outcome::issued(self.session, self.revision, Verdict::Applied, effects)
    }
}

#[cfg(test)]
mod tests {
    use kchess_domain::games::Clock;

    use super::*;

    fn fresh(session: u64) -> LocalController {
        let game = LocalGame::resume(None, 0.0).unwrap();
        LocalController::new(SessionId::new(session), game)
    }

    fn at(now: f64) -> LocalContext {
        LocalContext { now }
    }

    fn play(
        controller: &mut LocalController,
        uci: &str,
        now: f64,
    ) -> Outcome<LocalEffect, LocalRefusal> {
        let seen = controller.revision();
        controller.step(
            LocalInput::Move {
                uci: uci.into(),
                seen,
            },
            &at(now),
        )
    }

    fn kinds(outcome: &Outcome<LocalEffect, LocalRefusal>) -> Vec<&'static str> {
        outcome
            .effects
            .iter()
            .map(|issued| match issued.effect {
                LocalEffect::MoveSound { .. } => "move sound",
                LocalEffect::LowTimeSound => "low time",
                LocalEffect::Finished(_) => "finished",
                LocalEffect::ResetHistory { .. } => "reset history",
                LocalEffect::SaveSession(_) => "save session",
                LocalEffect::SaveHistory { .. } => "save history",
            })
            .collect()
    }

    #[test]
    fn a_move_advances_the_revision_and_saves_the_game() {
        let mut controller = fresh(1);
        let outcome = play(&mut controller, "e2e4", 10.0);
        assert!(outcome.applied());
        assert_eq!(outcome.revision, Revision::FIRST.next());
        assert_eq!(
            kinds(&outcome),
            ["move sound", "save session", "save history"]
        );
        assert!(
            outcome
                .effects
                .iter()
                .all(|issued| issued.id.revision == outcome.revision)
        );
        assert_eq!(controller.game().moves(), ["e2e4"]);
    }

    #[test]
    fn a_move_from_a_board_that_has_since_changed_is_refused() {
        let mut controller = fresh(1);
        let seen = controller.revision();
        play(&mut controller, "e2e4", 10.0);
        let late = controller.step(
            LocalInput::Move {
                uci: "d2d4".into(),
                seen,
            },
            &at(20.0),
        );
        assert_eq!(
            late.verdict,
            Verdict::Refused(LocalRefusal::StaleBoard {
                seen,
                current: controller.revision()
            })
        );
        assert!(late.effects.is_empty());
        assert_eq!(controller.game().moves(), ["e2e4"]);
    }

    #[test]
    fn an_illegal_move_changes_nothing_and_issues_nothing() {
        let mut controller = fresh(1);
        let outcome = play(&mut controller, "e2e5", 10.0);
        assert_eq!(outcome.verdict, Verdict::Unchanged);
        assert_eq!(outcome.revision, Revision::FIRST);
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn a_new_game_resets_history_with_the_game_it_replaces() {
        let mut controller = fresh(1);
        play(&mut controller, "e2e4", 10.0);
        let outcome = controller.step(
            LocalInput::Start {
                setup: Setup::standard(),
                clock: None,
            },
            &at(20.0),
        );
        assert_eq!(
            kinds(&outcome),
            ["reset history", "save session", "save history"]
        );
        let LocalEffect::ResetHistory { had_play, .. } = &outcome.effects[0].effect else {
            panic!("{:?}", outcome.effects[0]);
        };
        assert!(had_play);
        assert!(controller.game().moves().is_empty());
    }

    #[test]
    fn a_clock_out_of_range_is_refused_without_effects() {
        let mut controller = fresh(1);
        let clock = LocalClock::even(Clock {
            minutes: 500.0,
            increment: 0.0,
        });
        let outcome = controller.step(
            LocalInput::Start {
                setup: Setup::standard(),
                clock: Some(clock),
            },
            &at(0.0),
        );
        assert_eq!(
            outcome.verdict,
            Verdict::Refused(LocalRefusal::Setup(Refusal::ClockOutOfRange))
        );
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn a_flag_on_a_tick_finishes_the_game_once() {
        let mut controller = fresh(1);
        let clock = LocalClock::even(Clock {
            minutes: 1.0,
            increment: 0.0,
        });
        controller.step(
            LocalInput::Start {
                setup: Setup::standard(),
                clock: Some(clock),
            },
            &at(0.0),
        );
        play(&mut controller, "e2e4", 0.0);
        play(&mut controller, "e7e5", 1_000.0);
        assert_eq!(
            controller.step(LocalInput::Tick, &at(30_000.0)).verdict,
            Verdict::Unchanged
        );
        let flagged = controller.step(LocalInput::Tick, &at(62_000.0));
        assert_eq!(
            kinds(&flagged),
            ["low time", "finished", "save session", "save history"]
        );
        assert_eq!(
            controller.step(LocalInput::Tick, &at(63_000.0)).verdict,
            Verdict::Unchanged
        );
    }

    #[test]
    fn a_pause_and_its_end_each_save_the_game() {
        let mut controller = fresh(1);
        let clock = LocalClock::even(Clock {
            minutes: 1.0,
            increment: 0.0,
        });
        controller.step(
            LocalInput::Start {
                setup: Setup::standard(),
                clock: Some(clock),
            },
            &at(0.0),
        );
        play(&mut controller, "e2e4", 0.0);
        for (paused, now) in [(true, 1_000.0), (false, 90_000.0)] {
            let outcome = controller.step(LocalInput::TogglePause, &at(now));
            assert_eq!(controller.game().paused(), paused);
            assert_eq!(kinds(&outcome), ["save session", "save history"]);
        }
    }

    #[test]
    fn two_controllers_given_the_same_inputs_issue_the_same_effects() {
        let script = |controller: &mut LocalController| {
            let mut outcomes = Vec::new();
            for (uci, now) in [("e2e4", 1.0), ("e7e5", 2.0), ("g1f3", 3.0)] {
                outcomes.push(play(controller, uci, now));
            }
            outcomes.push(controller.step(LocalInput::Takeback, &at(4.0)));
            outcomes.push(controller.step(LocalInput::Redo, &at(5.0)));
            outcomes.push(controller.step(LocalInput::Resign(Color::Black), &at(6.0)));
            outcomes
        };
        let mut first = fresh(7);
        let mut second = fresh(7);
        assert_eq!(script(&mut first), script(&mut second));
        assert_eq!(first.game().state(), second.game().state());
        assert_eq!(
            first.revision(),
            Revision::FIRST.next().next().next().next().next().next()
        );
    }
}
