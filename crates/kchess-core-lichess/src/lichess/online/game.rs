use kchess_contracts::CoreEvent;
use kchess_contracts::types::{GameFacts, Revised};
use kchess_domain::online_game::shared::Shared;

use super::state::{OnlineSession, lock};

pub(crate) type Told = Option<(u64, GameFacts)>;

#[allow(
    clippy::cast_precision_loss,
    reason = "a time in milliseconds since 1970 is far below 2^53"
)]
fn now() -> f64 {
    kchess_host::now_ms() as f64
}

fn numbered((revision, value): (u64, GameFacts)) -> Revised<GameFacts> {
    Revised { revision, value }
}

pub(crate) fn follow(shared: &mut Shared, event: &CoreEvent) -> Option<Revised<GameFacts>> {
    let told = match event {
        CoreEvent::OnlineEvent(event) => shared.event(event, now()),
        CoreEvent::OnlineState(report) => shared.report(report, now()),
        _ => None,
    };
    told.map(numbered)
}

impl OnlineSession {
    pub fn game(&self) -> Revised<GameFacts> {
        numbered(lock(&self.inner.game).at(now()))
    }

    pub(crate) fn share(&self, step: impl FnOnce(&mut Shared, f64) -> Told) {
        let told = step(&mut lock(&self.inner.game), now());
        if let Some(told) = told {
            self.inner
                .host
                .emit(CoreEvent::OnlineGameRevised(Box::new(numbered(told))));
        }
    }
}
