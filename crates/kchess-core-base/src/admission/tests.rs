use std::time::Duration;

use tokio::sync::OwnedSemaphorePermit;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::{Admission, Slots};
use crate::jobs::Resource;

async fn admitted_soon(admission: &Admission, resource: Resource) -> Option<OwnedSemaphorePermit> {
    let token = CancellationToken::new();
    tokio::time::timeout(Duration::from_millis(50), admission.admit(resource, &token))
        .await
        .ok()
        .flatten()
}

async fn waiting_for_cpu(admission: &Admission, token: &CancellationToken) -> JoinHandle<bool> {
    let (admission, token) = (admission.clone(), token.clone());
    let waiting =
        crate::tasks::spawn(async move { admission.admit(Resource::Cpu, &token).await.is_some() });
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(!waiting.is_finished());
    waiting
}

#[tokio::test(start_paused = true)]
async fn two_cores_allow_one_cpu_task_alongside_an_import() {
    use crate::jobs::policy;
    use kchess_contracts::types::JobKind;
    let admission = Admission::new(Slots::for_cores(2));
    let import = admitted_soon(&admission, policy(JobKind::GameImport).resource).await;
    assert!(import.is_some());
    let cpu = admitted_soon(&admission, Resource::Cpu).await;
    assert!(cpu.is_some());
    assert!(admitted_soon(&admission, Resource::Cpu).await.is_none());
    assert_eq!(admission.free(Resource::Disk), 0);
    drop((cpu, import));
    assert!(admitted_soon(&admission, Resource::Cpu).await.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_stopped_job_gives_its_slot_to_the_next_waiting() {
    let admission = Admission::new(Slots::for_cores(2));
    let first = admitted_soon(&admission, Resource::Cpu).await;
    assert!(first.is_some());
    let waiting = waiting_for_cpu(&admission, &CancellationToken::new()).await;
    drop(first);
    assert!(waiting.await.expect("joins"));
    assert_eq!(admission.free(Resource::Cpu), 1);
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_wait_leaves_the_queue() {
    let admission = Admission::new(Slots::for_cores(2));
    let held = admitted_soon(&admission, Resource::Cpu).await;
    assert!(held.is_some());
    let stop = CancellationToken::new();
    let waiting = waiting_for_cpu(&admission, &stop).await;
    stop.cancel();
    assert!(!waiting.await.expect("joins"));
    drop(held);
    assert_eq!(admission.free(Resource::Cpu), 1);
}

#[test]
fn background_work_takes_half_the_cores_beside_the_first_and_never_none() {
    let cpu = |cores| Slots::for_cores(cores).cpu;
    assert_eq!([1, 2, 3, 8].map(cpu), [1, 1, 1, 3]);
}
