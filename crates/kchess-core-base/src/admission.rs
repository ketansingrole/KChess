use std::sync::Arc;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::sync::CancellationToken;

use crate::jobs::Resource;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slots {
    pub cpu: usize,
    pub network: usize,
    pub disk: usize,
}

impl Slots {
    pub fn for_cores(cores: usize) -> Slots {
        Slots {
            cpu: (cores.saturating_sub(1) / 2).max(1),
            network: 3,
            disk: 1,
        }
    }
}

#[derive(Clone)]
pub struct Admission {
    cpu: Arc<Semaphore>,
    network: Arc<Semaphore>,
    disk: Arc<Semaphore>,
}

impl Admission {
    pub fn new(slots: Slots) -> Admission {
        Admission {
            cpu: Arc::new(Semaphore::new(slots.cpu)),
            network: Arc::new(Semaphore::new(slots.network)),
            disk: Arc::new(Semaphore::new(slots.disk)),
        }
    }

    pub async fn admit(
        &self,
        resource: Resource,
        token: &CancellationToken,
    ) -> Option<OwnedSemaphorePermit> {
        if token.is_cancelled() {
            return None;
        }
        tokio::select! {
            biased;
            permit = Arc::clone(self.slots(resource)).acquire_owned() => permit.ok(),
            () = token.cancelled() => None,
        }
    }

    pub fn free(&self, resource: Resource) -> usize {
        self.slots(resource).available_permits()
    }

    fn slots(&self, resource: Resource) -> &Arc<Semaphore> {
        match resource {
            Resource::Cpu => &self.cpu,
            Resource::Network => &self.network,
            Resource::Disk => &self.disk,
        }
    }
}

#[cfg(test)]
mod tests;
