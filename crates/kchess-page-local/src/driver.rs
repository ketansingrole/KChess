use std::sync::atomic::{AtomicU64, Ordering};

use kchess_domain::games::local::LocalGame;
use kchess_games::controller::{Outcome, SessionId, Verdict};
use kchess_games::local::{LocalController, LocalEffect, LocalRefusal};

static SESSIONS: AtomicU64 = AtomicU64::new(1);

pub(crate) fn controlled(game: LocalGame) -> LocalController {
    LocalController::new(
        SessionId::new(SESSIONS.fetch_add(1, Ordering::Relaxed)),
        game,
    )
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

impl From<Outcome<LocalEffect, LocalRefusal>> for Stepped {
    fn from(outcome: Outcome<LocalEffect, LocalRefusal>) -> Stepped {
        match outcome.verdict {
            Verdict::Applied => Stepped {
                applied: true,
                refused: None,
                effects: outcome
                    .effects
                    .into_iter()
                    .map(|issued| issued.effect)
                    .collect(),
            },
            Verdict::Unchanged => Stepped::default(),
            Verdict::Refused(refusal) => Stepped {
                refused: Some(refusal),
                ..Stepped::default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use kchess_games::controller::{Controller as _, Revision};
    use kchess_games::local::{LocalContext, LocalInput};

    use super::*;

    fn fresh() -> LocalController {
        controlled(LocalGame::resume(None, 0.0).unwrap())
    }

    fn play(controller: &mut LocalController, uci: &str, seen: Revision) -> Stepped {
        let input = LocalInput::Move {
            uci: uci.into(),
            seen,
        };
        controller.step(input, &LocalContext { now: 1.0 }).into()
    }

    #[test]
    fn a_move_from_a_board_that_changed_is_refused() {
        let mut controller = fresh();
        let drawn = controller.revision();
        let played = play(&mut controller, "e2e4", drawn);
        assert!(played.applied && played.moved());
        let refused = play(&mut controller, "d2d4", drawn);
        assert!(!refused.applied);
        assert!(matches!(
            refused.refused,
            Some(LocalRefusal::StaleBoard { .. })
        ));
        assert!(refused.effects.is_empty());
    }

    #[test]
    fn a_move_that_changes_nothing_is_neither_applied_nor_refused() {
        let mut controller = fresh();
        let drawn = controller.revision();
        assert_eq!(play(&mut controller, "e2e5", drawn), Stepped::default());
    }

    #[test]
    fn a_replaced_game_gets_a_new_session() {
        assert_ne!(fresh().session(), fresh().session());
    }
}
