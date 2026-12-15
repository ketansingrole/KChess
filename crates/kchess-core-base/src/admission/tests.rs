use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::{Admission, Budget, Budgets, Class, Refused};
use crate::jobs::Resource;

fn two_slots() -> Admission {
    Admission::new(Budgets {
        cpu: Budget {
            slots: 2,
            reserved: 1,
        },
        ..Budgets::for_cores(2)
    })
}

async fn admitted_soon(
    admission: &Admission,
    class: Class,
    token: &CancellationToken,
) -> Option<super::Permit> {
    tokio::time::timeout(
        Duration::from_millis(50),
        admission.admit(Resource::Cpu, class, token),
    )
    .await
    .ok()
    .and_then(Result::ok)
}

#[tokio::test(start_paused = true)]
async fn production_two_core_limits_allow_one_background_cpu_task_alongside_an_import() {
    use crate::jobs::policy;
    use kchess_contracts::types::JobKind;
    let admission = Admission::new(Budgets::for_cores(2));
    let token = CancellationToken::new();
    let import = admission
        .admit(
            policy(JobKind::GameImport).resource,
            Class::Background,
            &token,
        )
        .await
        .unwrap();
    let cpu = admitted_soon(&admission, Class::Background, &token)
        .await
        .unwrap();
    assert!(
        admitted_soon(&admission, Class::Background, &token)
            .await
            .is_none()
    );
    assert_eq!(admission.in_use(Resource::Disk), 1);
    assert_eq!(admission.in_use(Resource::Cpu), 1);
    drop((cpu, import));
    assert!(
        admitted_soon(&admission, Class::Interactive, &token)
            .await
            .is_some()
    );
    assert_eq!(admission.waiting(), 0);
}

#[tokio::test(start_paused = true)]
async fn two_slots_reserve_one_for_interactive_work() {
    let admission = two_slots();
    let token = CancellationToken::new();
    let import = admitted_soon(&admission, Class::Background, &token).await;
    assert!(import.is_some());
    assert!(
        admitted_soon(&admission, Class::Background, &token)
            .await
            .is_none(),
        "a second background job took the interactive share"
    );
    let computer = admitted_soon(&admission, Class::Interactive, &token).await;
    assert!(
        computer.is_some(),
        "a computer move waited behind an import"
    );
    assert_eq!(admission.in_use(Resource::Cpu), 2);
}

#[tokio::test(start_paused = true)]
async fn a_stopped_job_gives_its_share_to_the_next_waiting() {
    let admission = two_slots();
    let token = CancellationToken::new();
    let first = admitted_soon(&admission, Class::Background, &token)
        .await
        .expect("admitted");
    let waiting = {
        let admission = admission.clone();
        let token = token.clone();
        crate::tasks::spawn(async move {
            admission
                .admit(Resource::Cpu, Class::Background, &token)
                .await
                .map(|_| ())
        })
    };
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(admission.waiting(), 1);
    drop(first);
    assert_eq!(waiting.await.expect("joins"), Ok(()));
    assert_eq!(admission.in_use(Resource::Cpu), 0);
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_wait_leaves_the_queue() {
    let admission = two_slots();
    let token = CancellationToken::new();
    let _held = admitted_soon(&admission, Class::Background, &token)
        .await
        .expect("admitted");
    let stop = CancellationToken::new();
    let waiting = {
        let admission = admission.clone();
        let stop = stop.clone();
        crate::tasks::spawn(async move {
            admission
                .admit(Resource::Cpu, Class::Background, &stop)
                .await
                .map(|_| ())
        })
    };
    tokio::time::sleep(Duration::from_millis(10)).await;
    stop.cancel();
    assert_eq!(waiting.await.expect("joins"), Err(Refused));
    assert_eq!(admission.waiting(), 0);
}

#[tokio::test(start_paused = true)]
async fn background_work_waits_while_held_back_and_resumes_when_allowed() {
    let admission = two_slots();
    let token = CancellationToken::new();
    admission.hold_back(true);
    assert!(
        admitted_soon(&admission, Class::Background, &token)
            .await
            .is_none()
    );
    assert!(
        admitted_soon(&admission, Class::Interactive, &token)
            .await
            .is_some()
    );
    let waiting = {
        let admission = admission.clone();
        let token = token.clone();
        crate::tasks::spawn(async move {
            admission
                .admit(Resource::Cpu, Class::Background, &token)
                .await
                .map(|_| ())
        })
    };
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(admission.waiting(), 1);
    admission.hold_back(false);
    assert_eq!(waiting.await.expect("joins"), Ok(()));
}

#[tokio::test(start_paused = true)]
async fn background_work_starved_past_its_patience_goes_before_newer_interactive_work() {
    let admission = Admission::new(Budgets {
        cpu: Budget {
            slots: 2,
            reserved: 1,
        },
        patience: Duration::from_secs(5),
        ..Budgets::for_cores(2)
    });
    let token = CancellationToken::new();
    let first = admitted_soon(&admission, Class::Interactive, &token)
        .await
        .expect("admitted");
    let _second = admitted_soon(&admission, Class::Interactive, &token)
        .await
        .expect("admitted");
    let starved = {
        let admission = admission.clone();
        let token = token.clone();
        crate::tasks::spawn(async move {
            admission
                .admit(Resource::Cpu, Class::Background, &token)
                .await
        })
    };
    tokio::time::sleep(Duration::from_secs(6)).await;
    let newer = {
        let admission = admission.clone();
        let token = token.clone();
        crate::tasks::spawn(async move {
            admission
                .admit(Resource::Cpu, Class::Interactive, &token)
                .await
                .map(|_| ())
        })
    };
    tokio::time::sleep(Duration::from_millis(10)).await;
    drop(first);
    let _starved = starved.await.expect("joins").expect("admitted");
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(!newer.is_finished());
    let waited = admission.measured(Resource::Cpu, Class::Background);
    assert_eq!(waited.admitted, 1);
    assert!(waited.longest_wait >= Duration::from_secs(6));
    newer.abort();
}

#[tokio::test(start_paused = true)]
async fn waits_and_runs_are_measured() {
    let admission = two_slots();
    let token = CancellationToken::new();
    let permit = admitted_soon(&admission, Class::Interactive, &token)
        .await
        .expect("admitted");
    tokio::time::sleep(Duration::from_secs(2)).await;
    drop(permit);
    let measured = admission.measured(Resource::Cpu, Class::Interactive);
    assert_eq!(measured.admitted, 1);
    assert_eq!(measured.longest_wait, Duration::ZERO);
    assert!(measured.longest_run >= Duration::from_secs(2));
}

#[test]
fn a_single_core_still_admits_background_work() {
    let budgets = Budgets::for_cores(1);
    assert_eq!(budgets.cpu.slots, 1);
    assert_eq!(budgets.cpu.background(), 1);
    let two = Budgets::for_cores(2);
    assert_eq!(two.cpu.slots, 1);
    let eight = Budgets::for_cores(8);
    assert_eq!((eight.cpu.slots, eight.cpu.background()), (7, 3));
}
