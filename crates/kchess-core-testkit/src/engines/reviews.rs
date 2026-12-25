use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use kchess_contracts::error::Result;
use kchess_core_base::host::Config;
use kchess_core_engine::engine::review::{
    Pause, ReviewHost, ReviewSettings, ReviewStatus, ReviewUpdate, StoredReview,
};
use kchess_core_store::store::{Database, games, reviews};
use rusqlite::OptionalExtension;
use serde_json::json;
use tempfile::TempDir;

use crate::host::Recording;

#[derive(Clone)]
pub struct GameRow {
    pub id: String,
    pub account: String,
    pub moves: String,
    pub pgn: Option<String>,
    pub perf: String,
    pub created_at: i64,
}

pub struct ReviewDb {
    _dir: TempDir,
    pub database: Arc<Database>,
}

impl ReviewDb {
    pub fn new() -> Arc<ReviewDb> {
        let dir = tempfile::tempdir().expect("temporary profile");
        let database = Arc::new(Database::new(
            Config::new(dir.path().to_path_buf()),
            Arc::new(Recording::default()),
        ));
        Arc::new(ReviewDb {
            _dir: dir,
            database,
        })
    }

    pub fn add_account(&self, name: &str) {
        self.database
            .write(|ctx| games::add_account(ctx.db, name, true).map(drop))
            .expect("account");
    }

    pub fn add_game(&self, game: GameRow) {
        let known = self
            .database
            .read(|ctx| reviews::has_account(ctx.db, &game.account))
            .expect("accounts");
        if !known {
            self.add_account(&game.account);
        }
        let row = json!({
            "account": game.account,
            "id": game.id,
            "moves": game.moves,
            "pgn": game.pgn,
            "perf": game.perf,
            "speed": game.perf,
            "createdAt": game.created_at,
            "lastMoveAt": game.created_at,
            "status": "mate",
            "rated": true,
            "color": "white",
            "opponent": "rival",
        });
        self.database
            .write(|ctx| games::save_games_page(ctx.host, ctx.db, &game.account, &[row], &[]))
            .expect("game");
    }

    pub fn review(&self, key: &str) -> Option<StoredReview> {
        self.database
            .read(|ctx| reviews::read_review(ctx.host, ctx.db, key))
            .expect("review read")
    }

    pub fn linked(&self, game: &str, key: &str) -> bool {
        self.database
            .read(|ctx| {
                Ok(ctx
                    .db
                    .query_row(
                        "SELECT 1 FROM game_reviews WHERE gameId = ?1 AND reviewKey = ?2",
                        [game, key],
                        |_| Ok(()),
                    )
                    .optional()
                    .expect("links")
                    .is_some())
            })
            .expect("link read")
    }

    pub fn put(&self, review: StoredReview) {
        self.database
            .write(|ctx| reviews::write_review(ctx.host, ctx.db, review).map(drop))
            .expect("review write");
    }

    pub async fn mark_checked(&self, ids: Vec<String>) -> Result<()> {
        let at = kchess_core_base::time::now_ms() as f64;
        self.database
            .write_async(move |ctx| reviews::mark_checked(ctx.db, &ids, at))
            .await
    }
}

pub struct ScriptedHost {
    pub settings: Mutex<ReviewSettings>,
    pub accounts: Mutex<Vec<String>>,
    pub busy: Mutex<Option<Pause>>,
    pub store: Arc<ReviewDb>,
    pub fetched: Mutex<Vec<(String, Vec<String>)>>,
    pub updates: Mutex<Vec<ReviewUpdate>>,
    pub statuses: Mutex<Vec<ReviewStatus>>,
    pub hold_settings: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    pub settings_reads: AtomicUsize,
    pub panic_on_update: AtomicBool,
    pub fail_lookups: AtomicBool,
    pub lookups_held: tokio::sync::watch::Sender<bool>,
    pub on_lichess: Mutex<Vec<StoredReview>>,
}

impl ScriptedHost {
    pub fn new(store: Arc<ReviewDb>, settings: ReviewSettings) -> Arc<ScriptedHost> {
        Arc::new(ScriptedHost {
            settings: Mutex::new(settings),
            accounts: Mutex::new(vec!["tester".to_string()]),
            busy: Mutex::new(None),
            store,
            fetched: Mutex::new(Vec::new()),
            updates: Mutex::new(Vec::new()),
            statuses: Mutex::new(Vec::new()),
            hold_settings: Mutex::new(None),
            settings_reads: AtomicUsize::new(0),
            panic_on_update: AtomicBool::new(false),
            fail_lookups: AtomicBool::new(false),
            lookups_held: tokio::sync::watch::channel(false).0,
            on_lichess: Mutex::new(Vec::new()),
        })
    }

    pub fn last_status(&self) -> Option<ReviewStatus> {
        self.statuses.lock().expect("statuses").last().cloned()
    }

    pub fn complete_updates(&self) -> Vec<StoredReview> {
        self.updates
            .lock()
            .expect("updates")
            .iter()
            .filter(|update| update.review.complete)
            .map(|update| update.review.clone())
            .collect()
    }
}

pub fn settings_for(engine: String, auto: &str, on_battery: bool) -> ReviewSettings {
    ReviewSettings {
        review_auto: serde_json::from_value(auto.into()).expect("a review_auto value"),
        review_on_battery: on_battery,
        engine_path: engine,
    }
}

impl ReviewHost for ScriptedHost {
    fn settings(&self) -> BoxFuture<'_, Result<ReviewSettings>> {
        Box::pin(async move {
            self.settings_reads.fetch_add(1, Ordering::SeqCst);
            let held = self.hold_settings.lock().expect("hold").take();
            if let Some(held) = held {
                let _ = held.await;
            }
            Ok(self.settings.lock().expect("settings").clone())
        })
    }

    fn accounts(&self) -> BoxFuture<'_, Result<Vec<String>>> {
        Box::pin(async move { Ok(self.accounts.lock().expect("accounts").clone()) })
    }

    fn busy(&self) -> Option<Pause> {
        *self.busy.lock().expect("busy")
    }

    fn fetch_lichess(
        &self,
        account: &str,
        ids: &[String],
    ) -> BoxFuture<'_, Result<Vec<StoredReview>>> {
        let account = account.to_string();
        let ids = ids.to_vec();
        Box::pin(async move {
            self.fetched
                .lock()
                .expect("fetched")
                .push((account, ids.clone()));
            let mut held = self.lookups_held.subscribe();
            let _ = held.wait_for(|held| !*held).await;
            if self.fail_lookups.load(Ordering::SeqCst) {
                return Err(kchess_contracts::error::CoreError::new(
                    kchess_contracts::said::Said::data("offline"),
                ));
            }
            let found: Vec<StoredReview> = self
                .on_lichess
                .lock()
                .expect("Lichess's reviews")
                .iter()
                .filter(|review| review.game_id.as_ref().is_some_and(|id| ids.contains(id)))
                .cloned()
                .collect();
            for review in &found {
                self.store.put(review.clone());
            }
            self.store.mark_checked(ids).await?;
            Ok(found)
        })
    }

    fn update(&self, update: ReviewUpdate) {
        if self.panic_on_update.swap(false, Ordering::SeqCst) {
            panic!("the window failed showing {}", update.review.key);
        }
        self.updates.lock().expect("updates").push(update);
    }

    fn status(&self, status: ReviewStatus) {
        self.statuses.lock().expect("statuses").push(status);
    }
}
