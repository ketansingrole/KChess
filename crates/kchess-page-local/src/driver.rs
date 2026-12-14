use std::sync::atomic::{AtomicU64, Ordering};

use kchess_domain::games::local::LocalGame;
use kchess_games::controller::{Controller, Revision, SessionId, Verdict};
use kchess_games::local::{LocalContext, LocalController, LocalEffect, LocalInput, LocalRefusal};

pub(crate) const LEGACY: &str = "KCHESS_LOCAL_LEGACY";

static SESSIONS: AtomicU64 = AtomicU64::new(1);

pub(crate) enum Driver {
    Controlled(Box<LocalController>),
    Legacy(Box<LocalGame>),
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Stepped {
    pub(crate) applied: bool,
    pub(crate) refused: Option<LocalRefusal>,
    pub(crate) effects: Vec<LocalEffect>,
}

impl Stepped {
    pub(crate) fn moved(&self) -> bool {
        self.effects
            .iter()
            .any(|effect| matches!(effect, LocalEffect::MoveSound { .. }))
    }
}

impl Driver {
    pub(crate) fn selected(game: LocalGame) -> Driver {
        if kchess_host::env::var_os(LEGACY).is_some() {
            Driver::Legacy(Box::new(game))
        } else {
            Driver::controlled(game)
        }
    }

    pub(crate) fn controlled(game: LocalGame) -> Driver {
        let session = SessionId::new(SESSIONS.fetch_add(1, Ordering::Relaxed));
        Driver::Controlled(Box::new(LocalController::new(session, game)))
    }

    pub(crate) fn replaced(&self, game: LocalGame) -> Driver {
        match self {
            Driver::Controlled(_) => Driver::controlled(game),
            Driver::Legacy(_) => Driver::Legacy(Box::new(game)),
        }
    }

    pub(crate) fn game(&self) -> &LocalGame {
        match self {
            Driver::Controlled(controller) => controller.game(),
            Driver::Legacy(game) => game,
        }
    }

    pub(crate) fn revision(&self) -> Revision {
        match self {
            Driver::Controlled(controller) => controller.revision(),
            Driver::Legacy(_) => Revision::FIRST,
        }
    }

    pub(crate) fn step(&mut self, input: LocalInput, now: f64) -> Stepped {
        match self {
            Driver::Controlled(controller) => {
                let outcome = controller.step(input, &LocalContext { now });
                let effects = outcome
                    .effects
                    .into_iter()
                    .map(|issued| issued.effect)
                    .collect();
                match outcome.verdict {
                    Verdict::Applied => Stepped {
                        applied: true,
                        refused: None,
                        effects,
                    },
                    Verdict::Unchanged => Stepped::default(),
                    Verdict::Refused(refusal) => Stepped {
                        refused: Some(refusal),
                        ..Stepped::default()
                    },
                }
            }
            Driver::Legacy(game) => legacy(game, input, now),
        }
    }
}

fn has_play(game: &LocalGame) -> bool {
    !game.moves().is_empty() || game.result().is_some()
}

fn legacy(game: &mut LocalGame, input: LocalInput, now: f64) -> Stepped {
    let mut stepped = Stepped {
        applied: true,
        ..Stepped::default()
    };
    match input {
        LocalInput::Start { setup, clock } => {
            stepped.effects.push(LocalEffect::ResetHistory {
                previous: game.archive_snapshot(),
                had_play: has_play(game),
            });
            if let Err(refusal) = game.start(setup, clock, now) {
                stepped.refused = Some(LocalRefusal::Setup(refusal));
            }
        }
        LocalInput::Move { uci, .. } => {
            let (san, flagged) = game.play(&uci, now);
            if let Some(san) = san {
                let variant = game.setup().variant;
                stepped
                    .effects
                    .push(LocalEffect::MoveSound { san, variant });
            }
            if flagged {
                stepped.effects.push(LocalEffect::LowTimeSound);
            }
        }
        LocalInput::Takeback => game.takeback(now),
        LocalInput::Redo if !game.redo(now) => return Stepped::default(),
        LocalInput::Redo => {}
        LocalInput::Resign(color) => game.resign(color),
        LocalInput::AgreeDraw => game.agree_draw(),
        LocalInput::TogglePause => {
            if game.toggle_pause(now) {
                stepped.effects.push(LocalEffect::LowTimeSound);
            }
        }
        LocalInput::Tick if !game.expire(now) => return Stepped::default(),
        LocalInput::Tick => stepped.effects.push(LocalEffect::LowTimeSound),
    }
    stepped
        .effects
        .push(LocalEffect::SaveSession(game.session(now)));
    stepped.effects.push(LocalEffect::SaveHistory {
        snapshot: game.archive_snapshot(),
        has_play: has_play(game),
    });
    stepped
}

#[cfg(test)]
mod tests {
    use kchess_domain::games::local::LocalClock;
    use kchess_domain::games::{Clock, Setup};
    use shakmaty::Color;

    use super::*;

    fn fresh() -> LocalGame {
        LocalGame::resume(None, 0.0).unwrap()
    }

    fn moving(driver: &Driver, uci: &str) -> LocalInput {
        LocalInput::Move {
            uci: uci.into(),
            seen: driver.revision(),
        }
    }

    fn saves(stepped: &Stepped) -> Vec<&LocalEffect> {
        stepped
            .effects
            .iter()
            .filter(|effect| {
                matches!(
                    effect,
                    LocalEffect::SaveSession(_) | LocalEffect::SaveHistory { .. }
                )
            })
            .collect()
    }

    fn script(driver: &mut Driver) -> Vec<Stepped> {
        let clock = LocalClock::even(Clock {
            minutes: 1.0,
            increment: 2.0,
        });
        let mut stepped = vec![driver.step(
            LocalInput::Start {
                setup: Setup::standard(),
                clock: Some(clock),
            },
            0.0,
        )];
        for (uci, now) in [("e2e4", 100.0), ("e7e5", 900.0), ("g1f3", 1_500.0)] {
            let input = moving(driver, uci);
            stepped.push(driver.step(input, now));
        }
        stepped.push(driver.step(LocalInput::TogglePause, 2_000.0));
        stepped.push(driver.step(LocalInput::TogglePause, 9_000.0));
        stepped.push(driver.step(LocalInput::Takeback, 9_500.0));
        stepped.push(driver.step(LocalInput::Redo, 9_800.0));
        let input = moving(driver, "b8c6");
        stepped.push(driver.step(input, 10_000.0));
        stepped.push(driver.step(LocalInput::Resign(Color::White), 11_000.0));
        stepped
    }

    #[test]
    fn the_controller_and_the_legacy_path_play_a_game_alike() {
        let mut controlled = Driver::controlled(fresh());
        let mut legacy = Driver::Legacy(Box::new(fresh()));
        let new = script(&mut controlled);
        let old = script(&mut legacy);
        assert_eq!(controlled.game().state(), legacy.game().state());
        assert_eq!(controlled.game().result(), legacy.game().result());
        for (step, (new, old)) in new.iter().zip(&old).enumerate() {
            assert_eq!(new.applied, old.applied, "step {step}");
            assert_eq!(saves(new), saves(old), "step {step}");
            assert_eq!(new.moved(), old.moved(), "step {step}");
        }
        assert!(controlled.revision() > Revision::FIRST);
    }

    #[test]
    fn only_the_controller_refuses_a_move_from_a_board_that_changed() {
        let mut controlled = Driver::controlled(fresh());
        let stale = moving(&controlled, "d2d4");
        let input = moving(&controlled, "e2e4");
        controlled.step(input, 1.0);
        let refused = controlled.step(stale.clone(), 2.0);
        assert!(matches!(
            refused.refused,
            Some(LocalRefusal::StaleBoard { .. })
        ));
        assert!(refused.effects.is_empty());
        let mut legacy = Driver::Legacy(Box::new(fresh()));
        legacy.step(
            LocalInput::Move {
                uci: "e2e4".into(),
                seen: Revision::FIRST,
            },
            1.0,
        );
        let played = legacy.step(
            LocalInput::Move {
                uci: "e7e5".into(),
                seen: Revision::FIRST,
            },
            2.0,
        );
        assert!(played.moved());
    }

    #[test]
    fn a_replaced_game_keeps_the_chosen_path_under_a_new_session() {
        let controlled = Driver::controlled(fresh());
        let Driver::Controlled(first) = &controlled else {
            panic!("controlled");
        };
        let first = first.session();
        let replaced = controlled.replaced(fresh());
        let Driver::Controlled(second) = &replaced else {
            panic!("the controller stays chosen");
        };
        assert_ne!(second.session(), first);
        let legacy = Driver::Legacy(Box::new(fresh())).replaced(fresh());
        assert!(matches!(legacy, Driver::Legacy(_)));
    }
}
