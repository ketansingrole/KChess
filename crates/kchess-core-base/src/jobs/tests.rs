use std::time::Duration;

use kchess_contracts::CoreError;
use kchess_contracts::types::{
    GameDbPhase, GameDbProgress, JobDetail, JobKind, JobOwner, JobPhase,
};

use super::{Jobs, Retention};

const WINDOW: JobOwner = JobOwner::Connection { id: 7 };

fn phase_of(jobs: &Jobs, id: kchess_contracts::types::JobId) -> Option<JobPhase> {
    jobs.snapshot()
        .value
        .into_iter()
        .find(|job| job.id == id)
        .map(|job| job.phase)
}

#[test]
fn a_cancel_arriving_after_completion_changes_nothing() {
    let jobs = Jobs::default();
    let ticket = jobs.admit(JobKind::TablebaseDownload, JobOwner::Profile);
    let id = ticket.id();
    assert!(ticket.start());
    assert_eq!(ticket.finish(&Ok(())), JobPhase::Finished);
    assert!(!jobs.cancel(id));
    assert_eq!(phase_of(&jobs, id), Some(JobPhase::Finished));
}

#[test]
fn work_that_completes_while_cancelling_is_reported_as_finished_once() {
    let jobs = Jobs::default();
    let ticket = jobs.admit(JobKind::GameImport, JobOwner::Profile);
    let id = ticket.id();
    ticket.start();
    assert!(jobs.cancel(id));
    assert_eq!(phase_of(&jobs, id), Some(JobPhase::Cancelling));
    assert!(ticket.is_cancelled());
    assert_eq!(ticket.finish(&Ok(())), JobPhase::Finished);
    assert!(!jobs.cancel(id));
    let finished: Vec<_> = jobs
        .snapshot()
        .value
        .into_iter()
        .filter(|job| job.id == id)
        .collect();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].phase, JobPhase::Finished);
}

#[test]
fn work_that_stops_because_it_was_cancelled_is_reported_as_cancelled() {
    let jobs = Jobs::default();
    let ticket = jobs.admit(JobKind::Review, JobOwner::Profile);
    let id = ticket.id();
    ticket.start();
    jobs.cancel(id);
    assert_eq!(
        ticket.finish(&Err(crate::tasks::aborted())),
        JobPhase::Cancelled
    );
    assert_eq!(phase_of(&jobs, id), Some(JobPhase::Cancelled));
}

#[test]
fn a_queued_job_cancelled_before_it_starts_never_runs() {
    let jobs = Jobs::default();
    let ticket = jobs.admit(JobKind::AccountSync, JobOwner::Profile);
    let id = ticket.id();
    assert!(jobs.cancel(id));
    assert!(!ticket.start());
    assert_eq!(ticket.finish(&Ok(())), JobPhase::Cancelled);
    assert_eq!(phase_of(&jobs, id), Some(JobPhase::Cancelled));
}

#[test]
fn a_failure_keeps_its_reason() {
    let jobs = Jobs::default();
    let ticket = jobs.admit(JobKind::TablebaseDownload, JobOwner::Profile);
    let id = ticket.id();
    ticket.start();
    let failed = CoreError::new(kchess_contracts::said::READ);
    assert_eq!(
        ticket.finish(&Err(failed)),
        JobPhase::Failed {
            message: kchess_contracts::said::READ
        }
    );
    assert!(matches!(phase_of(&jobs, id), Some(JobPhase::Failed { .. })));
}

#[test]
fn losing_a_window_stops_its_jobs_and_leaves_profile_jobs_running() {
    let jobs = Jobs::default();
    let its = jobs.admit(JobKind::GameImport, WINDOW);
    let profile = jobs.admit(JobKind::TablebaseDownload, JobOwner::Profile);
    its.start();
    profile.start();
    assert_eq!(jobs.release(WINDOW), 1);
    assert!(its.is_cancelled());
    assert!(!profile.is_cancelled());
    assert_eq!(phase_of(&jobs, profile.id()), Some(JobPhase::Running));
}

#[tokio::test]
async fn a_watcher_detaching_leaves_the_job_running() {
    let jobs = Jobs::default();
    let ticket = jobs.admit(JobKind::VoiceModel, JobOwner::Profile);
    ticket.start();
    let mut watcher = jobs.watch();
    ticket.progress(5, Some(10));
    watcher
        .changed()
        .await
        .expect("the jobs are still published");
    assert_eq!(watcher.borrow().value[0].done, 5);
    drop(watcher);
    assert!(!ticket.is_cancelled());
    assert_eq!(phase_of(&jobs, ticket.id()), Some(JobPhase::Running));
}

#[test]
fn every_change_is_published_under_a_newer_revision() {
    let jobs = Jobs::default();
    let before = jobs.snapshot().revision;
    let ticket = jobs.admit(JobKind::GameImport, JobOwner::Profile);
    let admitted = jobs.snapshot().revision;
    ticket.start();
    let started = jobs.snapshot().revision;
    assert!(before < admitted && admitted < started);
}

#[test]
fn a_ticket_dropped_unfinished_ends_its_job_as_cancelled() {
    let jobs = Jobs::default();
    let ticket = jobs.admit(JobKind::GameImport, JobOwner::Profile);
    let id = ticket.id();
    ticket.start();
    drop(ticket);
    assert_eq!(phase_of(&jobs, id), Some(JobPhase::Cancelled));
}

#[test]
fn only_the_most_recent_ended_jobs_are_kept() {
    let jobs = Jobs::new(Retention {
        most: 3,
        longest: Duration::from_secs(3600),
    });
    let ids: Vec<_> = (0..10)
        .map(|_| {
            let ticket = jobs.admit(JobKind::Review, JobOwner::Profile);
            let id = ticket.id();
            ticket.start();
            ticket.finish(&Ok(()));
            id
        })
        .collect();
    let kept: Vec<_> = jobs
        .snapshot()
        .value
        .into_iter()
        .map(|job| job.id)
        .collect();
    assert_eq!(kept, ids[7..]);
}

#[tokio::test(start_paused = true)]
async fn ended_jobs_are_forgotten_once_they_are_old() {
    let jobs = Jobs::new(Retention {
        most: 20,
        longest: Duration::from_secs(60),
    });
    let ticket = jobs.admit(JobKind::Review, JobOwner::Profile);
    ticket.start();
    ticket.finish(&Ok(()));
    assert_eq!(jobs.snapshot().value.len(), 1);
    tokio::time::advance(Duration::from_secs(61)).await;
    assert!(jobs.snapshot().value.is_empty());
}

#[tokio::test]
async fn racing_cancels_against_completions_settles_each_job_once() {
    let jobs = Jobs::default();
    for _ in 0..200 {
        let ticket = jobs.admit(JobKind::Review, JobOwner::Profile);
        let id = ticket.id();
        ticket.start();
        let canceller = {
            let jobs = jobs.clone();
            crate::tasks::spawn(async move { jobs.cancel(id) })
        };
        let finisher = crate::tasks::spawn(async move { ticket.finish(&Ok(())) });
        canceller.await.expect("the cancel ran");
        let settled = finisher.await.expect("the finish ran");
        assert_eq!(settled, JobPhase::Finished);
        assert_eq!(phase_of(&jobs, id), Some(settled));
    }
}

#[test]
fn a_change_that_changes_nothing_publishes_nothing() {
    let jobs = Jobs::default();
    let ticket = jobs.admit(JobKind::TablebaseDownload, JobOwner::Profile);
    ticket.start();
    ticket.progress(3, Some(9));
    let before = jobs.snapshot().revision;
    ticket.progress(3, Some(9));
    assert!(!ticket.start());
    assert!(!jobs.cancel(kchess_contracts::types::JobId(999)));
    assert_eq!(jobs.snapshot().revision, before);
}

#[test]
fn every_change_reaches_the_publisher_in_order() {
    let jobs = Jobs::default();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let into = std::sync::Arc::clone(&seen);
    jobs.publish_to(move |revised| into.lock().expect("unpoisoned").push(revised.revision));
    let ticket = jobs.admit(JobKind::Review, JobOwner::Profile);
    ticket.start();
    ticket.finish(&Ok(()));
    let seen = seen.lock().expect("unpoisoned").clone();
    assert_eq!(seen.len(), 3);
    assert!(seen.windows(2).all(|pair| pair[0] < pair[1]));
}

#[tokio::test(start_paused = true)]
async fn a_job_stays_queued_until_admitted_and_a_cancel_while_queued_ends_it() {
    use crate::admission::{Admission, Budget, Budgets, Class};
    let admission = Admission::new(Budgets {
        disk: Budget {
            slots: 1,
            reserved: 0,
        },
        ..Budgets::for_cores(2)
    });
    let jobs = Jobs::default();
    let first = jobs.admit(JobKind::GameImport, JobOwner::Profile);
    let _running = first
        .admitted(&admission, Class::Background)
        .await
        .expect("admitted");
    let second = jobs.admit(JobKind::GameImport, JobOwner::Profile);
    let id = second.id();
    let waiting = {
        let admission = admission.clone();
        crate::tasks::spawn(async move {
            let admitted = second.admitted(&admission, Class::Background).await;
            (admitted.is_some(), second.finish(&Ok(())))
        })
    };
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(phase_of(&jobs, id), Some(JobPhase::Queued));
    assert!(jobs.cancel(id));
    assert_eq!(waiting.await.expect("joins"), (false, JobPhase::Cancelled));
    assert_eq!(admission.waiting(), 0);
}

#[test]
fn a_running_job_that_cannot_stop_is_not_cancelled_but_a_queued_one_is() {
    let jobs = Jobs::default();
    let running = jobs.admit(JobKind::AccountSync, JobOwner::Profile);
    running.start();
    assert!(!jobs.cancel(running.id()));
    assert!(!running.is_cancelled());
    assert_eq!(phase_of(&jobs, running.id()), Some(JobPhase::Running));
    let queued = jobs.admit(JobKind::AccountSync, JobOwner::Profile);
    assert!(jobs.cancel(queued.id()));
    assert!(
        !jobs
            .snapshot()
            .value
            .iter()
            .find(|job| job.id == running.id())
            .expect("listed")
            .cancellable
    );
}

#[test]
fn work_that_yields_waits_in_the_queue_and_starts_again() {
    let jobs = Jobs::default();
    let ticket = jobs.admit(JobKind::Review, JobOwner::Profile);
    let id = ticket.id();
    assert!(!ticket.wait());
    assert!(ticket.start());
    assert!(ticket.wait());
    assert_eq!(phase_of(&jobs, id), Some(JobPhase::Queued));
    assert!(ticket.start());
    assert_eq!(ticket.finish(&Ok(())), JobPhase::Finished);
}

#[test]
fn a_waiting_job_cancelled_never_starts_again() {
    let jobs = Jobs::default();
    let ticket = jobs.admit(JobKind::Review, JobOwner::Profile);
    let id = ticket.id();
    ticket.start();
    ticket.wait();
    assert!(jobs.cancel(id));
    assert!(!ticket.start());
    assert_eq!(phase_of(&jobs, id), Some(JobPhase::Cancelled));
}

#[tokio::test]
async fn a_dropped_ticket_wakes_whoever_waits_for_its_cancel() {
    let jobs = Jobs::default();
    let ticket = jobs.admit(JobKind::Review, JobOwner::Profile);
    let stopped = ticket.when_cancelled();
    drop(ticket);
    tokio::time::timeout(Duration::from_secs(1), stopped)
        .await
        .expect("the wait ends with the ticket");
}

#[test]
fn progress_describes_the_running_job_and_not_one_waiting_or_refused_after_it() {
    let jobs = Jobs::default();
    let running = jobs.admit(JobKind::GameDownload, JobOwner::Profile);
    running.start();
    let later = jobs.admit(JobKind::GameImport, JobOwner::Profile);
    let other = jobs.admit(JobKind::PuzzleDbDownload, JobOwner::Profile);
    other.start();
    let detail = JobDetail::GameDb(GameDbProgress {
        phase: GameDbPhase::Indexing,
        database: "master".into(),
        games: 12,
        skipped: 1,
        bytes: 300,
        total_bytes: Some(400),
        month: None,
        message: None,
    });
    jobs.describe(&detail);
    later.start();
    jobs.describe(&detail);
    for job in jobs.snapshot().value {
        let described = job.id == running.id();
        assert_eq!(job.detail.is_some(), described, "{job:?}");
        assert_eq!((job.done, job.total) == (300, Some(400)), described);
    }
    let before = jobs.snapshot().revision;
    jobs.describe(&detail);
    assert_eq!(
        jobs.snapshot().revision,
        before,
        "nothing new, nothing said"
    );
}
