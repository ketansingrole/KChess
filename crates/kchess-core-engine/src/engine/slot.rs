use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::task::AbortHandle;

use super::status::{EngineStatus, engine_identity, engine_status, variant_engine_status};
use super::uci::UciController;
use super::{EngineContext, after, clear_timer, replace_timer};
use crate::tasks::{aborted, lock};
use kchess_contracts::error::{CoreError, ErrorKind, Result};

pub(crate) const NO_ENGINE: kchess_contracts::said::Said =
    kchess_contracts::said::STOCKFISH_COULD_NOT_BE_FOUND_CHOOSE_ONE;
pub(crate) const NO_VARIANT_ENGINE: kchess_contracts::said::Said =
    kchess_contracts::said::FAIRY_STOCKFISH_WHICH_PLAYS_THIS_VARIANT_IS;

pub(crate) struct Located {
    pub status: EngineStatus,
    pub key: String,
}

#[derive(Clone)]
pub(crate) struct OpenEngine {
    pub key: String,
    pub uci: Arc<UciController>,
}

#[derive(Default)]
struct State {
    engine: Option<OpenEngine>,
    idle: Option<AbortHandle>,
}

pub(crate) struct EngineSlot {
    ctx: EngineContext,
    idle_after: Duration,
    state: Mutex<State>,
}

impl EngineSlot {
    pub(crate) fn new(ctx: EngineContext, idle_after: Duration) -> Arc<EngineSlot> {
        Arc::new(EngineSlot {
            ctx,
            idle_after,
            state: Mutex::new(State::default()),
        })
    }

    pub(crate) async fn locate(&self, configured: &str, fairy_variant: bool) -> Result<Located> {
        let ctx = &self.ctx;
        let status = if fairy_variant {
            variant_engine_status(&*ctx.host, &ctx.locations).await
        } else {
            engine_status(&*ctx.host, &ctx.locations, configured).await
        };
        if !status.ready {
            return Err(CoreError::new(if fairy_variant {
                NO_VARIANT_ENGINE
            } else {
                NO_ENGINE
            })
            .with_kind(ErrorKind::NoEngine));
        }
        let key = engine_identity(&status).await?;
        Ok(Located { status, key })
    }

    pub(crate) fn open(
        &self,
        located: &Located,
        cancelled: impl FnOnce() -> bool,
    ) -> Result<OpenEngine> {
        let mut state = lock(&self.state);
        if cancelled() {
            return Err(aborted());
        }
        clear_timer(&mut state.idle);
        if let Some(engine) = &state.engine
            && engine.key == located.key
            && engine.uci.failed().is_none()
        {
            return Ok(engine.clone());
        }
        if let Some(stale) = state.engine.take() {
            stale.uci.close();
        }
        let engine = OpenEngine {
            key: located.key.clone(),
            uci: Arc::new(self.ctx.spawn(&located.status)?),
        };
        state.engine = Some(engine.clone());
        Ok(engine)
    }

    pub(crate) fn keep(&self) {
        clear_timer(&mut lock(&self.state).idle);
    }

    pub(crate) fn release(self: &Arc<Self>) {
        let mut state = lock(&self.state);
        if state.engine.is_none() {
            return;
        }
        let weak = Arc::downgrade(self);
        let millis = u64::try_from(self.idle_after.as_millis()).unwrap_or(u64::MAX);
        let idle = after(millis, move || {
            if let Some(slot) = weak.upgrade() {
                slot.close();
            }
        });
        replace_timer(&mut state.idle, idle);
    }

    pub(crate) fn close(&self) {
        let mut state = lock(&self.state);
        clear_timer(&mut state.idle);
        if let Some(engine) = state.engine.take() {
            engine.uci.close();
        }
    }

    pub(crate) fn healthy(&self) -> bool {
        lock(&self.state)
            .engine
            .as_ref()
            .is_none_or(|engine| engine.uci.failed().is_none())
    }
}

impl Drop for EngineSlot {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::managed::Target;
    use crate::engine::scheduler::Scheduler;
    use crate::engine::status::EngineLocations;
    use crate::engine::uci::EngineHub;
    use crate::host::Host;
    use crate::test_host::{QUIET, TestHost};

    fn this_test_binary_running_no_test() -> tokio::process::Command {
        let mut command = tokio::process::Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", "no such test"]);
        command
    }

    fn slot(idle_after: Duration) -> Arc<EngineSlot> {
        let host: Arc<dyn Host> = TestHost::quiet();
        let dir = std::env::temp_dir().join("kchess-slot-no-engines");
        let locations = EngineLocations {
            managed_dir: dir.join("managed"),
            target: Target::current(),
            bundled: dir.join("stockfish"),
            variant: dir.join("fairy-stockfish"),
        };
        let hub = Arc::new(EngineHub::new(Arc::clone(&host)));
        let scheduler = Arc::new(Scheduler::with_budget(1, || false));
        let mut ctx = EngineContext::new(host, hub, scheduler, locations);
        ctx.command = Arc::new(|_| this_test_binary_running_no_test());
        EngineSlot::new(ctx, idle_after)
    }

    async fn located(slot: &EngineSlot) -> Located {
        Located {
            status: engine_status(&QUIET, &slot.ctx.locations, "").await,
            key: "engine".into(),
        }
    }

    fn engine_open(slot: &EngineSlot) -> bool {
        lock(&slot.state).engine.is_some()
    }

    #[tokio::test]
    async fn work_stopped_before_it_opens_the_engine_starts_none() {
        let slot = slot(Duration::from_secs(60));
        let located = located(&slot).await;
        slot.close();
        let opened = slot.open(&located, || true);
        assert!(
            opened.is_err_and(|error| error.aborted),
            "refused as aborted"
        );
        assert!(!engine_open(&slot), "no engine started after the close");
        slot.release();
        assert!(lock(&slot.state).idle.is_none(), "nothing to count down");
    }
}
