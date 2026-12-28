use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{JobId, ReviewSource};
use kchess_core_base::jobs::Jobs;
use kchess_core_base::time::now_ms;
use kchess_core_engine::engine::review::{
    Pause, ReviewHost, ReviewRequest, ReviewRequestFields, ReviewSettings, ReviewStatus,
    ReviewUpdate, Reviews, StoredReview,
};
use kchess_core_store::store::{chesscom, games};
use kchess_domain::variant::Variant;
use kchess_testkit::random::{self, Rng};
use tokio::sync::watch;

use crate::support;
use support::reviews::{GameRow, ReviewDb, settings};

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const LIMIT: Duration = Duration::from_secs(20);
const BEFORE_A_STALLED_SEARCH_TIMES_OUT: Duration = Duration::from_secs(9);
const MODES: [&str; 6] = ["review", "review", "stall", "scoreless", "silent", "mute"];

struct Game {
    id: Option<&'static str>,
    account: Option<&'static str>,
    variant: Option<Variant>,
    san: &'static str,
    uci: &'static [&'static str],
}

const fn of(
    id: &'static str,
    account: &'static str,
    san: &'static str,
    uci: &'static [&'static str],
) -> Game {
    Game {
        id: Some(id),
        account: Some(account),
        variant: None,
        san,
        uci,
    }
}

const GAMES: [Game; 9] = [
    of("Game0001", "tester", "e4 e5", &["e2e4", "e7e5"]),
    of("Game0002", "tester", "d4 d5 c4", &["d2d4", "d7d5", "c2c4"]),
    of("Game0003", "tester", "c4", &["c2c4"]),
    of("Game0004", "other", "Nf3 d5", &["g1f3", "d7d5"]),
    of("Game0005", "other", "e4 c5 Nf3", &["e2e4", "c7c5", "g1f3"]),
    of("cc-l42", "Rival@chess.com", "e4 e6", &["e2e4", "e7e6"]),
    Game {
        id: Some("Game0006"),
        account: Some("tester"),
        variant: Some(Variant::Atomic),
        san: "Nf3 Nf6",
        uci: &["g1f3", "g8f6"],
    },
    Game {
        id: None,
        account: None,
        variant: None,
        san: "f4 e5",
        uci: &["f2f4", "e7e5"],
    },
    Game {
        id: None,
        account: None,
        variant: None,
        san: "b3 e5 Bb2",
        uci: &["b2b3", "e7e5", "c1b2"],
    },
];

impl Game {
    fn key(&self) -> String {
        kchess_domain::records::review::review_key(START, self.uci, self.variant)
    }

    fn moves(&self) -> Vec<String> {
        self.uci.iter().map(|mv| (*mv).to_string()).collect()
    }

    fn request(&self) -> ReviewRequest {
        ReviewRequest::new(ReviewRequestFields {
            fen: START.to_string(),
            moves: self.moves(),
            game_id: self.id.map(str::to_string),
            account: self.account.map(str::to_string),
            variant: self.variant,
        })
        .expect("a review the core takes")
    }

    fn row(&self) -> Option<GameRow> {
        self.id.filter(|id| id.starts_with("Game"))?;
        Some(GameRow {
            id: self.id?.to_string(),
            account: self.account?.to_string(),
            moves: self.san.to_string(),
            pgn: None,
            perf: self.variant.map_or("blitz", |_| "atomic").to_string(),
            created_at: now_ms(),
        })
    }

    fn analysed_on_lichess(&self) -> StoredReview {
        let score = kchess_core_engine::engine::review::ReviewEval {
            cp: Some(20.0),
            ..Default::default()
        };
        StoredReview {
            key: self.key(),
            fen: START.into(),
            moves: self.moves(),
            source: ReviewSource::Lichess,
            engine: None,
            evals: vec![Some(score); self.uci.len() + 1],
            depth: 0,
            complete: true,
            updated_at: 1,
            game_id: self.id.map(str::to_string),
            judgments: None,
            accuracy: None,
            variant: None,
            rest: kchess_domain::records::review::Unread::default(),
        }
    }
}

#[derive(Default)]
struct Seen {
    asking: HashSet<String>,
    lookups: u64,
    epochs: HashMap<String, u64>,
    on_lichess: Vec<StoredReview>,
    saved_from_lichess: HashSet<String>,
    shown_from_lichess: HashSet<String>,
    being_deleted: Option<&'static str>,
    asked_between_discard_and_purge: HashSet<String>,
    deleted: HashSet<String>,
    purged: HashSet<String>,
    updates: Vec<String>,
    asked_reviews_ran: Vec<String>,
    wrong: Vec<String>,
}

struct World {
    seed: u64,
    store: Arc<ReviewDb>,
    settings: Mutex<ReviewSettings>,
    busy: Mutex<Option<Pause>>,
    lichess_gives_up: watch::Sender<bool>,
    seen: Mutex<Seen>,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Asking {
    world: Arc<World>,
    ids: Vec<String>,
}

impl Drop for Asking {
    fn drop(&mut self) {
        let mut seen = lock(&self.world.seen);
        for id in &self.ids {
            seen.asking.remove(id);
        }
    }
}

fn failed(said: &'static str) -> CoreError {
    CoreError::new(kchess_contracts::said::Said::data(said))
}

struct Host(Arc<World>);

impl Host {
    fn epoch(&self, account: &str, ids: &[String]) -> u64 {
        let mut seen = lock(&self.0.seen);
        if seen.being_deleted == Some(account) {
            seen.asked_between_discard_and_purge
                .extend(ids.iter().cloned());
        }
        seen.epochs.get(account).copied().unwrap_or(0)
    }

    async fn reaches_the_network(&self) {
        for _ in 0..4 {
            tokio::task::yield_now().await;
        }
    }

    fn begin(&self, ids: &[String]) -> (Asking, Rng) {
        let mut seen = lock(&self.0.seen);
        for id in ids {
            if !seen.asking.insert(id.clone()) {
                seen.wrong
                    .push(format!("Lichess was asked twice at once about {id}"));
            }
            if !id.starts_with("Game") {
                seen.wrong.push(format!("Lichess was asked about {id}"));
            }
        }
        seen.lookups += 1;
        let asking = Asking {
            world: Arc::clone(&self.0),
            ids: ids.to_vec(),
        };
        (asking, Rng::new(self.0.seed ^ (seen.lookups << 32)))
    }

    async fn after(&self, wait: Duration) {
        let mut given_up = self.0.lichess_gives_up.subscribe();
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            _ = given_up.wait_for(|given_up| *given_up) => {}
        }
    }
}

impl ReviewHost for Host {
    fn settings(&self) -> BoxFuture<'_, Result<ReviewSettings>> {
        Box::pin(async move { Ok(lock(&self.0.settings).clone()) })
    }

    fn accounts(&self) -> BoxFuture<'_, Result<Vec<String>>> {
        Box::pin(async move {
            let accounts = ["tester", "other", "Rival@chess.com"];
            Ok(accounts.map(str::to_string).to_vec())
        })
    }

    fn busy(&self) -> Option<Pause> {
        *lock(&self.0.busy)
    }

    fn fetch_lichess(
        &self,
        account: &str,
        ids: &[String],
    ) -> BoxFuture<'_, Result<Vec<StoredReview>>> {
        let (account, ids) = (account.to_string(), ids.to_vec());
        Box::pin(async move {
            let epoch = self.epoch(&account, &ids);
            self.reaches_the_network().await;
            let (asking, mut rng) = self.begin(&ids);
            match rng.below(7) {
                0 => {}
                1 | 2 => {
                    self.after(Duration::from_millis(rng.below(400) as u64))
                        .await
                }
                3 => self.after(Duration::from_secs(rng.below(90) as u64)).await,
                4 => {
                    self.after(Duration::MAX / 4).await;
                    return Err(failed("no answer"));
                }
                5 => {
                    self.after(Duration::from_secs(60)).await;
                    return Err(failed("too many requests"));
                }
                _ => return Err(failed("offline")),
            }
            let found = {
                let mut seen = lock(&self.0.seen);
                if seen.epochs.get(&account).copied().unwrap_or(0) != epoch {
                    return Err(failed("the account is gone"));
                }
                let found: Vec<StoredReview> = seen
                    .on_lichess
                    .iter()
                    .filter(|review| review.game_id.as_ref().is_some_and(|id| ids.contains(id)))
                    .cloned()
                    .collect();
                for review in &found {
                    self.0.store.put(review.clone());
                    seen.saved_from_lichess.insert(review.key.clone());
                }
                found
            };
            self.0.store.mark_checked(ids).await?;
            drop(asking);
            Ok(found)
        })
    }

    fn update(&self, update: ReviewUpdate) {
        let review = update.review;
        let mut seen = lock(&self.0.seen);
        if review.source == ReviewSource::Lichess {
            seen.shown_from_lichess.insert(review.key.clone());
        } else if seen.shown_from_lichess.contains(&review.key) {
            let key = &review.key;
            let wrong = format!("a local review replaced Lichess's in the windows: {key}");
            seen.wrong.push(wrong);
        }
        if seen.deleted.contains(&review.key) {
            let wrong = format!("a deleted game's review was shown: {}", review.key);
            seen.wrong.push(wrong);
        }
        seen.updates.push(review.key);
    }

    fn status(&self, status: ReviewStatus) {
        if let Some(current) = status.current.filter(|current| !current.background) {
            let mut seen = lock(&self.0.seen);
            if seen.asked_reviews_ran.last() != Some(&current.key) {
                seen.asked_reviews_ran.push(current.key);
            }
        }
    }
}

struct Run {
    world: Arc<World>,
    reviews: Reviews,
    jobs: Jobs,
    recording: Arc<support::Recording>,
    mode: Arc<Mutex<&'static str>>,
    synced: HashSet<usize>,
    quiet: HashMap<String, usize>,
    job_of: HashMap<String, JobId>,
    trace: Vec<String>,
}

async fn real(millis: u64) {
    tokio::task::spawn_blocking(move || std::thread::sleep(Duration::from_millis(millis)))
        .await
        .expect("a pause");
}

impl Run {
    fn new(seed: u64, rng: &mut Rng) -> Run {
        let store = ReviewDb::new();
        for account in ["tester", "other"] {
            store.add_account(account);
        }
        store
            .database
            .write(|ctx| chesscom::add_account(ctx.db, "Rival").map(drop))
            .expect("a Chess.com player");
        let world = Arc::new(World {
            seed,
            store: Arc::clone(&store),
            settings: Mutex::new(settings("all", true)),
            busy: Mutex::new(None),
            lichess_gives_up: watch::channel(false).0,
            seen: Mutex::default(),
        });
        let analysed = GAMES[..5].iter().filter(|_| rng.chance(50));
        lock(&world.seen).on_lichess = analysed.map(Game::analysed_on_lichess).collect();
        let mode = Arc::new(Mutex::new("review"));
        let recording = support::host();
        let mut ctx = support::context(
            &recording,
            support::scheduler(2, false),
            "review",
            &support::log_path("random"),
        );
        let mut locations = support::locations();
        locations.variant = support::fake_path().into();
        ctx.locations = Arc::new(locations);
        let playing = Arc::clone(&mode);
        ctx.command = Arc::new(move |_| support::fake(*lock(&playing), None));
        let reviews = Reviews::new(ctx, store.database.clone());
        let jobs = Jobs::default();
        reviews.use_jobs(jobs.clone());
        reviews.setup_reviews(Arc::new(Host(Arc::clone(&world))));
        Run {
            world,
            reviews,
            jobs,
            recording,
            mode,
            synced: HashSet::new(),
            quiet: HashMap::new(),
            job_of: HashMap::new(),
            trace: Vec::new(),
        }
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        lock(&self.world.seen)
    }

    fn told(&self) -> String {
        let seen = self.seen();
        format!(
            "{:#?}\nnow {:?}\njobs {:?}\nLichess is being asked about {:?}\nengine {}\n{:#?}",
            self.trace,
            self.reviews.review_status(),
            self.unfinished(),
            seen.asking,
            *lock(&self.mode),
            self.recording.logs(),
        )
    }

    fn unfinished(&self) -> Vec<kchess_contracts::types::Job> {
        let mut jobs = self.jobs.snapshot().value;
        jobs.retain(|job| !job.phase.is_terminal());
        jobs
    }

    async fn passes(&self, what: &str, step: Duration, mut done: impl FnMut() -> bool) {
        let since = Instant::now();
        while !done() {
            assert!(since.elapsed() < LIMIT, "{what}\n{}", self.told());
            tokio::time::advance(step).await;
            real(1).await;
        }
    }

    async fn gently(&self, what: &str, mut done: impl FnMut() -> bool) {
        let since = Instant::now();
        while !done() {
            assert!(since.elapsed() < LIMIT, "{what}\n{}", self.told());
            let running = !self.unfinished().is_empty();
            let step = if running { 5 } else { 100 };
            tokio::time::advance(Duration::from_millis(step)).await;
            real(1).await;
        }
    }

    fn complete(&self, key: &str) -> bool {
        let review = self.world.store.review(key);
        review.is_some_and(|review| review.complete)
    }

    fn sync(&mut self, index: usize) {
        if let Some(row) = GAMES[index].row() {
            self.trace.push(format!("sync {}", row.id));
            self.wanted_again(index);
            self.world.store.add_game(row);
            self.synced.insert(index);
            self.reviews.reviews_changed();
        }
    }

    fn wanted_again(&self, index: usize) {
        let key = GAMES[index].key();
        let mut seen = self.seen();
        seen.deleted.remove(&key);
        seen.purged.remove(&key);
    }

    async fn ask(&mut self, index: usize) -> bool {
        let game = &GAMES[index];
        self.trace.push(format!("ask {}", game.san));
        self.quiet.remove(&game.key());
        self.wanted_again(index);
        let listed: Vec<JobId> = self.unfinished().iter().map(|job| job.id).collect();
        let ahead = self.reviews.request_review(game.request()).await;
        let listed_last = self
            .unfinished()
            .iter()
            .map(|job| job.id)
            .max_by_key(|id| id.0);
        if let Some(new) = listed_last.filter(|id| !listed.contains(id)) {
            self.job_of.insert(game.key(), new);
        }
        let stored = ahead.expect("the request");
        !stored.is_some_and(|review| review.complete)
    }

    async fn cancel(&mut self, index: usize) {
        let (game, key) = (&GAMES[index], GAMES[index].key());
        self.trace.push(format!("cancel {}", game.san));
        self.reviews.cancel_review(&key);
        if game.id.is_none() {
            let running = || {
                let job = self.job_of.get(&key);
                job.is_some_and(|id| self.unfinished().iter().any(|job| job.id == *id))
            };
            let engine_opens = !matches!(*lock(&self.mode), "silent" | "mute");
            let cancelled = tokio::time::Instant::now();
            self.passes(
                "the cancelled review ends",
                Duration::from_millis(100),
                || !running(),
            )
            .await;
            assert!(
                !engine_opens || cancelled.elapsed() < BEFORE_A_STALLED_SEARCH_TIMES_OUT,
                "the cancelled review went on\n{}",
                self.told()
            );
            real(3).await;
            let shown = self.shown(&key);
            self.quiet.insert(key, shown);
        }
    }

    fn shown(&self, key: &str) -> usize {
        let seen = self.seen();
        seen.updates.iter().filter(|shown| *shown == key).count()
    }

    async fn delete(&mut self, account: &'static str) {
        self.trace.push(format!("delete {account}"));
        {
            let mut seen = self.seen();
            *seen.epochs.entry(account.to_string()).or_default() += 1;
            seen.being_deleted = Some(account);
        }
        self.reviews.discard_account_reviews(&[account.to_string()]);
        self.world
            .store
            .database
            .write_async(move |ctx| games::clear_account_data(ctx.db, account).map(drop))
            .await
            .expect("the account's games are deleted");
        let mut seen = lock(&self.world.seen);
        seen.being_deleted = None;
        let asked_too_late = std::mem::take(&mut seen.asked_between_discard_and_purge);
        for (index, game) in GAMES.iter().enumerate() {
            if game.account != Some(account) {
                continue;
            }
            let key = game.key();
            let was_synced = self.synced.remove(&index);
            if game.id.is_some_and(|id| asked_too_late.contains(id)) {
                seen.saved_from_lichess.remove(&key);
                continue;
            }
            if was_synced {
                seen.saved_from_lichess.remove(&key);
                seen.shown_from_lichess.remove(&key);
                seen.purged.insert(key.clone());
            }
            seen.deleted.insert(key);
        }
    }

    fn change_engine(&mut self, mode: &'static str, path: String) {
        self.trace.push(format!("engine {mode} at {path}"));
        *lock(&self.mode) = mode;
        lock(&self.world.settings).engine_path = path;
        self.reviews.restart_review_engine();
        self.reviews.retry_skipped_reviews();
        self.reviews.reviews_changed();
    }

    fn engine_works(&self) -> bool {
        let present = lock(&self.world.settings).engine_path == support::fake_path();
        present && matches!(*lock(&self.mode), "review" | "stall")
    }

    async fn live_game(&mut self, rng: &mut Rng) {
        self.trace.push("live game".into());
        *lock(&self.world.busy) = Some(Pause::Online);
        self.reviews.restart_review_engine();
        self.passes(
            "reviews pause for a live game",
            Duration::from_millis(100),
            || {
                self.unfinished()
                    .iter()
                    .all(|job| job.phase == kchess_contracts::types::JobPhase::Queued)
                    && self.reviews.review_status().current.is_none()
            },
        )
        .await;
        let mut waiting: Vec<(usize, bool)> = Vec::new();
        for _ in 0..rng.below(4) {
            let index = rng.below(GAMES.len());
            waiting.retain(|(other, _)| *other != index);
            if rng.chance(25) {
                self.reviews.cancel_review(&GAMES[index].key());
                self.trace.push(format!("cancel {}", GAMES[index].san));
            } else {
                let to_do = self.ask(index).await;
                waiting.push((index, to_do));
            }
        }
        let ran = self.seen().asked_reviews_ran.len();
        self.seen().asked_reviews_ran.push(String::new());
        self.trace.push("live game over".into());
        *lock(&self.world.busy) = None;
        self.reviews.reviews_changed();
        if let Some((newest, true)) = waiting.last()
            && self.engine_works()
        {
            let newest = GAMES[*newest].key();
            let ran_since = || self.seen().asked_reviews_ran[ran + 1..].to_vec();
            self.gently("the newest waiting review runs", || {
                ran_since().contains(&newest) || self.complete(&newest)
            })
            .await;
            let ahead = ran_since();
            let ahead: Vec<_> = ahead.iter().take_while(|key| **key != newest).collect();
            let joined_an_automatic_review = ahead.len() == 1
                && self
                    .synced
                    .iter()
                    .any(|index| GAMES[*index].key() == *ahead[0]);
            assert!(
                ahead.is_empty() || joined_an_automatic_review || self.complete(&newest),
                "the newest request runs first: {ahead:?} ran\n{}",
                self.told()
            );
        }
    }

    fn only_waits_for_lichess(&self, index: usize) -> bool {
        let running = |job: &kchess_contracts::types::Job| {
            job.phase == kchess_contracts::types::JobPhase::Running
        };
        let seen = self.seen();
        self.reviews.review_status().current.is_none()
            && self.unfinished().iter().any(running)
            && GAMES[index].id.is_some_and(|id| seen.asking.contains(id))
    }

    async fn asked_runs_soon(&self, index: usize, ran_before: usize) {
        let key = GAMES[index].key();
        self.passes(
            "the newest request runs whatever else waits",
            Duration::from_millis(500),
            || {
                let status = self.reviews.review_status();
                self.seen().asked_reviews_ran[ran_before..].contains(&key)
                    || status.current.is_some_and(|current| current.key == key)
                    || status.failed.is_some_and(|failed| failed.key == key)
                    || self.only_waits_for_lichess(index)
                    || self.complete(&key)
            },
        )
        .await;
    }

    async fn step(&mut self, rng: &mut Rng) {
        match rng.below(20) {
            0..=6 => {
                let index = rng.below(GAMES.len());
                let ran_before = self.seen().asked_reviews_ran.len();
                self.ask(index).await;
                if rng.chance(40) && self.engine_works() {
                    self.asked_runs_soon(index, ran_before).await;
                }
            }
            7..=9 => self.cancel(rng.below(GAMES.len())).await,
            10..=12 => self.sync(rng.below(GAMES.len())),
            13 => self.delete(["tester", "other"][rng.below(2)]).await,
            14 | 15 => self.live_game(rng).await,
            16 => {
                let auto = ["off", "recent", "all"][rng.below(3)];
                self.trace.push(format!("automatic reviews {auto}"));
                lock(&self.world.settings).review_auto = settings(auto, true).review_auto;
                self.reviews.reviews_changed();
            }
            _ => {
                let present = rng.chance(85);
                let path = if present {
                    support::fake_path()
                } else {
                    "/no/such/engine".into()
                };
                self.change_engine(MODES[rng.below(MODES.len())], path);
            }
        }
        match rng.below(5) {
            0 => {}
            1 => tokio::task::yield_now().await,
            2 => real(rng.below(4) as u64).await,
            3 => tokio::time::advance(Duration::from_millis(rng.below(1_000) as u64)).await,
            _ => tokio::time::advance(Duration::from_secs(rng.below(400) as u64)).await,
        }
    }

    fn check(&self) {
        for (key, shown) in &self.quiet {
            let known_scores_then_what_was_done = 2;
            assert!(
                self.shown(key) <= shown + known_scores_then_what_was_done,
                "a cancelled review went on\n{}",
                self.told()
            );
        }
        let (saved, purged, wrong) = {
            let seen = self.seen();
            let wrong = seen.wrong.clone();
            (seen.saved_from_lichess.clone(), seen.purged.clone(), wrong)
        };
        assert!(wrong.is_empty(), "{wrong:#?}\n{}", self.told());
        for key in saved {
            let kept = self.world.store.review(&key);
            assert!(
                kept.is_some_and(|kept| kept.complete && kept.source == ReviewSource::Lichess),
                "Lichess's analysis was replaced\n{}",
                self.told()
            );
        }
        for key in purged {
            let written = self.world.store.review(&key);
            assert!(
                written.is_none(),
                "a deleted game's review was written: {written:?}\n{}",
                self.told()
            );
        }
    }

    async fn everything_ends(&mut self) {
        lock(&self.world.settings).review_auto = settings("all", true).review_auto;
        self.change_engine("review", support::fake_path());
        for game in &GAMES {
            self.quiet.remove(&game.key());
        }
        self.trace.push("everything works again".into());
        let fresh = &["a2a3", "a7a6"].map(str::to_string);
        let request = ReviewRequest::new(ReviewRequestFields {
            fen: START.to_string(),
            moves: fresh.to_vec(),
            game_id: None,
            account: None,
            variant: None,
        });
        let request = request.expect("a review the core takes");
        self.reviews
            .request_review(request)
            .await
            .expect("the request");
        let key = kchess_domain::records::review::review_key(START, fresh, None);
        self.gently("a last review completes", || self.complete(&key))
            .await;
        self.world.lichess_gives_up.send_replace(true);
        self.gently("the queue empties", || {
            let status = self.reviews.review_status();
            status.current.is_none()
                && status.waiting == 0
                && self.unfinished().is_empty()
                && self.seen().asking.is_empty()
                && self
                    .synced
                    .iter()
                    .all(|index| self.complete(&GAMES[*index].key()))
        })
        .await;
        self.check();
    }

    async fn stop(&mut self) {
        self.trace.push("stop".into());
        let began = Instant::now();
        let mut stopping = Box::pin(self.reviews.stop_reviews());
        while futures_util::poll!(&mut stopping).is_pending() {
            assert!(began.elapsed() < LIMIT, "stopping ends\n{}", self.told());
            real(1).await;
        }
        drop(stopping);
        let shown = self.seen().updates.len();
        real(5).await;
        let (now, asking) = {
            let seen = self.seen();
            (seen.updates.len(), seen.asking.len())
        };
        assert_eq!(now, shown, "nothing is shown once stopped\n{}", self.told());
        assert_eq!(asking, 0, "Lichess is left alone\n{}", self.told());
        assert!(
            self.unfinished().is_empty(),
            "no job is left\n{}",
            self.told()
        );
        self.check();
    }
}

fn on_a_clock_the_test_moves<F: Future<Output = ()>>(body: F) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .expect("a runtime");
    let (release, held) = std::sync::mpsc::channel::<()>();
    runtime.spawn_blocking(move || held.recv());
    runtime.block_on(body);
    drop(release);
}

#[test]
fn any_order_of_events_leaves_the_review_queue_right_and_at_rest() {
    random::check(30, |rng| {
        on_a_clock_the_test_moves(async {
            let mut run = Run::new(rng.next_u64(), rng);
            for index in 0..GAMES.len() {
                if rng.chance(40) {
                    run.sync(index);
                }
            }
            for _ in 0..10 + rng.below(25) {
                run.step(rng).await;
                run.check();
            }
            if rng.chance(70) {
                run.everything_ends().await;
            }
            run.stop().await;
        });
    });
}
