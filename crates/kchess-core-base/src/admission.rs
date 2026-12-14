use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::jobs::Resource;
use crate::tasks::lock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Interactive,
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub slots: usize,
    pub reserved: usize,
}

impl Budget {
    fn background(self) -> usize {
        self.slots
            .saturating_sub(self.reserved)
            .max(usize::from(self.slots > 0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budgets {
    pub cpu: Budget,
    pub network: Budget,
    pub disk: Budget,
    pub patience: Duration,
}

impl Budgets {
    pub fn for_cores(cores: usize) -> Budgets {
        let cpu = cores.saturating_sub(1).max(1);
        Budgets {
            cpu: Budget {
                slots: cpu,
                reserved: cpu.div_ceil(2),
            },
            network: Budget {
                slots: 4,
                reserved: 1,
            },
            disk: Budget {
                slots: 2,
                reserved: 1,
            },
            patience: Duration::from_secs(30),
        }
    }

    fn of(&self, resource: Resource) -> Budget {
        match resource {
            Resource::Cpu => self.cpu,
            Resource::Network => self.network,
            Resource::Disk => self.disk,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Measured {
    pub admitted: u64,
    pub longest_wait: Duration,
    pub total_wait: Duration,
    pub longest_run: Duration,
}

fn slot(resource: Resource) -> usize {
    match resource {
        Resource::Cpu => 0,
        Resource::Network => 1,
        Resource::Disk => 2,
    }
}

struct Waiter {
    id: u64,
    resource: Resource,
    class: Class,
    since: Instant,
    grant: oneshot::Sender<Permit>,
}

struct State {
    used: [usize; 3],
    background: [usize; 3],
    held_back: bool,
    waiting: Vec<Waiter>,
    next: u64,
    measured: [[Measured; 2]; 3],
}

struct Shared {
    budgets: Budgets,
    state: Mutex<State>,
}

#[derive(Clone)]
pub struct Admission {
    shared: Arc<Shared>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused;

impl Admission {
    pub fn new(budgets: Budgets) -> Admission {
        Admission {
            shared: Arc::new(Shared {
                budgets,
                state: Mutex::new(State {
                    used: [0; 3],
                    background: [0; 3],
                    held_back: false,
                    waiting: Vec::new(),
                    next: 1,
                    measured: [[Measured::default(); 2]; 3],
                }),
            }),
        }
    }

    pub async fn admit(
        &self,
        resource: Resource,
        class: Class,
        token: &CancellationToken,
    ) -> Result<Permit, Refused> {
        if token.is_cancelled() {
            return Err(Refused);
        }
        let (grant, granted) = oneshot::channel();
        let id = {
            let mut state = lock(&self.shared.state);
            let id = state.next;
            state.next += 1;
            state.waiting.push(Waiter {
                id,
                resource,
                class,
                since: Instant::now(),
                grant,
            });
            id
        };
        self.pump();
        let _queued = Queued {
            admission: self,
            id,
        };
        tokio::select! {
            biased;
            permit = granted => permit.map_err(|_| Refused),
            () = token.cancelled() => Err(Refused),
        }
    }

    pub fn hold_back(&self, held: bool) {
        lock(&self.shared.state).held_back = held;
        self.pump();
    }

    pub fn in_use(&self, resource: Resource) -> usize {
        lock(&self.shared.state).used[slot(resource)]
    }

    pub fn waiting(&self) -> usize {
        lock(&self.shared.state).waiting.len()
    }

    pub fn measured(&self, resource: Resource, class: Class) -> Measured {
        lock(&self.shared.state).measured[slot(resource)][class as usize]
    }

    fn pump(&self) {
        let budgets = self.shared.budgets;
        loop {
            let granted = {
                let mut state = lock(&self.shared.state);
                let now = Instant::now();
                let Some(index) = next_waiter(&state, &budgets, now) else {
                    return;
                };
                let waiter = state.waiting.remove(index);
                let at = slot(waiter.resource);
                state.used[at] += 1;
                if waiter.class == Class::Background {
                    state.background[at] += 1;
                }
                let waited = now.duration_since(waiter.since);
                let measured = &mut state.measured[at][waiter.class as usize];
                measured.admitted += 1;
                measured.total_wait += waited;
                measured.longest_wait = measured.longest_wait.max(waited);
                let permit = Permit {
                    admission: self.clone(),
                    resource: waiter.resource,
                    class: waiter.class,
                    since: now,
                    armed: true,
                };
                (waiter.grant, permit)
            };
            let (grant, permit) = granted;
            if let Err(mut refused) = grant.send(permit) {
                refused.armed = false;
                self.release(refused.resource, refused.class, None);
            }
        }
    }

    fn release(&self, resource: Resource, class: Class, ran: Option<Duration>) {
        {
            let mut state = lock(&self.shared.state);
            let at = slot(resource);
            state.used[at] = state.used[at].saturating_sub(1);
            if class == Class::Background {
                state.background[at] = state.background[at].saturating_sub(1);
            }
            if let Some(ran) = ran {
                let measured = &mut state.measured[at][class as usize];
                measured.longest_run = measured.longest_run.max(ran);
            }
        }
        self.pump();
    }
}

fn next_waiter(state: &State, budgets: &Budgets, now: Instant) -> Option<usize> {
    let fits = |waiter: &Waiter| {
        let at = slot(waiter.resource);
        let budget = budgets.of(waiter.resource);
        if state.used[at] >= budget.slots {
            return false;
        }
        match waiter.class {
            Class::Interactive => true,
            Class::Background => !state.held_back && state.background[at] < budget.background(),
        }
    };
    let starved = |waiter: &Waiter| {
        waiter.class == Class::Background && now.duration_since(waiter.since) >= budgets.patience
    };
    if let Some(overdue) = state
        .waiting
        .iter()
        .position(|waiter| starved(waiter) && fits(waiter))
    {
        return Some(overdue);
    }
    state
        .waiting
        .iter()
        .position(|waiter| waiter.class == Class::Interactive && fits(waiter))
        .or_else(|| state.waiting.iter().position(fits))
}

struct Queued<'a> {
    admission: &'a Admission,
    id: u64,
}

impl Drop for Queued<'_> {
    fn drop(&mut self) {
        lock(&self.admission.shared.state)
            .waiting
            .retain(|waiter| waiter.id != self.id);
    }
}

#[must_use = "dropping the permit gives its share back"]
pub struct Permit {
    admission: Admission,
    resource: Resource,
    class: Class,
    since: Instant,
    armed: bool,
}

impl Drop for Permit {
    fn drop(&mut self) {
        if self.armed {
            self.admission
                .release(self.resource, self.class, Some(self.since.elapsed()));
        }
    }
}

#[cfg(test)]
mod tests;
