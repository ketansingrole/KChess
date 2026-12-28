use crate::support;
use kchess_contracts::types::{JobKind, JobPhase};
use kchess_core_base::jobs::Jobs;
use kchess_core_base::time::now_ms;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use kchess_core_engine::engine::analysis::Analysis;
use kchess_core_engine::engine::review::{
    Pause, ReviewEval, ReviewRequest, ReviewRequestFields, ReviewStore, Reviews, StoredReview,
};
use kchess_core_engine::engine::scheduler::Scheduler;
use kchess_core_engine::engine::search::Search;
use kchess_core_engine::engine::status::EngineLocations;
use serde_json::json;
use support::reviews::{GameRow, ReviewDb, ScriptedHost, settings};
use support::{Recording, context, fake_path, log_path, received, scheduler, wait_until};

const WAIT: Duration = Duration::from_secs(30);

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const SCHOLARS_MATE: [&str; 7] = ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"];

struct Rig {
    reviews: Reviews,
    host: Arc<ScriptedHost>,
    store: Arc<ReviewDb>,
    recording: Arc<Recording>,
    log: PathBuf,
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
        recording,
        log,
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
    rig.store.put(stored(
        &["e2e4", "e7e5"],
        kchess_contracts::types::ReviewSource::Lichess,
    ));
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
    wait_until(WAIT, "the review to be listed", || {
        jobs.snapshot()
            .value
            .into_iter()
            .find(|job| job.kind == JobKind::Review)
            .filter(|job| job.phase == phase)
    })
    .await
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

fn updates_of(rig: &Rig) -> Vec<StoredReview> {
    rig.host
        .updates
        .lock()
        .expect("updates")
        .iter()
        .map(|update| update.review.clone())
        .collect()
}

async fn quick_pass(rig: &Rig) -> StoredReview {
    wait_until(WAIT, "the quick pass", || {
        updates_of(rig)
            .into_iter()
            .find(|review| !review.complete && review.evals.iter().all(Option::is_some))
    })
    .await
}

#[tokio::test]
async fn a_review_interrupted_by_a_live_game_tells_no_window() {
    let rig = rig("slow-review", "live-interrupt", false, "off", true);
    rig.reviews
        .request_review(asked(&SCHOLARS_MATE, |_| {}))
        .await
        .expect("the request");
    wait_until(WAIT, "the review to search", || {
        received(&rig.log)
            .iter()
            .any(|line| line.starts_with("go "))
            .then_some(())
    })
    .await;
    *rig.host.busy.lock().expect("busy") = Some(Pause::Online);
    let before = updates_of(&rig).len();
    wait_until(WAIT, "the review to pause", || {
        let status = rig.reviews.review_status();
        (status.current.is_none() && status.paused == Some(Pause::Online)).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        updates_of(&rig).len(),
        before,
        "no review reached a window during the live game"
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn restarting_the_review_engine_stops_the_review_and_its_engine() {
    let rig = rig("stall", "restart", false, "off", true);
    rig.reviews
        .request_review(asked(&SCHOLARS_MATE, |_| {}))
        .await
        .expect("the request");
    quick_pass(&rig).await;
    assert!(!rig.recording.logged("Engine stopped"));
    rig.reviews.restart_review_engine();
    assert!(rig.recording.logged("Engine stopped"), "the engine closed");
    wait_until(WAIT, "the review to stop", || {
        (rig.host.last_status()?.current.is_none()).then_some(())
    })
    .await;
    assert!(rig.host.complete_updates().is_empty());

    assert_eq!(
        rig.host.last_status().and_then(|status| status.cancelled),
        Some(key_of(START, &SCHOLARS_MATE))
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_failed_review_closes_the_engine_left_open() {
    let rig = rig("review", "failed-closes", false, "off", true);
    rig.reviews
        .request_review(asked(&["e2e4", "e7e5"], |_| {}))
        .await
        .expect("the request");
    wait_until(WAIT, "the complete review", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    rig.host.settings.lock().expect("settings").engine_path = "/no/such/engine".into();
    rig.reviews
        .request_review(asked(&["d2d4", "d7d5"], |_| {}))
        .await
        .expect("the request");
    wait_until(WAIT, "the failed review", || rig.host.last_status()?.failed).await;
    assert!(rig.recording.logged("Engine stopped"), "the engine closed");
    rig.reviews.stop_reviews().await;
}

fn synced(rig: &Rig, id: &str, perf: &str, moves: &str) {
    rig.store.add_game(GameRow {
        id: id.into(),
        account: "tester".into(),
        moves: moves.into(),
        pgn: None,
        perf: perf.into(),
        created_at: now_ms(),
    });
}

async fn queue_at_rest(rig: &Rig) {
    wait_until(WAIT, "the queue to rest", || {
        let status = rig.reviews.review_status();
        (status.current.is_none() && status.waiting == 0).then_some(())
    })
    .await;
}

#[tokio::test]
async fn games_an_engine_that_cannot_start_left_are_reviewed_by_the_next_one() {
    let rig = rig("review", "broken-engine", false, "all", true);
    synced(&rig, "Game0001", "blitz", "e4 e5");
    synced(&rig, "Game0002", "blitz", "d4 d5");
    synced(&rig, "Game0003", "atomic", "Nf3 Nf6");
    let working = std::mem::replace(
        &mut rig.host.settings.lock().expect("settings").engine_path,
        "/no/such/engine".into(),
    );
    rig.reviews.reviews_changed();
    wait_until(WAIT, "the failed review", || {
        rig.recording.logged("Review failed").then_some(())
    })
    .await;
    queue_at_rest(&rig).await;
    assert_eq!(
        rig.host.complete_updates().len(),
        1,
        "the other engine still reviewed the variant game"
    );
    rig.host.settings.lock().expect("settings").engine_path = working;
    rig.reviews.restart_review_engine();
    rig.reviews.retry_skipped_reviews();
    wait_until(WAIT, "every game reviewed", || {
        rig.reviews.reviews_changed();
        (rig.host.complete_updates().len() == 3).then_some(())
    })
    .await;
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_live_game_that_stops_the_engines_leaves_skipped_games_skipped() {
    let rig = rig("scoreless", "live-skipped", false, "all", true);
    let searched = |moves: &str| {
        received(&rig.log)
            .iter()
            .filter(|line| line.starts_with("position ") && line.ends_with(moves))
            .count()
    };
    synced(&rig, "Game0001", "blitz", "e4 e5");
    rig.reviews.reviews_changed();
    wait_until(WAIT, "the automatic review", || {
        (searched("e2e4 e7e5") > 0).then_some(())
    })
    .await;
    queue_at_rest(&rig).await;
    let before = searched("e2e4 e7e5");

    let ctx = context(&rig.recording, scheduler(4, false), "review", &rig.log);
    kchess_core_engine::engine::stop_engines(
        &Search::new(ctx.clone()),
        &Analysis::new(ctx),
        &rig.reviews,
        false,
    );
    synced(&rig, "Game0002", "blitz", "d4 d5");
    wait_until(WAIT, "the next automatic review", || {
        rig.reviews.reviews_changed();
        (searched("d2d4 d7d5") > 0).then_some(())
    })
    .await;
    queue_at_rest(&rig).await;
    assert_eq!(searched("e2e4 e7e5"), before);
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn asking_for_a_skipped_game_puts_it_back_in_the_automatic_queue() {
    let rig = rig("scoreless", "asked-skipped", false, "all", true);
    synced(&rig, "Game0001", "blitz", "e4 e5");
    let searches = || {
        received(&rig.log)
            .iter()
            .filter(|line| line.starts_with("go "))
            .count()
    };
    rig.reviews.reviews_changed();
    wait_until(WAIT, "the automatic review", || {
        (searches() > 0).then_some(())
    })
    .await;
    queue_at_rest(&rig).await;
    let before = searches();

    *rig.host.busy.lock().expect("busy") = Some(Pause::Online);
    rig.reviews
        .request_review(asked(&["e2e4", "e7e5"], |asking| {
            asking.game_id = Some("Game0001".into());
        }))
        .await
        .expect("the request");
    rig.reviews.cancel_review(&key_of(START, &["e2e4", "e7e5"]));
    *rig.host.busy.lock().expect("busy") = None;
    wait_until(WAIT, "the automatic review again", || {
        rig.reviews.reviews_changed();
        (searches() > before).then_some(())
    })
    .await;
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_review_that_panicked_runs_when_asked_for_again() {
    let rig = rig("review", "panicked-review", false, "off", true);

    rig.host
        .panic_on_update
        .store(true, std::sync::atomic::Ordering::SeqCst);
    rig.reviews
        .request_review(asked(&SCHOLARS_MATE, |_| {}))
        .await
        .expect("the request");
    wait_until(WAIT, "the failed pass", || {
        rig.recording.logged("a review step panicked").then_some(())
    })
    .await;
    rig.reviews
        .request_review(asked(&SCHOLARS_MATE, |_| {}))
        .await
        .expect("the second request");
    wait_until(WAIT, "the review asked for again", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_review_asked_again_as_it_stops_runs_again() {
    let rig = rig("stall-late", "ask-again", false, "off", true);
    rig.reviews
        .request_review(asked(&SCHOLARS_MATE, |_| {}))
        .await
        .expect("the request");
    let key = key_of(START, &SCHOLARS_MATE);
    quick_pass(&rig).await;
    let searches = |rig: &Rig| {
        received(&rig.log)
            .iter()
            .filter(|line| line.starts_with("go "))
            .count()
    };
    let before = searches(&rig);
    rig.reviews.cancel_review(&key);
    rig.reviews
        .request_review(asked(&SCHOLARS_MATE, |_| {}))
        .await
        .expect("the request again");
    wait_until(WAIT, "the review to run again", || {
        (searches(&rig) > before).then_some(())
    })
    .await;
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_save_admitted_after_its_account_is_discarded_writes_nothing() {
    let rig = rig("review", "discard-admitted", false, "off", true);
    rig.store.add_account("tester");

    let (release_settings, held_settings) = tokio::sync::oneshot::channel();
    *rig.host.hold_settings.lock().expect("hold") = Some(held_settings);
    let asking = asked(&SCHOLARS_MATE, |fields| {
        fields.account = Some("tester".into());
    });
    rig.reviews
        .request_review(asking)
        .await
        .expect("the request");
    wait_until(WAIT, "the review to read its settings", || {
        (rig.host
            .settings_reads
            .load(std::sync::atomic::Ordering::SeqCst)
            > 0)
        .then_some(())
    })
    .await;

    let held = rig
        .store
        .database
        .hold_execution()
        .await
        .expect("hold the store");
    release_settings.send(()).expect("release the settings");
    wait_until(WAIT, "the first position's save", || {
        (rig.host.last_status()?.current?.done == 1).then_some(())
    })
    .await;
    rig.reviews.discard_account_reviews(&["tester".to_string()]);
    drop(held);
    wait_until(WAIT, "the discarded review to end", || {
        (rig.host.last_status()?.current.is_none()).then_some(())
    })
    .await;
    assert!(updates_of(&rig).is_empty(), "nothing reached a window");
    assert!(rig.store.review(&key_of(START, &SCHOLARS_MATE)).is_none());
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_quick_pass_shows_first_then_the_deep_pass_completes_and_finds_the_blunder() {
    let rig = rig("review", "scholar", false, "off", true);
    assert!(
        rig.reviews
            .request_review(asked(&SCHOLARS_MATE, |_| {}))
            .await
            .expect("the request")
            .is_none()
    );
    let quick = quick_pass(&rig).await;
    let (last, scored) = quick.evals.split_last().expect("positions");
    assert!(scored.iter().flatten().all(|eval| eval.depth == Some(10.0)));
    assert!(last.is_some());
    let full = wait_until(WAIT, "the deep pass", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    let (last, scored) = full.evals.split_last().expect("positions");
    assert!(scored.iter().flatten().all(|eval| eval.depth == Some(18.0)));

    assert_eq!(
        last,
        &Some(ReviewEval {
            mate: Some(0.0),
            ..ReviewEval::default()
        })
    );
    let analysis =
        serde_json::to_value(kchess_domain::review::analyse(&full).expect("an analysis"))
            .expect("json");
    assert_eq!(analysis["black"]["blunder"], json!(1), "Nf6 is the blunder");
    assert_eq!(
        full.evals[5]
            .as_ref()
            .and_then(|eval| eval.best.clone())
            .as_deref(),
        Some("d8e7")
    );
    rig.reviews.stop_reviews().await;
}

fn an_eighty_position_game_ending_in_mate() -> Vec<&'static str> {
    let mut game = ["g1f3", "g8f6", "f3g1", "f6g8"].repeat(18);
    game.extend(SCHOLARS_MATE);
    game
}

fn searches(rig: &Rig) -> usize {
    received(&rig.log)
        .iter()
        .filter(|line| line.starts_with("go "))
        .count()
}

async fn review_ended(rig: &Rig) {
    wait_until(WAIT, "the review to end", || {
        let statuses = rig.host.statuses.lock().expect("statuses");
        let ran = statuses.iter().any(|status| status.current.is_some());
        let idle = statuses.last()?.current.is_none();
        (ran && idle).then_some(())
    })
    .await;
}

fn forget_what_windows_were_told(rig: &Rig) {
    rig.host.updates.lock().expect("updates").clear();
    rig.host.statuses.lock().expect("statuses").clear();
}

#[tokio::test]
async fn a_finished_review_asked_for_again_is_sent_only_as_it_starts_and_ends() {
    let rig = rig("review", "finished-again", false, "off", true);
    let game = an_eighty_position_game_ending_in_mate();
    rig.reviews
        .request_review(asked(&game, |_| {}))
        .await
        .expect("the request");
    review_ended(&rig).await;
    let finished = rig.host.complete_updates().pop().expect("the review");
    assert_eq!(finished.evals.len(), 80);
    let searched = searches(&rig);
    forget_what_windows_were_told(&rig);

    rig.reviews
        .request_review(asked(&game, |_| {}))
        .await
        .expect("the request");
    review_ended(&rig).await;
    let again = updates_of(&rig);
    assert_eq!(searches(&rig), searched, "nothing was left to search");
    assert!(
        again
            .iter()
            .all(|review| review.complete && review.evals == finished.evals)
    );
    assert_eq!(again.len(), 2, "one update as it starts and one as it ends");
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_resumed_review_sends_its_stored_scores_before_it_finds_a_new_one() {
    let rig = rig("stall", "resumed", false, "off", true);
    let key = key_of(START, &SCHOLARS_MATE);
    rig.reviews
        .request_review(asked(&SCHOLARS_MATE, |_| {}))
        .await
        .expect("the request");
    wait_until(WAIT, "the quick pass", || {
        updates_of(&rig)
            .into_iter()
            .find(|review| review.evals.iter().all(Option::is_some))
    })
    .await;
    rig.reviews.cancel_review(&key);
    review_ended(&rig).await;
    let searched = searches(&rig);
    forget_what_windows_were_told(&rig);

    rig.reviews
        .request_review(asked(&SCHOLARS_MATE, |_| {}))
        .await
        .expect("the request");
    wait_until(WAIT, "the resumed review to search", || {
        (searches(&rig) > searched).then_some(())
    })
    .await;
    let resumed = updates_of(&rig)
        .into_iter()
        .next()
        .expect("the stored scores reach the windows before the search");
    assert!(!resumed.complete);
    assert!(resumed.evals.iter().all(Option::is_some));
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn the_tablebases_judge_a_reviews_endgame() {
    const WON: &str = "8/8/8/8/8/8/1k6/R3K3 w - - 0 1";
    let rig = rig("review", "tablebase", false, "off", true);
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../kchess-core-store/src/tablebase/fixtures");
    let folder = tempfile::tempdir().expect("a folder");
    for name in ["KRvK.rtbw", "KRvK.rtbz"] {
        std::fs::copy(fixtures.join(name), folder.path().join(name)).expect("a table");
    }
    rig.reviews
        .use_tablebases(kchess_core_store::tablebase::Tablebases::new(
            rig.recording.clone(),
            Arc::new(kchess_core_store::usage::Unmetered),
            folder.path().to_path_buf(),
            "http://127.0.0.1:9/unused".to_string(),
            Vec::new(),
        ));
    let slip = ["a1a2", "b2a2"];
    rig.reviews
        .request_review(asked(&slip, |fields| fields.fen = WON.to_string()))
        .await
        .expect("the request");
    let full = wait_until(WAIT, "the review", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    let won = full.evals[0].clone().expect("the start's score");
    assert_eq!((won.cp, won.tablebase), (Some(1000.0), true));
    let best = won.best.expect("the tables' move");
    assert!(best.starts_with("a1") && best != "a1a2", "{best}");
    let drawn = full.evals[1].clone().expect("the score after Ra2+");
    assert_eq!((drawn.cp, drawn.tablebase), (Some(0.0), true));
    let analysis =
        serde_json::to_value(kchess_domain::review::analyse(&full).expect("an analysis"))
            .expect("json");
    assert_eq!(analysis["white"]["blunder"], json!(1), "Ra2+ draws the win");
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn cancelling_keeps_the_finished_quick_pass_and_is_not_complete() {
    let rig = rig("stall", "cancel", false, "off", true);
    rig.reviews
        .request_review(asked(&SCHOLARS_MATE, |_| {}))
        .await
        .expect("the request");
    let key = key_of(START, &SCHOLARS_MATE);
    quick_pass(&rig).await;
    rig.reviews.cancel_review(&key);
    wait_until(WAIT, "the cancelled review to end", || {
        (rig.host.last_status()?.current.is_none()).then_some(())
    })
    .await;

    assert_eq!(
        rig.host.last_status().and_then(|status| status.cancelled),
        Some(key.clone())
    );
    let stored = rig.store.review(&key).expect("the partial review is kept");
    assert!(!stored.complete, "an interrupted review is never complete");
    assert!(stored.evals.iter().all(Option::is_some));

    let (_, scored) = stored.evals.split_last().expect("positions");
    assert!(scored.iter().flatten().all(|eval| eval.depth == Some(10.0)));
    assert!(received(&rig.log).iter().any(|line| line == "stop"));
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_review_left_without_scores_is_said_failed() {
    let rig = rig("scoreless", "scoreless", false, "off", true);
    rig.reviews
        .request_review(asked(&["e2e4", "e7e5"], |_| {}))
        .await
        .expect("the request");
    let failed = wait_until(WAIT, "the failed review", || rig.host.last_status()?.failed).await;
    assert_eq!(failed.key, key_of(START, &["e2e4", "e7e5"]));
    assert!(
        rig.host.complete_updates().is_empty(),
        "nothing complete without scores"
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn cancel_during_storage_admission_does_not_enqueue_later() {
    const LIMIT: Duration = Duration::from_secs(5);
    let store = ReviewDb::new();

    store.database.read(|_| Ok(())).expect("open the store");
    let recording = support::host();
    let context = support::context(
        &recording,
        support::scheduler(4, false),
        "review",
        &support::log_path("audit-cancel"),
    );
    let reviews = Reviews::new(context, store.database.clone());
    let key = key_of(START, &["e2e4"]);

    let held = store
        .database
        .hold_execution()
        .await
        .expect("hold the store");
    let pending = reviews.request_review(asked(&["e2e4"], |_| {}));
    tokio::pin!(pending);
    assert!(
        futures_util::poll!(&mut pending).is_pending(),
        "the request waits for the store"
    );
    reviews.cancel_review(&key);
    drop(held);
    tokio::time::timeout(LIMIT, &mut pending)
        .await
        .expect("the cancelled request returns after storage")
        .unwrap();
    let waiting = reviews.review_status().waiting;

    tokio::time::timeout(LIMIT, reviews.request_review(asked(&["e2e4"], |_| {})))
        .await
        .expect("a later request completes")
        .unwrap();
    assert_eq!(
        reviews.review_status().waiting,
        1,
        "a new request may queue"
    );
    reviews.stop_reviews().await;
    assert_eq!(
        waiting, 0,
        "cancelled request must not be enqueued after storage returns"
    );
}

const LICHESS: kchess_contracts::types::ReviewSource =
    kchess_contracts::types::ReviewSource::Lichess;

fn of_a_lichess_game(list: &[&str]) -> ReviewRequest {
    asked(list, |asking| {
        asking.game_id = Some("Game0001".into());
        asking.account = Some("tester".into());
    })
}

fn hold_lookups(rig: &Rig) {
    rig.store.add_account("tester");
    rig.host.lookups_held.send_replace(true);
}

fn answer_lookups(rig: &Rig, analysed: &[&str]) {
    if !analysed.is_empty() {
        let review = StoredReview {
            game_id: Some("Game0001".into()),
            ..stored(analysed, LICHESS)
        };
        rig.host.on_lichess.lock().expect("reviews").push(review);
    }
    rig.host.lookups_held.send_replace(false);
}

fn lookups(rig: &Rig) -> usize {
    rig.host.fetched.lock().expect("fetched").len()
}

async fn asked_lichess(rig: &Rig) {
    wait_until(WAIT, "the lookup", || (lookups(rig) == 1).then_some(())).await;
}

#[tokio::test]
async fn a_review_is_finished_by_the_engine_while_lichess_has_not_answered() {
    let rig = rig("review", "unanswered", false, "off", true);
    hold_lookups(&rig);
    rig.reviews
        .request_review(of_a_lichess_game(&SCHOLARS_MATE))
        .await
        .expect("the request");
    let full = wait_until(WAIT, "the complete review", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    assert_eq!(full.source, kchess_contracts::types::ReviewSource::Local);
    assert_eq!(lookups(&rig), 1);
    queue_at_rest(&rig).await;
    answer_lookups(&rig, &SCHOLARS_MATE);
    wait_until(WAIT, "Lichess's analysis to take over", || {
        (updates_of(&rig).pop()?.source == LICHESS).then_some(())
    })
    .await;
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn lichess_s_analysis_replaces_the_engine_s_work_and_stops_it() {
    let rig = rig("stall", "answered", false, "off", true);
    let jobs = Jobs::default();
    rig.reviews.use_jobs(jobs.clone());
    hold_lookups(&rig);
    rig.reviews
        .request_review(of_a_lichess_game(&SCHOLARS_MATE))
        .await
        .expect("the request");
    let deep = || {
        received(&rig.log)
            .iter()
            .filter(|line| line.starts_with("go depth 18"))
            .count()
    };
    wait_until(WAIT, "the deep pass", || (deep() == 1).then_some(())).await;
    answer_lookups(&rig, &SCHOLARS_MATE);
    review_job(&jobs, JobPhase::Finished).await;
    queue_at_rest(&rig).await;
    let last = updates_of(&rig).pop().expect("an update");
    assert_eq!((last.source, last.complete), (LICHESS, true));
    let kept = rig.store.review(&key_of(START, &SCHOLARS_MATE));
    assert_eq!(kept.expect("the review").source, LICHESS);
    assert_eq!(deep(), 1, "the engine was given nothing more");
    assert!(received(&rig.log).iter().any(|line| line == "stop"));
    assert!(!rig.recording.logged("Engine stopped"), "the engine stays");
    let status = rig.reviews.review_status();
    assert_eq!((status.failed, status.cancelled), (None, None));

    rig.reviews
        .request_review(asked(&["d2d4", "d7d5"], |_| {}))
        .await
        .expect("the next request");
    wait_until(WAIT, "the next game's search", || {
        (deep() == 2).then_some(())
    })
    .await;
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn an_engine_that_cannot_start_leaves_the_review_to_lichess() {
    for analysed in [true, false] {
        let rig = rig("review", "no-engine-lichess", false, "off", true);
        rig.host.settings.lock().expect("settings").engine_path = "/no/such/engine".into();
        hold_lookups(&rig);
        rig.reviews
            .request_review(of_a_lichess_game(&SCHOLARS_MATE))
            .await
            .expect("the request");
        asked_lichess(&rig).await;
        let moves: &[&str] = if analysed { &SCHOLARS_MATE } else { &[] };
        answer_lookups(&rig, moves);
        queue_at_rest(&rig).await;
        wait_until(WAIT, "the end of the review", || {
            let failed = rig.reviews.review_status().failed.is_some();
            let complete = !rig.host.complete_updates().is_empty();
            assert!(!(failed && analysed), "no failure when Lichess answered");
            (if analysed { complete } else { failed }).then_some(())
        })
        .await;
        rig.reviews.stop_reviews().await;
    }
}

#[tokio::test]
async fn a_finished_review_waiting_on_lichess_gives_way_to_the_next_request() {
    let rig = rig("review", "finished-waits", false, "off", true);
    rig.store.add_account("tester");
    rig.reviews
        .request_review(of_a_lichess_game(&SCHOLARS_MATE))
        .await
        .expect("the request");
    review_ended(&rig).await;
    forget_what_windows_were_told(&rig);

    rig.host.lookups_held.send_replace(true);
    rig.reviews
        .request_review(of_a_lichess_game(&SCHOLARS_MATE))
        .await
        .expect("the request again");
    wait_until(WAIT, "the second lookup", || {
        (lookups(&rig) == 2).then_some(())
    })
    .await;
    rig.reviews
        .request_review(asked(&["d2d4", "d7d5"], |_| {}))
        .await
        .expect("another game");
    let next = key_of(START, &["d2d4", "d7d5"]);
    wait_until(WAIT, "the other game's review", || {
        let complete = rig.host.complete_updates();
        complete
            .iter()
            .any(|review| review.key == next)
            .then_some(())
    })
    .await;

    rig.reviews
        .request_review(of_a_lichess_game(&SCHOLARS_MATE))
        .await
        .expect("the request once more");
    wait_until(WAIT, "the third lookup", || {
        (lookups(&rig) == 3).then_some(())
    })
    .await;
    answer_lookups(&rig, &SCHOLARS_MATE);
    wait_until(WAIT, "Lichess's analysis", || {
        (updates_of(&rig).pop()?.source == LICHESS).then_some(())
    })
    .await;
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn an_older_request_is_scored_while_lichess_keeps_a_finished_review_waiting() {
    let rig = rig("review", "older-waits", false, "off", true);
    hold_lookups(&rig);
    rig.reviews
        .request_review(asked(&["d2d4", "d7d5"], |_| {}))
        .await
        .expect("the older request");
    rig.reviews
        .request_review(of_a_lichess_game(&SCHOLARS_MATE))
        .await
        .expect("the newer request");
    let older = key_of(START, &["d2d4", "d7d5"]);
    wait_until(WAIT, "the older game's review", || {
        let complete = rig.host.complete_updates();
        let mut keys = complete.iter().map(|review| &review.key);
        keys.any(|key| *key == older).then_some(())
    })
    .await;
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_new_engine_does_not_cancel_a_review_the_last_one_finished() {
    let rig = rig("review", "finished-restart", false, "off", true);
    hold_lookups(&rig);
    rig.reviews
        .request_review(of_a_lichess_game(&SCHOLARS_MATE))
        .await
        .expect("the request");
    wait_until(WAIT, "the complete review", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    queue_at_rest(&rig).await;
    rig.reviews.restart_review_engine();
    assert_eq!(rig.reviews.review_status().cancelled, None);
    answer_lookups(&rig, &SCHOLARS_MATE);
    wait_until(WAIT, "Lichess's analysis to take over", || {
        (updates_of(&rig).pop()?.source == LICHESS).then_some(())
    })
    .await;
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_review_waiting_on_lichess_alone_ends_when_cancelled() {
    let rig = rig("review", "cancel-waiting", false, "off", true);
    rig.host.settings.lock().expect("settings").engine_path = "/no/such/engine".into();
    let jobs = Jobs::default();
    rig.reviews.use_jobs(jobs.clone());
    hold_lookups(&rig);
    rig.reviews
        .request_review(of_a_lichess_game(&SCHOLARS_MATE))
        .await
        .expect("the request");
    asked_lichess(&rig).await;
    rig.reviews.cancel_review(&key_of(START, &SCHOLARS_MATE));
    review_job(&jobs, JobPhase::Cancelled).await;
    assert!(rig.reviews.review_status().failed.is_none());
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_game_asked_for_is_reviewed_while_automatic_ones_wait_on_lichess() {
    let rig = rig("review", "lookup-behind", false, "all", true);
    hold_lookups(&rig);
    synced(&rig, "Game0001", "blitz", "c4 c5");
    rig.reviews.reviews_changed();
    asked_lichess(&rig).await;
    let asked_for = ["d2d4", "d7d5"];
    for list in [&asked_for[..], &SCHOLARS_MATE[..]] {
        rig.reviews
            .request_review(asked(list, |_| {}))
            .await
            .expect("the request");
        wait_until(WAIT, "the review asked for", || {
            let complete = rig.host.complete_updates();
            complete
                .iter()
                .any(|review| review.key == key_of(START, list))
                .then_some(())
        })
        .await;
    }
    assert_eq!(lookups(&rig), 1, "Lichess was not asked a second time");
    wait_until(WAIT, "the progress to go", || {
        (rig.host.last_status()?.current.is_none()).then_some(())
    })
    .await;
    let automatic = key_of(START, &["c2c4", "c7c5"]);
    assert!(
        rig.store.review(&automatic).is_none(),
        "Lichess comes first"
    );

    answer_lookups(&rig, &["c2c4", "c7c5"]);
    wait_until(WAIT, "Lichess's analysis", || {
        let complete = rig.host.complete_updates();
        complete
            .iter()
            .any(|review| review.key == automatic && review.source == LICHESS)
            .then_some(())
    })
    .await;
    queue_at_rest(&rig).await;
    assert_eq!(lookups(&rig), 1);
    assert!(
        !received(&rig.log)
            .iter()
            .any(|line| line.ends_with("moves c2c4 c7c5")),
        "the engine did not review a game Lichess had analysed"
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn reviews_stop_while_a_lookup_is_unanswered() {
    let rig = rig("review", "stop-unanswered", false, "all", true);
    hold_lookups(&rig);
    synced(&rig, "Game0001", "blitz", "e4 e5");
    rig.reviews.reviews_changed();
    asked_lichess(&rig).await;
    tokio::time::timeout(WAIT, rig.reviews.stop_reviews())
        .await
        .expect("stopping waits for no network");
    rig.host.lookups_held.send_replace(false);
    assert!(rig.host.updates.lock().expect("updates").is_empty());
}

#[tokio::test]
async fn lichess_is_not_asked_about_games_it_cannot_have_analysed() {
    let rig = rig("review", "not-on-lichess", false, "off", true);
    rig.store
        .database
        .write(|ctx| kchess_core_store::store::chesscom::add_account(ctx.db, "Rival").map(drop))
        .expect("a Chess.com player");
    rig.store.add_account("tester");
    let atomic = asked(&["e2e4", "e7e5"], |asking| {
        asking.game_id = Some("Game0001".into());
        asking.account = Some("tester".into());
        asking.variant = Some(kchess_domain::variant::Variant::Atomic);
    });
    let elsewhere = asked(&["d2d4", "d7d5"], |asking| {
        asking.game_id = Some("cc-l42".into());
        asking.account = Some("Rival@chess.com".into());
    });
    for (done, request) in [atomic, elsewhere].into_iter().enumerate() {
        rig.reviews.request_review(request).await.expect("asked");
        wait_until(WAIT, "the review", || {
            (rig.host.complete_updates().len() > done).then_some(())
        })
        .await;
    }
    assert_eq!(lookups(&rig), 0);
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn an_automatic_lookup_outlives_the_review_of_its_only_game() {
    let rig = rig("review", "lookup-outlives", false, "all", true);
    hold_lookups(&rig);
    synced(&rig, "Game0001", "blitz", "e4 e5");
    rig.reviews.reviews_changed();
    asked_lichess(&rig).await;
    rig.reviews
        .request_review(asked(&["e2e4", "e7e5"], |asking| {
            asking.game_id = Some("Game0001".into());
        }))
        .await
        .expect("the request");
    wait_until(WAIT, "the review asked for", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    answer_lookups(&rig, &["e2e4", "e7e5"]);
    wait_until(WAIT, "Lichess's analysis", || {
        (updates_of(&rig).pop()?.source == LICHESS).then_some(())
    })
    .await;
    queue_at_rest(&rig).await;
    let settled = rig
        .host
        .settings_reads
        .load(std::sync::atomic::Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        rig.host
            .settings_reads
            .load(std::sync::atomic::Ordering::SeqCst),
        settled,
        "the queue rests"
    );
    assert_eq!(lookups(&rig), 1);
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_game_asked_for_shares_the_automatic_lookup_that_asks_about_it() {
    let rig = rig("stall", "shared-lookup", false, "all", true);
    hold_lookups(&rig);
    synced(&rig, "Game0001", "blitz", "e4 e5");
    rig.reviews.reviews_changed();
    asked_lichess(&rig).await;
    rig.reviews
        .request_review(of_a_lichess_game(&["e2e4", "e7e5"]))
        .await
        .expect("the request");
    wait_until(WAIT, "the engine's work", || {
        (searches(&rig) > 0).then_some(())
    })
    .await;
    answer_lookups(&rig, &["e2e4", "e7e5"]);
    wait_until(WAIT, "Lichess's analysis", || {
        (updates_of(&rig).pop()?.source == LICHESS).then_some(())
    })
    .await;
    queue_at_rest(&rig).await;
    assert_eq!(lookups(&rig), 1);
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_game_deleted_as_its_review_begins_is_not_looked_up() {
    let rig = rig("review", "deleted-as-it-begins", false, "off", true);
    let jobs = Jobs::default();
    rig.reviews.use_jobs(jobs.clone());
    rig.store.add_account("tester");
    rig.reviews
        .request_review(of_a_lichess_game(&["e2e4", "e7e5"]))
        .await
        .expect("the request");
    let held_before_the_queue_goes_on = rig
        .store
        .database
        .hold_execution()
        .await
        .expect("hold the store");
    let phase = || jobs.snapshot().value.first().map(|job| job.phase.clone());
    wait_until(WAIT, "the review to begin", || {
        (phase() == Some(JobPhase::Running)).then_some(())
    })
    .await;
    rig.reviews.discard_account_reviews(&["tester".to_string()]);
    drop(held_before_the_queue_goes_on);
    wait_until(WAIT, "the discarded review to end", || {
        phase()
            .is_none_or(|phase| phase.is_terminal())
            .then_some(())
    })
    .await;
    assert_eq!(lookups(&rig), 0);
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn lichess_s_answer_ends_a_review_whose_own_save_waits_for_the_store() {
    let rig = rig("review", "answer-while-saving", false, "off", true);
    rig.store.add_account("tester");
    answer_lookups(&rig, &SCHOLARS_MATE);
    rig.host.answers_held.send_replace(true);
    let (release_settings, held_settings) = tokio::sync::oneshot::channel();
    *rig.host.hold_settings.lock().expect("hold") = Some(held_settings);
    rig.reviews
        .request_review(of_a_lichess_game(&SCHOLARS_MATE))
        .await
        .expect("the request");
    let key = key_of(START, &SCHOLARS_MATE);
    wait_until(WAIT, "Lichess's analysis to be saved", || {
        (rig.store.review(&key)?.source == LICHESS).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    let held = rig
        .store
        .database
        .hold_execution()
        .await
        .expect("hold the store");
    release_settings.send(()).expect("release the settings");
    wait_until(WAIT, "the first position's save", || {
        (rig.host.last_status()?.current?.done == 1).then_some(())
    })
    .await;
    rig.host.answers_held.send_replace(false);
    tokio::time::sleep(Duration::from_millis(50)).await;
    drop(held);
    wait_until(WAIT, "the review to end", || {
        (rig.host.last_status()?.current.is_none()).then_some(())
    })
    .await;
    let last = updates_of(&rig).pop().expect("an update");
    assert_eq!((last.source, last.complete), (LICHESS, true));
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn an_automatic_review_asked_for_goes_ahead_of_older_requests() {
    let scheduler = scheduler(4, false);
    let rig = rig_on(Arc::clone(&scheduler), "stall", "promoted", "all", true);
    synced(&rig, "Game0001", "blitz", "e4 e5");
    rig.reviews.reviews_changed();
    wait_until(WAIT, "the automatic review", || {
        (searches(&rig) == 1).then_some(())
    })
    .await;
    for list in [["d2d4", "d7d5"], ["e2e4", "e7e5"]] {
        rig.reviews
            .request_review(asked(&list, |_| {}))
            .await
            .expect("the request");
    }
    let analysis = scheduler
        .acquire(
            kchess_core_engine::engine::scheduler::Priority::Analysis,
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect("the analysis board interrupts the review");
    forget_what_windows_were_told(&rig);
    drop(analysis);
    let first = wait_until(WAIT, "a requested review", || {
        let statuses = rig.host.statuses.lock().expect("statuses");
        statuses.iter().find_map(|status| status.current.clone())
    })
    .await;
    assert_eq!(first.key, key_of(START, &["e2e4", "e7e5"]));
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_new_engine_takes_a_game_the_last_one_scored_nothing_for_as_lichess_was_asked() {
    let rig = rig("scoreless", "scoreless-waits", false, "off", true);
    hold_lookups(&rig);
    let jobs = Jobs::default();
    rig.reviews.use_jobs(jobs.clone());
    rig.reviews
        .request_review(of_a_lichess_game(&["e2e4", "e7e5"]))
        .await
        .expect("the request");
    wait_until(WAIT, "the engine's passes to end", || {
        let statuses = rig.host.statuses.lock().expect("statuses");
        let ran = statuses.iter().any(|status| status.current.is_some());
        (ran && statuses.last()?.current.is_none()).then_some(())
    })
    .await;
    rig.reviews.restart_review_engine();
    rig.reviews.retry_skipped_reviews();
    review_job(&jobs, JobPhase::Cancelled).await;
    assert!(rig.reviews.review_status().failed.is_none());
    rig.reviews.stop_reviews().await;
}
