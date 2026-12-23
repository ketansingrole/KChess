use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_contracts::CoreError;
use kchess_contracts::types::{Job, JobDetail, JobId, JobKind, JobOwner, JobPhase, Revised};
use tokio::sync::watch;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::tasks::lock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resource {
    Cpu,
    Network,
    Disk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restart {
    Never,
    FromStart,
    FromCheckpoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub resource: Resource,
    pub restart: Restart,
    pub cancellable: bool,
    pub pausable: bool,
}

pub fn policy(kind: JobKind) -> Policy {
    let policy = |resource, restart, cancellable| Policy {
        resource,
        restart,
        cancellable,
        pausable: false,
    };
    match kind {
        JobKind::TablebaseDownload | JobKind::PuzzleDbDownload => {
            policy(Resource::Network, Restart::FromCheckpoint, true)
        }
        JobKind::HumanModelDownload | JobKind::GameDownload => {
            policy(Resource::Network, Restart::FromStart, true)
        }
        JobKind::VoiceModel => policy(Resource::Network, Restart::FromCheckpoint, false),
        JobKind::GameImport => policy(Resource::Disk, Restart::FromStart, true),
        JobKind::Review => policy(Resource::Cpu, Restart::FromStart, true),
        JobKind::AccountSync => policy(Resource::Network, Restart::FromStart, false),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention {
    pub most: usize,
    pub longest: Duration,
}

impl Default for Retention {
    fn default() -> Retention {
        Retention {
            most: 20,
            longest: Duration::from_secs(60 * 60),
        }
    }
}

struct Live {
    job: Job,
    cancel: CancellationToken,
}

struct Ledger {
    next: u64,
    revision: u64,
    live: BTreeMap<JobId, Live>,
    ended: VecDeque<(Job, Instant)>,
}

type Publish = Box<dyn Fn(&Revised<Vec<Job>>) + Send + Sync>;

struct Shared {
    ledger: Mutex<Ledger>,
    published: watch::Sender<Revised<Vec<Job>>>,
    publish: Mutex<Option<Publish>>,
    retention: Retention,
}

#[derive(Clone)]
pub struct Jobs {
    shared: Arc<Shared>,
}

impl Default for Jobs {
    fn default() -> Jobs {
        Jobs::new(Retention::default())
    }
}

impl Jobs {
    pub fn new(retention: Retention) -> Jobs {
        let (published, _) = watch::channel(Revised {
            revision: 0,
            value: Vec::new(),
        });
        Jobs {
            shared: Arc::new(Shared {
                ledger: Mutex::new(Ledger {
                    next: 1,
                    revision: 0,
                    live: BTreeMap::new(),
                    ended: VecDeque::new(),
                }),
                published,
                publish: Mutex::new(None),
                retention,
            }),
        }
    }

    pub fn admit(&self, kind: JobKind, owner: JobOwner) -> Ticket {
        let cancel = CancellationToken::new();
        let id = self.change(|ledger| {
            let id = JobId(ledger.next);
            ledger.next += 1;
            ledger.live.insert(
                id,
                Live {
                    job: Job {
                        id,
                        kind,
                        owner,
                        phase: JobPhase::Queued,
                        cancellable: policy(kind).cancellable,
                        done: 0,
                        total: None,
                        detail: None,
                    },
                    cancel: cancel.clone(),
                },
            );
            id
        });
        Ticket {
            jobs: self.clone(),
            id,
            kind,
            cancel,
            ended: false,
        }
    }

    pub fn publish_to(&self, publish: impl Fn(&Revised<Vec<Job>>) + Send + Sync + 'static) {
        *lock(&self.shared.publish) = Some(Box::new(publish));
    }

    pub fn cancel_kind(&self, kind: JobKind) -> usize {
        self.change(|ledger| {
            let running: Vec<JobId> = ledger
                .live
                .values()
                .filter(|live| live.job.kind == kind)
                .map(|live| live.job.id)
                .collect();
            running
                .into_iter()
                .filter(|id| cancel_in(ledger, *id))
                .count()
        })
    }

    pub fn cancel(&self, id: JobId) -> bool {
        self.change(|ledger| cancel_in(ledger, id))
    }

    pub fn describe(&self, detail: &JobDetail) {
        self.change(|ledger| {
            let described = ledger.live.values_mut().find(|live| {
                detail.describes(live.job.kind)
                    && matches!(live.job.phase, JobPhase::Running | JobPhase::Cancelling)
            });
            if let Some(live) = described {
                (live.job.done, live.job.total) = detail.amount();
                live.job.detail = Some(detail.clone());
            }
        });
    }

    pub fn release(&self, owner: JobOwner) -> usize {
        self.change(|ledger| {
            let owned: Vec<JobId> = ledger
                .live
                .values()
                .filter(|live| live.job.owner == owner)
                .map(|live| live.job.id)
                .collect();
            owned
                .into_iter()
                .filter(|id| cancel_in(ledger, *id))
                .count()
        })
    }

    pub fn snapshot(&self) -> Revised<Vec<Job>> {
        self.prune();
        self.shared.published.borrow().clone()
    }

    pub fn watch(&self) -> watch::Receiver<Revised<Vec<Job>>> {
        self.shared.published.subscribe()
    }

    pub fn prune(&self) {
        let now = Instant::now();
        let stale = {
            let ledger = lock(&self.shared.ledger);
            ledger
                .ended
                .front()
                .is_some_and(|(_, at)| now.duration_since(*at) > self.shared.retention.longest)
        };
        if stale {
            self.change(|_| ());
        }
    }

    fn change<T>(&self, apply: impl FnOnce(&mut Ledger) -> T) -> T {
        let mut ledger = lock(&self.shared.ledger);
        let answer = apply(&mut ledger);
        let now = Instant::now();
        let ended: Vec<JobId> = ledger
            .live
            .values()
            .filter(|live| live.job.phase.is_terminal())
            .map(|live| live.job.id)
            .collect();
        for id in ended {
            if let Some(live) = ledger.live.remove(&id) {
                ledger.ended.push_back((live.job, now));
            }
        }
        let retention = self.shared.retention;
        while ledger.ended.len() > retention.most
            || ledger
                .ended
                .front()
                .is_some_and(|(_, at)| now.duration_since(*at) > retention.longest)
        {
            ledger.ended.pop_front();
        }
        let value: Vec<Job> = ledger
            .live
            .values()
            .map(|live| live.job.clone())
            .chain(ledger.ended.iter().map(|(job, _)| job.clone()))
            .collect();
        if self.shared.published.borrow().value == value {
            return answer;
        }
        ledger.revision += 1;
        let revised = Revised {
            revision: ledger.revision,
            value,
        };
        if let Some(publish) = lock(&self.shared.publish).as_ref() {
            publish(&revised);
        }
        self.shared.published.send_replace(revised);
        answer
    }

    fn update(&self, id: JobId, apply: impl FnOnce(&mut Job) -> bool) -> bool {
        self.change(|ledger| {
            ledger
                .live
                .get_mut(&id)
                .is_some_and(|live| apply(&mut live.job))
        })
    }
}

fn cancel_in(ledger: &mut Ledger, id: JobId) -> bool {
    let Some(live) = ledger.live.get_mut(&id) else {
        return false;
    };
    match live.job.phase {
        JobPhase::Queued => live.job.phase = JobPhase::Cancelled,
        JobPhase::Running if live.job.cancellable => live.job.phase = JobPhase::Cancelling,
        _ => return false,
    }
    live.cancel.cancel();
    true
}

pub struct Ticket {
    jobs: Jobs,
    id: JobId,
    kind: JobKind,
    cancel: CancellationToken,
    ended: bool,
}

impl Ticket {
    pub fn id(&self) -> JobId {
        self.id
    }

    pub fn start(&self) -> bool {
        self.jobs.update(self.id, |job| {
            if job.phase != JobPhase::Queued {
                return false;
            }
            job.phase = JobPhase::Running;
            true
        })
    }

    pub fn wait(&self) -> bool {
        self.jobs.update(self.id, |job| {
            if job.phase != JobPhase::Running {
                return false;
            }
            job.phase = JobPhase::Queued;
            true
        })
    }

    pub fn progress(&self, done: u64, total: Option<u64>) {
        self.jobs.update(self.id, |job| {
            if job.phase.is_terminal() || (job.done, job.total) == (done, total) {
                return false;
            }
            job.done = done;
            job.total = total;
            true
        });
    }

    pub async fn admitted(
        &self,
        admission: &crate::admission::Admission,
        class: crate::admission::Class,
    ) -> Option<crate::admission::Permit> {
        let permit = admission
            .admit(policy(self.kind).resource, class, &self.cancel)
            .await
            .ok()?;
        self.start().then_some(permit)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub async fn cancelled(&self) {
        self.cancel.cancelled().await;
    }

    pub fn when_cancelled(&self) -> impl Future<Output = ()> + Send + 'static {
        self.cancel.clone().cancelled_owned()
    }

    pub fn finish(mut self, result: &Result<(), CoreError>) -> JobPhase {
        self.ended = true;
        self.end(match result {
            Ok(()) => JobPhase::Finished,
            Err(err) if err.aborted && self.cancel.is_cancelled() => JobPhase::Cancelled,
            Err(err) => JobPhase::Failed {
                message: err.said.clone(),
            },
        })
    }

    fn end(&self, outcome: JobPhase) -> JobPhase {
        let mut settled = outcome.clone();
        self.jobs.change(|ledger| {
            if let Some(live) = ledger.live.get_mut(&self.id) {
                if live.job.phase.is_terminal() {
                    settled = live.job.phase.clone();
                } else {
                    live.job.phase = outcome;
                }
            } else if let Some((job, _)) = ledger.ended.iter().find(|(job, _)| job.id == self.id) {
                settled = job.phase.clone();
            }
        });
        settled
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if !self.ended {
            self.end(JobPhase::Cancelled);
            self.cancel.cancel();
        }
    }
}

#[cfg(test)]
mod tests;
