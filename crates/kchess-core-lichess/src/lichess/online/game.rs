use kchess_contracts::CoreEvent;
use kchess_contracts::types::{GameFacts, Revised};
use kchess_domain::online_game::model::{Ctx, Model};

pub(crate) struct Followed {
    model: Model,
    account: String,
    revised: Revised<GameFacts>,
}

impl Followed {
    pub(crate) fn new() -> Followed {
        let model = Model::idle();
        let revised = Revised {
            revision: 0,
            value: model.facts(),
        };
        Followed {
            model,
            account: String::new(),
            revised,
        }
    }

    pub(crate) fn revised(&self) -> Revised<GameFacts> {
        self.revised.clone()
    }

    #[allow(
        clippy::cast_precision_loss,
        reason = "a time in milliseconds since 1970 is far below 2^53"
    )]
    pub(crate) fn follow(&mut self, event: &CoreEvent, now_ms: i64) -> Option<Revised<GameFacts>> {
        let ctx = |account: &str| Ctx {
            now: now_ms as f64,
            active_account: account.to_string(),
            chat_enabled: false,
        };
        match event {
            CoreEvent::OnlineEvent(event) => {
                self.model.event(event, &ctx(&self.account));
            }
            CoreEvent::OnlineState(report) => {
                if !report.account.is_empty() {
                    self.account.clone_from(&report.account);
                }
                self.model.connection(report, &ctx(&self.account));
            }
            _ => return None,
        }
        let facts = self.model.facts();
        if facts == self.revised.value {
            return None;
        }
        self.revised = Revised {
            revision: self.revised.revision + 1,
            value: facts,
        };
        Some(self.revised.clone())
    }
}
