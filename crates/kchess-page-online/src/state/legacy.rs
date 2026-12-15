use kchess_contracts::subscription::{Follow, Followed};
use kchess_domain::online_game::model::{Ctx, Model, Outcome};

use super::*;

pub(super) struct OwnModel {
    model: Model,
    reports: Follow<Option<OnlineConnection>>,
}

impl OwnModel {
    pub(super) fn new() -> OwnModel {
        OwnModel {
            model: Model::starting(),
            reports: Follow::new(),
        }
    }
}

impl OnlineState {
    fn step_own_model(
        &mut self,
        step: impl FnOnce(&mut Model, &Ctx) -> Outcome,
        cause: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Outcome {
        let now = now();
        let ctx = Ctx {
            now,
            active_account: crate::accounts::handle(cx)
                .read(cx)
                .active(cx)
                .unwrap_or_default(),
            chat_enabled: false,
        };
        let Some(own) = &mut self.legacy else {
            return Outcome::default();
        };
        let outcome = step(&mut own.model, &ctx);
        let facts = own.model.facts(now);
        self.watched.answered();
        self.adopt(facts, cx);
        for effect in &outcome.effects {
            match effect {
                Effect::Warn { message } => {
                    log(&format!("{message} {}", cause.unwrap_or_default()))
                }
                Effect::MoveAcknowledged { ms } => self.move_ack = Some(*ms),
                Effect::Failed => {
                    if let Some(cause) = cause {
                        notice(cx, cause.to_string());
                    }
                }
                _ => {}
            }
        }
        outcome
    }

    pub(super) fn perform_on_own_model(
        &mut self,
        op: Op,
        cx: &mut Context<Self>,
    ) -> Task<Option<bool>> {
        if op == Op::Stop {
            self.watched.dismissed();
        }
        let begun = self.step_own_model(|model, ctx| model.begin(op, ctx), None, cx);
        self.ask_for_own_model(begun, cx)
    }

    fn ask_for_own_model(
        &mut self,
        outcome: Outcome,
        cx: &mut Context<Self>,
    ) -> Task<Option<bool>> {
        let (Some(call), Some(pending)) = (outcome.call, outcome.pending) else {
            return Task::ready(outcome.ret);
        };
        let answer = asking::request(cx.global::<AppCore>(), call);
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                let (reply, cause) = match answer {
                    Ok(reply) => (reply, None),
                    Err(error) => (
                        Reply::Failed,
                        Some(kchess_ui_app::loading::failure("online-game", &error)),
                    ),
                };
                let settled = this.step_own_model(
                    |model, ctx| model.settle(&pending, reply, ctx),
                    cause.as_deref(),
                    cx,
                );
                if settled.rethrow
                    && let Some(cause) = cause
                {
                    notice(cx, cause);
                }
                settled.ret
            })
            .unwrap_or(None)
        })
    }

    pub(super) fn follow_on_own_model(&mut self, event: &CoreEvent, cx: &mut Context<Self>) {
        match event {
            CoreEvent::OnlineEvent(event) => {
                self.step_own_model(|model, ctx| model.event(event, ctx), None, cx);
            }
            CoreEvent::OnlineRevised(revised) => {
                let revised = revised.clone();
                self.reported(|reports| reports.revised(revised), cx);
            }
            _ => {}
        }
    }

    fn reported(
        &mut self,
        step: impl FnOnce(&mut Follow<Option<OnlineConnection>>) -> Followed,
        cx: &mut Context<Self>,
    ) {
        let Some(own) = &mut self.legacy else {
            return;
        };
        match step(&mut own.reports) {
            Followed::Changed => {
                if let Some(Some(report)) = own.reports.value().cloned() {
                    self.step_own_model(|model, ctx| model.connection(&report, ctx), None, cx);
                }
            }
            Followed::Resync => self.watch(cx),
            Followed::Unchanged => {}
        }
    }

    pub(super) fn watch(&mut self, cx: &mut Context<Self>) {
        let Some(own) = &mut self.legacy else {
            return;
        };
        let attempt = own.reports.subscribing();
        let asked = cx.global::<AppCore>().request(calls::WatchOnline {});
        cx.spawn(async move |this, cx| {
            if let Some(snapshot) = asked.await.warn_on_err() {
                this.update(cx, |state, cx| {
                    state.reported(|reports| reports.snapshot(attempt, snapshot), cx)
                })
                .ok();
            }
        })
        .detach();
    }

    pub(super) fn check_on_own_model(&mut self, cx: &mut Context<Self>) {
        self.step_own_model(Model::checking, None, cx);
    }

    pub(super) fn checked_on_own_model(&mut self, reply: Reply, cx: &mut Context<Self>) {
        let checked = self.step_own_model(|model, ctx| model.checked(reply, ctx), None, cx);
        self.ask_for_own_model(checked, cx).detach();
    }

    pub(super) fn reconnect_own_model(&mut self, cx: &mut Context<Self>) {
        if let Some(own) = &mut self.legacy {
            own.reports.reset();
        }
        self.watch(cx);
        self.step_own_model(Model::reconnected, None, cx);
    }

    pub(super) fn prepare_own_model(&mut self, account: &str, id: &str) -> Option<Prepared> {
        let model = &mut self.legacy.as_mut()?.model;
        let before = Prepared {
            id: id.to_string(),
            account: model.online_account.clone(),
            previous: model.online_id.clone(),
            status: model.online_status.clone(),
        };
        model.preparing(account, id, text::online::STARTING_THE_GAME.into());
        Some(before)
    }

    pub(super) fn unprepare_own_model(&mut self, before: Prepared) {
        if let Some(own) = &mut self.legacy
            && own.model.online_id == before.id
        {
            own.model.online_account = before.account;
            own.model.online_id = before.previous;
            own.model.online_status = before.status;
        }
    }
}

pub(super) struct Prepared {
    id: String,
    account: String,
    previous: String,
    status: Option<kchess_contracts::said::Said>,
}
