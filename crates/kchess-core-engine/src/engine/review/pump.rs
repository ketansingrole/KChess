use std::sync::{Arc, Weak};

use super::background::{background_block, next_background_job};
use super::run::run;
use super::{Pause, RECHECK_MS, ReviewHost, ReviewStatus, Shared, State};
use crate::engine::{after, replace_timer};
use crate::host::Level;
use crate::tasks::lock;
use kchess_contracts::error::Result;

pub(super) fn host_of(s: &Shared) -> Option<Arc<dyn ReviewHost>> {
    lock(&s.state).host.clone()
}

pub(super) fn set_paused(s: &Shared, pause: Option<Pause>) {
    lock(&s.state).paused = pause;
}

pub(super) fn review_status_of(s: &Shared) -> ReviewStatus {
    let state = lock(&s.state);
    ReviewStatus {
        current: state.progress.clone(),
        waiting: state.asked.len() + state.waiting_background,
        paused: state.paused,
        failed: state.failed.clone(),
        cancelled: state.cancelled.clone(),
    }
}

pub(super) fn send_status(s: &Shared) {
    let Some(host) = host_of(s) else { return };
    host.status(review_status_of(s));
}

pub(super) fn show_no_progress(s: &Shared) {
    lock(&s.state).progress = None;
    send_status(s);
}

pub(super) fn kick(s: &Arc<Shared>) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    crate::tasks::spawn_on(&runtime, pump(Arc::clone(s)));
}

pub(super) fn schedule_recheck(s: &Arc<Shared>, ms: u64) {
    let weak: Weak<Shared> = Arc::downgrade(s);
    let timer = after(ms, move || {
        if let Some(shared) = weak.upgrade() {
            kick(&shared);
        }
    });
    replace_timer(&mut lock(&s.state).recheck, timer);
}

pub(super) fn close_engine_locked(s: &Shared, state: &State) {
    if let Some((_, token)) = &state.search {
        token.cancel();
    }
    s.engine.close();
}

pub(super) fn close_engine(s: &Shared) {
    close_engine_locked(s, &lock(&s.state));
}

pub(super) fn host_log(s: &Shared, level: Level, message: &str) {
    s.ctx.host.log(level, "review", message);
}

pub(super) async fn pump(s: Arc<Shared>) {
    {
        let mut state = lock(&s.state);
        if state.pumping || state.host.is_none() {
            return;
        }
        state.pumping = true;
        s.idle_tx.send_replace(false);
    }
    let (idle, failure) = match crate::tasks::caught(pump_loop(&s)).await {
        Ok(Ok(idle)) => (idle, None),
        Ok(Err(cause)) => (false, Some(cause.to_string())),
        Err(_) => (false, Some("a review step panicked".to_string())),
    };
    if let Some(cause) = failure {
        host_log(&s, Level::Warn, &format!("Review queue failed: {cause}"));
        schedule_recheck(&s, RECHECK_MS);
    }
    {
        let mut state = lock(&s.state);
        state.pumping = false;
        state.progress = None;
        state.running = None;
        state.search = None;
        s.idle_tx.send_replace(true);
    }
    send_status(&s);
    let (arm_idle, asked) = {
        let state = lock(&s.state);
        after_pass(
            state.host.is_some(),
            state.running.is_some(),
            !state.asked.is_empty(),
        )
    };
    if idle && asked {
        kick(&s);
    }
    if arm_idle {
        s.engine.release();
    }
}

pub(super) fn after_pass(present: bool, running: bool, asked: bool) -> (bool, bool) {
    (present && !running && !asked, present && asked)
}

pub(super) async fn pump_loop(s: &Arc<Shared>) -> Result<bool> {
    lock(&s.state).not_starting.clear();
    loop {
        let Some(host) = host_of(s) else {
            break;
        };
        if host.busy() == Some(Pause::Online) {
            set_paused(s, Some(Pause::Online));
            send_status(s);
            schedule_recheck(s, RECHECK_MS);
            break;
        }
        let queued = {
            let mut state = lock(&s.state);
            if state.asked.is_empty() {
                None
            } else {
                Some(state.asked.remove(0))
            }
        };
        let job = match queued {
            Some(job) => job,
            None => {
                let blocked = background_block(s).await?;
                if host_of(s).is_none() {
                    break;
                }
                if let Some(pause) = blocked {
                    set_paused(s, Some(pause));
                    send_status(s);
                    schedule_recheck(s, RECHECK_MS);
                    break;
                }
                let next = next_background_job(s).await?;
                if host_of(s).is_none() {
                    break;
                }
                match next {
                    Some(job) => job,
                    None if lock(&s.state).lookup.is_some() => continue,
                    None => {
                        send_status(s);
                        schedule_recheck(s, 5 * 60_000);
                        return Ok(true);
                    }
                }
            }
        };
        set_paused(s, None);
        run(s, job).await;
    }
    Ok(false)
}
