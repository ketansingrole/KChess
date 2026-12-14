use super::connection::{Lane, OnlineConnection, OnlinePhase};
use super::facts::GameFacts;
use super::model::{Ctx, GamePhase, Model, Offer, OnlineAction, Resumed, Run};
use super::server::ServerEvent;
use crate::named::Named;
use crate::perf::Speed;
use crate::said;

pub struct Shared {
    model: Model,
    account: String,
    revision: u64,
    seek: Option<Seek>,
}

struct Seek {
    by: u64,
    phase: GamePhase,
    id: String,
    account: String,
    status: Option<said::Said>,
}

impl Default for Shared {
    fn default() -> Shared {
        Shared::new()
    }
}

impl Shared {
    pub fn new() -> Shared {
        Shared {
            model: Model::idle(),
            account: String::new(),
            revision: 0,
            seek: None,
        }
    }

    pub fn at(&self, now: f64) -> (u64, GameFacts) {
        (self.revision, self.model.facts(now))
    }

    fn step(&mut self, now: f64, step: impl FnOnce(&mut Model, &Ctx)) -> Option<(u64, GameFacts)> {
        let before = self.model.facts(now);
        let ctx = Ctx {
            now,
            active_account: self.account.clone(),
            chat_enabled: false,
        };
        step(&mut self.model, &ctx);
        let after = self.model.facts(now);
        (after != before).then(|| {
            self.revision += 1;
            (self.revision, after)
        })
    }

    pub fn event(&mut self, event: &ServerEvent, now: f64) -> Option<(u64, GameFacts)> {
        self.step(now, |model, ctx| {
            model.event(event, ctx);
            if let ServerEvent::GameStart { game: Some(game) } = event
                && game.correspondence()
                && game.game_id.as_deref() == Some(model.online_id.as_str())
            {
                model.online_speed = Some(Named::from(Speed::Correspondence.as_str()));
            }
        })
    }

    pub fn report(&mut self, report: &OnlineConnection, now: f64) -> Option<(u64, GameFacts)> {
        if !report.account.is_empty() {
            self.account.clone_from(&report.account);
        }
        self.step(now, |model, ctx| {
            let held = matches!(model.online_phase, GamePhase::Seeking | GamePhase::Finished)
                && model.checking
                && report.lane == Lane::Game
                && report.game_id.is_empty();
            let kept = held.then(|| {
                (
                    model.online_phase,
                    model.online_id.clone(),
                    model.online_status.clone(),
                )
            });
            model.connection(report, ctx);
            if let Some((phase, id, status)) = kept {
                model.online_phase = phase;
                model.online_id = id;
                model.online_status = status;
            }
        })
    }

    pub fn checking(&mut self, now: f64) -> Option<(u64, GameFacts)> {
        self.step(now, |model, ctx| {
            if matches!(model.online_phase, GamePhase::Seeking | GamePhase::Finished) {
                model.checking = true;
            } else {
                model.checking(ctx);
            }
        })
    }

    pub fn checked(&mut self, failed: bool, now: f64) -> Option<(u64, GameFacts)> {
        self.step(now, |model, _| {
            model.checking = false;
            if let Some(connection) = model.online_connection.as_mut()
                && connection.checking()
            {
                connection.phase = if failed {
                    OnlinePhase::Disconnected
                } else {
                    OnlinePhase::Idle
                };
            }
            if model.online_phase == GamePhase::Disconnected && model.online_id.is_empty() {
                model.online_phase = GamePhase::Idle;
            }
        })
    }

    pub fn found(&mut self, found: &Resumed, now: f64) -> Option<(u64, GameFacts)> {
        self.attaching(found, said::RECONNECTING, now)
    }

    pub fn opening(&mut self, game: &Resumed, now: f64) -> Option<(u64, GameFacts)> {
        self.attaching(game, said::OPENING_GAME, now)
    }

    fn attaching(
        &mut self,
        game: &Resumed,
        status: said::Said,
        now: f64,
    ) -> Option<(u64, GameFacts)> {
        self.account.clone_from(&game.account);
        self.step(now, |model, ctx| {
            if model.shown_game != game.id {
                Run::new(model, ctx).reset_game();
                model.shown_game.clear();
            }
            model.checking = false;
            model.online_account.clone_from(&game.account);
            model.online_id.clone_from(&game.id);
            model.online_status = Some(status);
            model.online_phase = GamePhase::Disconnected;
        })
    }

    pub fn seeking(
        &mut self,
        by: u64,
        account: Option<&str>,
        now: f64,
    ) -> Option<(u64, GameFacts)> {
        let model = &self.model;
        self.seek = Some(match self.seek.take() {
            Some(seek) if model.online_phase == GamePhase::Seeking => Seek { by, ..seek },
            _ => Seek {
                by,
                phase: model.online_phase,
                id: model.online_id.clone(),
                account: model.online_account.clone(),
                status: model.online_status.clone(),
            },
        });
        if let Some(account) = account {
            self.account = account.to_string();
        }
        self.step(now, |model, ctx| {
            model.checking = false;
            model.online_id.clear();
            model.online_account.clone_from(&ctx.active_account);
            model.online_phase = GamePhase::Seeking;
            model.online_status = Some(said::LOOKING_FOR_AN_OPPONENT);
        })
    }

    pub fn challenged(&mut self, now: f64) -> Option<(u64, GameFacts)> {
        self.step(now, |model, _| {
            if model.online_phase == GamePhase::Seeking {
                model.online_status = Some(said::CHALLENGE_SENT_WAITING_FOR_ACCEPTANCE);
            }
        })
    }

    pub fn seek_over(&mut self, by: u64, now: f64) -> Option<(u64, GameFacts)> {
        if self.seek.as_ref().is_some_and(|seek| seek.by == by) {
            self.seek_ended(now)
        } else {
            None
        }
    }

    pub fn seek_ended(&mut self, now: f64) -> Option<(u64, GameFacts)> {
        let before = self.seek.take().filter(|before| {
            matches!(before.phase, GamePhase::Playing | GamePhase::Finished)
                && !before.id.is_empty()
        });
        self.step(now, |model, _| {
            if model.online_phase != GamePhase::Seeking {
                return;
            }
            if let Some(before) = before {
                model.online_phase = before.phase;
                model.online_id = before.id;
                model.online_account = before.account;
                model.online_status = before.status;
            } else {
                model.online_phase = GamePhase::Idle;
                model.online_status = None;
            }
        })
    }

    pub fn left(&mut self, now: f64) -> Option<(u64, GameFacts)> {
        self.step(now, |model, _| {
            let keeps_a_game = match model.online_phase {
                GamePhase::Playing => true,
                GamePhase::Disconnected => !model.online_id.is_empty(),
                _ => false,
            };
            if !keeps_a_game {
                model.online_id.clear();
                model.online_phase = GamePhase::Idle;
                model.online_status = None;
            }
        })
    }

    pub fn unconfirmed(&mut self, id: &str, now: f64) -> Option<(u64, GameFacts)> {
        self.step(now, |model, ctx| {
            if model.online_id != id || model.online_phase != GamePhase::Playing {
                return;
            }
            model.online_phase = GamePhase::Disconnected;
            model.online_status = Some(said::THE_MOVE_COULD_NOT_BE_CONFIRMED);
            Run::new(model, ctx).clock_pause();
        })
    }

    pub fn acted(&mut self, id: &str, action: OnlineAction, now: f64) -> Option<(u64, GameFacts)> {
        self.step(now, |model, _| {
            if model.online_id != id || model.online_phase == GamePhase::Finished {
                return;
            }
            model.acted(action);
        })
    }
}

impl Model {
    pub(super) fn acted(&mut self, action: OnlineAction) {
        match action {
            OnlineAction::OfferDraw => self.draw_offer = Offer::Mine,
            OnlineAction::DeclineDraw | OnlineAction::AcceptDraw => self.draw_offer = Offer::None,
            OnlineAction::Takeback => {
                self.takeback_offer = if self.takeback_offer == Offer::Theirs {
                    Offer::None
                } else {
                    Offer::Mine
                }
            }
            OnlineAction::DeclineTakeback => self.takeback_offer = Offer::None,
            OnlineAction::Berserk => self.berserked = true,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
