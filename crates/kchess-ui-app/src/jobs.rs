use gpui_kit::{App, AppContext as _, Entity, Global};
use kchess_contracts::CoreEvent;
use kchess_contracts::calls;
use kchess_contracts::subscription::{Follow, Followed};
use kchess_contracts::types::{Job, JobId, Revised};

use crate::core::{AppCore, ClientEvent};
use crate::log::ResultExt as _;

pub struct Jobs {
    follow: Follow<Vec<Job>>,
}

impl Jobs {
    pub fn all(&self) -> &[Job] {
        self.follow.value().map_or(&[], Vec::as_slice)
    }

    pub fn running(&self) -> impl Iterator<Item = &Job> {
        self.all().iter().filter(|job| !job.phase.is_terminal())
    }
}

#[derive(Clone)]
pub struct JobsHandle(pub Entity<Jobs>);

impl Global for JobsHandle {}

pub fn jobs(cx: &App) -> Option<Entity<Jobs>> {
    cx.try_global::<JobsHandle>().map(|jobs| jobs.0.clone())
}

pub fn cancel(id: JobId, cx: &mut App) {
    let asked = cx.global::<AppCore>().request(calls::CancelJob { id });
    cx.spawn(async move |_| {
        asked.await.warn_on_err();
    })
    .detach();
}

fn followed(
    jobs: &Entity<Jobs>,
    step: impl FnOnce(&mut Follow<Vec<Job>>) -> Followed,
    cx: &mut App,
) {
    let followed = jobs.update(cx, |jobs, cx| {
        let followed = step(&mut jobs.follow);
        if followed == Followed::Changed {
            cx.notify();
        }
        followed
    });
    if followed == Followed::Resync {
        subscribe(jobs.clone(), cx);
    }
}

fn subscribe(jobs: Entity<Jobs>, cx: &mut App) {
    let attempt = jobs.update(cx, |jobs, _| jobs.follow.subscribing());
    let asked = cx.global::<AppCore>().request(calls::WatchJobs {});
    cx.spawn(async move |cx| {
        if let Some(snapshot) = asked.await.warn_on_err() {
            cx.update(|cx| followed(&jobs, |follow| follow.snapshot(attempt, snapshot), cx));
        }
    })
    .detach();
}

pub fn init(cx: &mut App) {
    let jobs = cx.new(|_| Jobs {
        follow: Follow::new(),
    });
    cx.set_global(JobsHandle(jobs.clone()));
    subscribe(jobs.clone(), cx);
    let events = cx.global::<AppCore>().events.clone();
    cx.subscribe(&events, move |_, event: &ClientEvent, cx| match event {
        ClientEvent::Event(CoreEvent::JobsRevised(revised)) => {
            let revised: Revised<Vec<Job>> = revised.clone();
            followed(&jobs, |follow| follow.revised(revised), cx);
        }
        ClientEvent::Reconnected => {
            jobs.update(cx, |jobs, _| jobs.follow.reset());
            subscribe(jobs.clone(), cx);
        }
        _ => {}
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use kchess_contracts::CoreEvent;
    use kchess_contracts::calls;
    use kchess_contracts::types::{Job, JobId, JobKind, JobOwner, JobPhase, Revised};

    use super::{init, jobs};

    fn at(revision: u64, phase: JobPhase) -> Revised<Vec<Job>> {
        Revised {
            revision,
            value: vec![Job {
                id: JobId(1),
                kind: JobKind::TablebaseDownload,
                owner: JobOwner::Profile,
                phase,
                cancellable: true,
                done: revision,
                total: Some(10),
                detail: None,
            }],
        }
    }

    fn phase(cx: &mut TestAppContext) -> Option<JobPhase> {
        cx.update(|cx| {
            jobs(cx).and_then(|jobs| jobs.read(cx).all().first().map(|job| job.phase.clone()))
        })
    }

    #[gpui_kit::test]
    fn the_jobs_follow_the_newest_revision_whatever_order_they_arrive_in(cx: &mut TestAppContext) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::scripted::start(cx)
        });
        script.answer::<calls::WatchJobs>(at(2, JobPhase::Running));
        let held = script.hold::<calls::WatchJobs>();
        cx.update(init);
        cx.run_until_parked();
        cx.update(|cx| script.emit(cx, CoreEvent::JobsRevised(at(3, JobPhase::Cancelling))));
        cx.run_until_parked();
        held.release_one(0);
        cx.run_until_parked();
        assert_eq!(phase(cx), Some(JobPhase::Cancelling));
        cx.update(|cx| script.emit(cx, CoreEvent::JobsRevised(at(2, JobPhase::Running))));
        cx.run_until_parked();
        assert_eq!(phase(cx), Some(JobPhase::Cancelling));
        cx.update(|cx| script.emit(cx, CoreEvent::JobsRevised(at(4, JobPhase::Cancelled))));
        cx.run_until_parked();
        assert_eq!(phase(cx), Some(JobPhase::Cancelled));
        assert_eq!(
            cx.update(|cx| jobs(cx).map(|jobs| jobs.read(cx).running().count())),
            Some(0)
        );
        assert_eq!(script.count::<calls::WatchJobs>(), 1);
    }

    #[gpui_kit::test]
    fn cancelling_a_job_asks_the_core_by_its_id(cx: &mut TestAppContext) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::scripted::start(cx)
        });
        script.answer::<calls::WatchJobs>(at(1, JobPhase::Running));
        script.answer::<calls::CancelJob>(true);
        cx.update(init);
        cx.run_until_parked();
        cx.update(|cx| super::cancel(JobId(1), cx));
        cx.run_until_parked();
        assert_eq!(script.count::<calls::CancelJob>(), 1);
    }
}
