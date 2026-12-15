use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Poll;

use futures_util::poll;
use kchess_contracts::error::CoreError;
use kchess_core_engine::engine::scheduler::{Priority, Scheduler};
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn preempts_lower_priority_work_and_releases_queued_work_in_priority_order() {
    let scheduler = Scheduler::with_budget(1, || false);
    let review = CancellationToken::new();
    let release = scheduler
        .acquire(Priority::Review, &review)
        .await
        .expect("first lease");

    let analysis_token = CancellationToken::new();
    let analysis = scheduler.acquire(Priority::Analysis, &analysis_token);
    tokio::pin!(analysis);
    assert!(poll!(&mut analysis).is_pending());
    assert!(review.is_cancelled(), "analysis preempts the review");

    let computer_token = CancellationToken::new();
    let computer = scheduler.acquire(Priority::Computer, &computer_token);
    tokio::pin!(computer);
    assert!(poll!(&mut computer).is_pending());
    assert!(!analysis_token.is_cancelled(), "a waiter is not preempted");

    drop(release);
    let release_computer = computer.await.expect("computer lease");
    assert!(
        poll!(&mut analysis).is_pending(),
        "analysis waits while the computer holds the budget"
    );

    drop(release_computer);
    let Poll::Ready(release_analysis) = poll!(&mut analysis) else {
        panic!("analysis is granted once the computer is done");
    };
    drop(release_analysis.expect("analysis lease"));
}

#[tokio::test]
async fn an_aborted_signal_never_starts_work() {
    let scheduler = Scheduler::with_budget(1, || false);
    let cancel = CancellationToken::new();
    cancel.cancel();
    let ran = AtomicUsize::new(0);
    let result = scheduler
        .with_lease(Priority::Review, &cancel, async {
            ran.fetch_add(1, Ordering::SeqCst);
            Ok::<(), CoreError>(())
        })
        .await;
    assert!(result.is_err());
    assert_eq!(ran.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_two_core_move_preempts_review_while_import_and_download_keep_their_permits() {
    use kchess_contracts::types::{JobKind, JobOwner};
    use kchess_core_base::admission::{Admission, Budgets, Class};
    use kchess_core_base::jobs::{Jobs, Resource};
    use kchess_core_engine::engine::scheduler::default_budget;

    for battery in [false, true] {
        let scheduler = Scheduler::with_budget(default_budget(2), move || battery);
        let admission = Admission::new(Budgets::for_cores(2));
        let jobs = Jobs::default();
        let import = jobs.admit(JobKind::GameImport, JobOwner::Profile);
        let download = jobs.admit(JobKind::GameDownload, JobOwner::Profile);
        let disk = import
            .admitted(&admission, Class::Background)
            .await
            .unwrap();
        let network = download
            .admitted(&admission, Class::Background)
            .await
            .unwrap();
        let review = CancellationToken::new();
        let running = scheduler.acquire(Priority::Review, &review).await.unwrap();
        let token = CancellationToken::new();
        let computer = scheduler.acquire(Priority::Computer, &token);
        tokio::pin!(computer);
        assert!(poll!(&mut computer).is_pending());
        assert!(review.is_cancelled());
        drop(running);
        let turn = computer.await.unwrap();
        assert_eq!(admission.in_use(Resource::Disk), 1);
        assert_eq!(admission.in_use(Resource::Network), 1);
        drop((disk, network, turn));
        assert_eq!(admission.in_use(Resource::Disk), 0);
        assert_eq!(admission.in_use(Resource::Network), 0);
        let resumed = scheduler
            .acquire(Priority::Review, &CancellationToken::new())
            .await
            .unwrap();
        drop(resumed);
    }
}
