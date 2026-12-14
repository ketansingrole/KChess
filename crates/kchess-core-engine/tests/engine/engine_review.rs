use crate::support;
use kchess_contracts::types::{JobKind, JobPhase};
use kchess_core_base::jobs::Jobs;
use kchess_core_base::time::now_ms;

use std::path::PathBuf;
use std::sync::Arc;

use kchess_core_engine::engine::review::{
    Pause, ReviewRequest, ReviewRequestFields, ReviewStore, Reviews, StoredReview,
};
use kchess_core_engine::engine::scheduler::Scheduler;
use kchess_core_engine::engine::status::EngineLocations;
use support::reviews::{GameRow, ReviewDb, ScriptedHost, settings};
use support::{Recording, context, fake_path, log_path, scheduler};

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const SCHOLARS_MATE: [&str; 7] = ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"];

struct Rig {
    reviews: Reviews,
    host: Arc<ScriptedHost>,
    store: Arc<ReviewDb>,
    _recording: Arc<Recording>,
    _log: PathBuf,
}

fn rig_on(scheduler: Arc<Scheduler>, mode: &str, name: &str, auto: &str, on_battery: bool) -> Rig {
    let store = ReviewDb::new();
    let recording = support::host();
    let log = log_path(name);
    let mut ctx = context(&recording, scheduler, mode, &log);
    ctx.locations = Arc::new(locations_with_the_scripted_engine_for_variants());
    let reviews = Reviews::new(ctx, store.database.clone());
    let host = ScriptedHost::new(store.clone(), settings(auto, on_battery));
    reviews.setup_reviews(host.clone());
    Rig {
        reviews,
        host,
        store,
        _recording: recording,
        _log: log,
    }
}

fn locations_with_the_scripted_engine_for_variants() -> EngineLocations {
    let mut locations = support::locations();
    locations.variant = PathBuf::from(fake_path());
    locations
}

fn rig(mode: &str, name: &str, battery: bool, auto: &str, on_battery: bool) -> Rig {
    rig_on(scheduler(4, battery), mode, name, auto, on_battery)
}

fn moves(list: &[&str]) -> Vec<String> {
    list.iter().map(|mv| (*mv).to_string()).collect()
}

fn asked(list: &[&str], change: impl FnOnce(&mut ReviewRequestFields)) -> ReviewRequest {
    let mut fields = ReviewRequestFields {
        fen: START.to_string(),
        moves: moves(list),
        game_id: None,
        account: None,
        variant: None,
    };
    change(&mut fields);
    ReviewRequest::new(fields).expect("a review the core takes")
}

fn key_of(fen: &str, list: &[&str]) -> String {
    kchess_domain::records::review::review_key(fen, list, None)
}

#[tokio::test]
async fn a_cached_lichess_review_is_linked_to_the_requesting_game() {
    let rig = rig("review", "links", false, "off", true);
    let key = key_of(START, &["e2e4", "e7e5"]);
    rig.store.put(StoredReview {
        key: key.clone(),
        fen: START.into(),
        moves: moves(&["e2e4", "e7e5"]),
        source: kchess_contracts::types::ReviewSource::Lichess,
        engine: None,
        evals: vec![None, None, None],
        depth: 0,
        complete: true,
        updated_at: 1,
        game_id: None,
        judgments: None,
        accuracy: None,
        variant: None,
        rest: kchess_domain::records::review::Unread::default(),
    });
    let asking = asked(&["e2e4", "e7e5"], |asking| {
        asking.game_id = Some("Game0002".into());
    });
    let stored = rig
        .reviews
        .request_review(asking)
        .await
        .expect("the request")
        .expect("the cached review");
    assert_eq!(stored.game_id.as_deref(), Some("Game0002"));
    support::wire::assert_wire_steady("reviewRequest.linked", &stored, &["updatedAt", "engine"]);
    assert!(
        rig.store.linked("Game0002", &key),
        "linked before the cached review is returned"
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn identical_queued_searches_keep_an_association_for_each_game() {
    let rig = rig("review", "associations", false, "off", true);
    *rig.host.busy.lock().expect("busy") = Some(Pause::Online);
    let key = key_of(START, &SCHOLARS_MATE);
    for game in ["Game0001", "Game0002"] {
        let asking = asked(&SCHOLARS_MATE, |asking| asking.game_id = Some(game.into()));
        rig.reviews
            .request_review(asking)
            .await
            .expect("the request");
    }
    assert!(rig.store.linked("Game0001", &key));
    assert!(rig.store.linked("Game0002", &key));
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_request_for_an_account_that_is_gone_stores_nothing() {
    let rig = rig("review", "gone", false, "off", true);
    let asking = asked(&SCHOLARS_MATE, |asking| {
        asking.account = Some("gone".into());
        asking.game_id = Some("Game0009".into());
    });
    assert!(
        rig.reviews
            .request_review(asking)
            .await
            .expect("the request")
            .is_none()
    );
    assert!(rig.store.review(&key_of(START, &SCHOLARS_MATE)).is_none());
    rig.reviews.stop_reviews().await;
}

fn stored(list: &[&str], source: kchess_contracts::types::ReviewSource) -> StoredReview {
    StoredReview {
        key: key_of(START, list),
        fen: START.into(),
        moves: moves(list),
        source,
        engine: None,
        evals: vec![None; list.len() + 1],
        depth: 0,
        complete: true,
        updated_at: 1,
        game_id: None,
        judgments: None,
        accuracy: None,
        variant: None,
        rest: kchess_domain::records::review::Unread::default(),
    }
}

#[tokio::test]
async fn games_are_marked_checked_only_while_wanted() {
    let store = ReviewDb::new();
    store.add_game(GameRow {
        id: "g1".into(),
        account: "tester".into(),
        moves: "e4 e5".into(),
        pgn: None,
        perf: "blitz".into(),
        created_at: now_ms(),
    });
    let reviews = ReviewStore::new(store.database.clone());
    let ids = ["g1".to_string()];
    let checked = || async {
        reviews
            .games_to_review(&["tester".to_string()], 0)
            .await
            .expect("games")[0]
            .checked
    };
    assert!(
        !reviews
            .mark_checked_if(&ids, &|| false)
            .await
            .expect("mark")
    );
    assert!(!checked().await);
    assert!(reviews.mark_checked_if(&ids, &|| true).await.expect("mark"));
    assert!(checked().await);
}

#[tokio::test]
async fn the_review_of_the_moves_that_play_is_found() {
    let rig = rig("review", "get-review", false, "off", true);
    rig.store.put(stored(
        &["e2e4", "e7e5"],
        kchess_contracts::types::ReviewSource::Local,
    ));
    let found = rig
        .reviews
        .get_review(START, &moves(&["e2e4", "e7e5", "e1e8", "g1f3"]), None)
        .await
        .expect("the read")
        .expect("the review of the moves that play");
    assert_eq!(found.key, key_of(START, &["e2e4", "e7e5"]));
    rig.reviews.stop_reviews().await;
}

async fn review_job(jobs: &Jobs, phase: JobPhase) -> kchess_contracts::types::Job {
    tokio::time::timeout(std::time::Duration::from_secs(10), async move {
        loop {
            let listed = jobs
                .snapshot()
                .value
                .into_iter()
                .find(|job| job.kind == JobKind::Review);
            if let Some(job) = listed.filter(|job| job.phase == phase) {
                return job;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the review is listed")
}

#[tokio::test]
async fn a_review_asked_for_is_a_job_that_stops_when_cancelled_by_its_id() {
    let rig = rig("stall", "review-job", false, "off", true);
    let jobs = Jobs::default();
    rig.reviews.use_jobs(jobs.clone());
    rig.reviews
        .request_review(asked(&SCHOLARS_MATE, |_| {}))
        .await
        .expect("the request");
    let running = review_job(&jobs, JobPhase::Running).await;
    assert!(running.cancellable);
    assert!(jobs.cancel(running.id));
    let ended = review_job(&jobs, JobPhase::Cancelled).await;
    assert_eq!(ended.id, running.id);
    assert_eq!(
        rig.reviews.review_status().cancelled,
        Some(key_of(START, &SCHOLARS_MATE))
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_review_cancelled_by_its_key_ends_its_job_as_cancelled() {
    let rig = rig("stall", "review-job-key", false, "off", true);
    let jobs = Jobs::default();
    rig.reviews.use_jobs(jobs.clone());
    rig.reviews
        .request_review(asked(&SCHOLARS_MATE, |_| {}))
        .await
        .expect("the request");
    let running = review_job(&jobs, JobPhase::Running).await;
    rig.reviews.cancel_review(&key_of(START, &SCHOLARS_MATE));
    assert_eq!(review_job(&jobs, JobPhase::Cancelled).await.id, running.id);
    rig.reviews.stop_reviews().await;
}
