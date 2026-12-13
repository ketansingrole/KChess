use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use kchess_games::controller::{Revision, Verdict};
use kchess_games::local::{LocalContext, LocalController, LocalEffect, LocalInput};
use tokio::sync::Notify;

use super::*;

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Add(u64),
    Echo(u64),
}

struct Counter {
    session: SessionId,
    revision: Revision,
    total: u64,
    released: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<Step>>>,
}

impl Drop for Counter {
    fn drop(&mut self) {
        self.released.fetch_add(1, Ordering::SeqCst);
    }
}

impl Controller for Counter {
    type Input = Step;
    type Context = ();
    type Effect = u64;
    type Refusal = ();

    fn session(&self) -> SessionId {
        self.session
    }

    fn revision(&self) -> Revision {
        self.revision
    }

    fn step(&mut self, input: Step, _: &()) -> Outcome<u64, ()> {
        lock(&self.seen).push(input.clone());
        let amount = match input {
            Step::Add(amount) | Step::Echo(amount) => amount,
        };
        self.total += amount;
        self.revision = self.revision.next();
        let effects = match input {
            Step::Add(_) => vec![self.total],
            Step::Echo(_) => Vec::new(),
        };
        Outcome::issued(self.session, self.revision, Verdict::Applied, effects)
    }
}

struct Fixture {
    released: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<Step>>>,
}

impl Fixture {
    fn new() -> Fixture {
        Fixture {
            released: Arc::default(),
            seen: Arc::default(),
        }
    }

    fn counter(&self, session: u64) -> Counter {
        Counter {
            session: SessionId::new(session),
            revision: Revision::FIRST,
            total: 0,
            released: self.released.clone(),
            seen: self.seen.clone(),
        }
    }

    fn seen(&self) -> Vec<Step> {
        lock(&self.seen).clone()
    }
}

#[derive(Default)]
struct Record {
    performed: Mutex<Vec<u64>>,
    gate: Option<Arc<Notify>>,
    echo: bool,
}

struct Recorder(Arc<Record>);

impl Perform<Counter> for Recorder {
    fn perform(&self, issued: Issued<u64>) -> Performed<Step> {
        let record = self.0.clone();
        Box::pin(async move {
            if let Some(gate) = &record.gate {
                gate.notified().await;
            }
            lock(&record.performed).push(issued.effect);
            record.echo.then_some(Step::Echo(1000))
        })
    }
}

fn recorder(record: Record) -> (Arc<Record>, Recorder) {
    let record = Arc::new(record);
    (record.clone(), Recorder(record))
}

#[tokio::test]
async fn inputs_are_stepped_and_their_effects_performed_in_order() {
    let fixture = Fixture::new();
    let (record, perform) = recorder(Record::default());
    let owner = Owner::open(fixture.counter(1), 4, || (), perform);
    for amount in [1, 2, 3] {
        let outcome = owner.send(Step::Add(amount)).await.unwrap();
        assert!(outcome.applied());
    }
    owner.close().await;
    assert_eq!(fixture.seen(), [1, 2, 3].map(Step::Add));
    assert_eq!(*lock(&record.performed), [1, 3, 6]);
    assert_eq!(owner.lifecycle(), Lifecycle::Closed);
}

#[tokio::test]
async fn an_effects_answer_is_fed_back_as_the_next_input() {
    let fixture = Fixture::new();
    let (_, perform) = recorder(Record {
        echo: true,
        ..Record::default()
    });
    let owner = Owner::open(fixture.counter(1), 4, || (), perform);
    owner.send(Step::Add(1)).await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while !fixture.seen().contains(&Step::Echo(1000)) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    owner.close().await;
}

#[tokio::test]
async fn closing_refuses_new_input_and_releases_the_controller_once() {
    let fixture = Fixture::new();
    let (_, perform) = recorder(Record::default());
    let owner = Owner::open(fixture.counter(1), 4, || (), perform);
    let again = owner.clone();
    tokio::join!(owner.close(), again.close());
    owner.close().await;
    assert_eq!(fixture.released.load(Ordering::SeqCst), 1);
    assert_eq!(owner.send(Step::Add(1)).await.unwrap_err(), Refused::Closed);
    assert_eq!(owner.offer(Step::Add(1)).unwrap_err(), Refused::Closed);
    assert!(fixture.seen().is_empty());
}

#[tokio::test]
async fn a_completion_that_arrives_after_close_cannot_revive_the_session() {
    let fixture = Fixture::new();
    let gate = Arc::new(Notify::new());
    let (record, perform) = recorder(Record {
        gate: Some(gate.clone()),
        echo: true,
        ..Record::default()
    });
    let owner = Owner::open(fixture.counter(1), 4, || (), perform);
    owner.send(Step::Add(1)).await.unwrap();
    owner.close().await;
    gate.notify_waiters();
    tokio::task::yield_now().await;
    assert_eq!(fixture.seen(), [Step::Add(1)]);
    assert!(lock(&record.performed).is_empty());
    assert_eq!(fixture.released.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn input_waiting_when_the_session_closes_is_answered_closed() {
    let fixture = Fixture::new();
    let gate = Arc::new(Notify::new());
    let (_, perform) = recorder(Record {
        gate: Some(gate),
        ..Record::default()
    });
    let owner = Owner::open(fixture.counter(1), 1, || (), perform);
    let mut waiting = Vec::new();
    for amount in 1..=6 {
        match owner.offer(Step::Add(amount)) {
            Ok(answer) => waiting.push(answer),
            Err(refused) => assert_eq!(refused, Refused::Full),
        }
        tokio::task::yield_now().await;
    }
    assert!(
        owner.offer(Step::Add(99)).unwrap_err() == Refused::Full,
        "a stalled session's intake stays bounded"
    );
    owner.close().await;
    let mut answered = 0;
    for answer in waiting {
        if answer.await.is_ok() {
            answered += 1;
        }
    }
    assert!(answered < 6);
    assert!(!fixture.seen().contains(&Step::Add(99)));
}

#[tokio::test]
async fn closing_one_session_leaves_another_running() {
    let fixture = Fixture::new();
    let (first_record, first_perform) = recorder(Record::default());
    let (second_record, second_perform) = recorder(Record::default());
    let first = Owner::open(fixture.counter(1), 4, || (), first_perform);
    let second = Owner::open(fixture.counter(2), 4, || (), second_perform);
    first.send(Step::Add(1)).await.unwrap();
    first.close().await;
    assert_eq!(second.lifecycle(), Lifecycle::Active);
    second.send(Step::Add(5)).await.unwrap();
    second.close().await;
    assert_eq!(*lock(&first_record.performed), [1]);
    assert_eq!(*lock(&second_record.performed), [5]);
    assert_eq!(fixture.released.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_session_dropped_without_closing_releases_its_controller() {
    let fixture = Fixture::new();
    let (_, perform) = recorder(Record::default());
    let owner = Owner::open(fixture.counter(1), 4, || (), perform);
    owner.send(Step::Add(1)).await.unwrap();
    drop(owner);
    tokio::time::timeout(Duration::from_secs(2), async {
        while fixture.released.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

struct Effects(Arc<Mutex<Vec<LocalEffect>>>);

impl Perform<LocalController> for Effects {
    fn perform(&self, issued: Issued<LocalEffect>) -> Performed<LocalInput> {
        lock(&self.0).push(issued.effect);
        Box::pin(async { None })
    }
}

#[tokio::test]
async fn a_local_game_is_played_through_its_owner() {
    let game = kchess_domain::games::local::LocalGame::resume(None, 0.0).unwrap();
    let performed = Arc::new(Mutex::new(Vec::new()));
    let owner = Owner::open(
        LocalController::new(SessionId::new(3), game),
        8,
        || LocalContext { now: 0.0 },
        Effects(performed.clone()),
    );
    let first = owner
        .send(LocalInput::Move {
            uci: "e2e4".into(),
            seen: Revision::FIRST,
        })
        .await
        .unwrap();
    assert!(first.applied());
    let stale = owner
        .send(LocalInput::Move {
            uci: "d2d4".into(),
            seen: Revision::FIRST,
        })
        .await
        .unwrap();
    assert!(matches!(stale.verdict, Verdict::Refused(_)));
    owner.close().await;
    let saves = lock(&performed)
        .iter()
        .filter(|effect| matches!(effect, LocalEffect::SaveSession(_)))
        .count();
    assert_eq!(saves, 1);
}
