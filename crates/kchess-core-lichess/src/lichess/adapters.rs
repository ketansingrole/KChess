use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::Value;

use super::accounts::{AccountRow, CachedValue, LichessStore};
use super::client::TokenSource;
use super::decode::{Loose, object};
use super::lookups::LookupCache;
use crate::capabilities::Capabilities;
use crate::store::{Database, games, lookups, reviews};
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{LichessGame, StoredReview};

#[doc(hidden)]
pub struct DbLichessStore {
    database: Arc<Database>,
}

impl DbLichessStore {
    pub fn new(database: Arc<Database>) -> DbLichessStore {
        DbLichessStore { database }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct CachedRow {
    value: Option<Value>,
    fetched_at: Loose<i64>,
}

fn cached_value(row: &Value) -> Option<CachedValue> {
    let row: CachedRow = object(row)?;
    Some(CachedValue {
        value: row.value.unwrap_or(Value::Null),
        fetched_at: row.fetched_at.0.unwrap_or(0),
    })
}

fn unless_cancelled(current: &(dyn Fn() -> bool + Sync)) -> CoreResult<()> {
    if current() {
        Ok(())
    } else {
        Err(CoreError::new(kchess_contracts::said::SYNC_WAS_CANCELLED))
    }
}

impl LichessStore for DbLichessStore {
    fn accounts<'a>(&'a self) -> futures_util::future::BoxFuture<'a, CoreResult<Vec<AccountRow>>> {
        Box::pin(async move {
            let data = self
                .database
                .read_async(|ctx| games::load_app_data(ctx.db))
                .await?;
            Ok(data
                .accounts
                .into_iter()
                .map(|row| AccountRow {
                    username: row.username,
                    connected: row.connected,
                    last_synced_at: row.last_synced_at,
                })
                .collect())
        })
    }

    fn dismissed_friends<'a>(
        &'a self,
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Vec<String>>> {
        Box::pin(async move {
            self.database
                .read_async(|ctx| games::dismissed_friends(ctx.db))
                .await
        })
    }

    fn pending_game_ids<'a>(
        &'a self,
        account: &'a str,
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Vec<String>>> {
        Box::pin(async move {
            let account = account.to_string();
            self.database
                .read_async(move |ctx| games::pending_game_ids(ctx.db, &account))
                .await
        })
    }

    fn save_games_page<'a>(
        &'a self,
        account: &'a str,
        games: &'a [LichessGame],
        reviews: &'a [StoredReview],
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            let account = account.to_string();
            let games = games_json(games)?;
            let reviews = reviews.to_vec();
            self.database
                .write_admitted(|| {
                    unless_cancelled(current)?;
                    Ok(move |ctx: &crate::store::StoreContext| {
                        games::save_games_page(ctx.host, ctx.db, &account, &games, &reviews)
                    })
                })
                .await
        })
    }

    fn save_games_cursor<'a>(
        &'a self,
        account: &'a str,
        synced_at: i64,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            let account = account.to_string();
            self.database
                .write_admitted(|| {
                    unless_cancelled(current)?;
                    Ok(move |ctx: &crate::store::StoreContext| {
                        games::save_games(ctx.host, ctx.db, &account, &[], synced_at)
                    })
                })
                .await
        })
    }

    fn save_synced_play_time<'a>(
        &'a self,
        account: &'a str,
        play_time: i64,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            let account = account.to_string();
            self.database
                .write_admitted(|| {
                    unless_cancelled(current)?;
                    Ok(move |ctx: &crate::store::StoreContext| {
                        games::save_synced_play_time(ctx.db, &account, play_time)
                    })
                })
                .await
        })
    }

    fn read_api_cache<'a>(
        &'a self,
        key: &'a str,
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Option<CachedValue>>> {
        Box::pin(async move {
            let key = key.to_string();
            let row = self
                .database
                .read_async(move |ctx| games::read_api_cache(ctx.host, ctx.db, &key))
                .await?;
            Ok(cached_value(&row))
        })
    }

    fn write_api_cache<'a>(
        &'a self,
        key: &'a str,
        value: &'a Value,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            let (key, value) = (key.to_string(), value.clone());
            self.database
                .write_admitted(|| {
                    let wanted = current();
                    Ok(move |ctx: &crate::store::StoreContext| {
                        if wanted {
                            games::write_api_cache(ctx.db, &key, &value)
                        } else {
                            Ok(())
                        }
                    })
                })
                .await
        })
    }

    fn save_login<'a>(
        &'a self,
        username: &'a str,
        ciphertext: &'a str,
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            let (username, ciphertext) = (username.to_string(), ciphertext.to_string());
            self.database
                .write_admitted(|| {
                    if !current() {
                        return Err(CoreError::aborted(
                            kchess_contracts::said::LOGIN_WAS_CANCELLED_BY_LOGOUT,
                        ));
                    }
                    Ok(move |ctx: &crate::store::StoreContext| {
                        games::save_login(ctx.db, &username, &ciphertext).map(|_| ())
                    })
                })
                .await
        })
    }

    fn save_reviews<'a>(
        &'a self,
        reviews: &'a [StoredReview],
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Vec<StoredReview>>> {
        Box::pin(async move {
            let reviews = reviews.to_vec();
            self.database
                .write_admitted(|| {
                    unless_cancelled(current)?;
                    Ok(move |ctx: &crate::store::StoreContext| {
                        reviews::write_reviews(ctx.host, ctx.db, &reviews)
                    })
                })
                .await
        })
    }

    fn receives_challenges<'a>(&'a self) -> BoxFuture<'a, CoreResult<bool>> {
        Box::pin(async move {
            let settings = self
                .database
                .read_async(|ctx| games::get_settings(ctx.db))
                .await?;
            Ok(settings.core.receive_challenges)
        })
    }

    fn mark_checked<'a>(
        &'a self,
        ids: &'a [String],
        current: &'a (dyn Fn() -> bool + Sync),
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            let now = crate::time::now_ms();
            let ids = ids.to_vec();
            self.database
                .write_admitted(|| {
                    if !current() {
                        return Err(CoreError::aborted(
                            kchess_contracts::said::SYNC_WAS_CANCELLED,
                        ));
                    }
                    Ok(move |ctx: &crate::store::StoreContext| {
                        reviews::mark_checked(ctx.db, &ids, now as f64)
                    })
                })
                .await
        })
    }
}

fn games_json(games: &[LichessGame]) -> CoreResult<Vec<Value>> {
    games
        .iter()
        .map(|game| {
            serde_json::to_value(game).map_err(|cause| {
                CoreError::caused_by(kchess_contracts::said::COULD_NOT_READ_A_LICHESS_GAME, cause)
            })
        })
        .collect()
}

pub(crate) struct DbTokens {
    database: Arc<Database>,
    capabilities: Arc<Capabilities>,
}

impl DbTokens {
    pub(crate) fn new(database: Arc<Database>, capabilities: Arc<Capabilities>) -> DbTokens {
        DbTokens {
            database,
            capabilities,
        }
    }
}

impl TokenSource for DbTokens {
    fn token<'a>(&'a self, account: &'a str) -> BoxFuture<'a, CoreResult<Option<String>>> {
        Box::pin(async move {
            let owner = account.to_string();
            let ciphertext = self
                .database
                .read_async(move |ctx| games::token_ciphertext(ctx.db, &owner))
                .await?;
            let Some(ciphertext) = ciphertext else {
                return Ok(None);
            };
            Ok(Some(self.capabilities.decrypt(&ciphertext).await?))
        })
    }
}

pub(crate) struct DbExplorerLogin {
    database: Arc<Database>,
    tokens: Arc<dyn TokenSource>,
}

impl DbExplorerLogin {
    pub(crate) fn new(database: Arc<Database>, tokens: Arc<dyn TokenSource>) -> DbExplorerLogin {
        DbExplorerLogin { database, tokens }
    }

    pub(crate) async fn token(&self) -> CoreResult<Option<String>> {
        let account = self
            .database
            .read_async(|ctx| lookups::explorer_account(ctx.db))
            .await?;
        match account {
            Some(account) => self.tokens.token(&account).await,
            None => Ok(None),
        }
    }
}

pub(crate) struct DbLookups {
    database: Arc<Database>,
}

impl DbLookups {
    pub(crate) fn new(database: Arc<Database>) -> DbLookups {
        DbLookups { database }
    }
}

impl LookupCache for DbLookups {
    fn read<'a>(
        &'a self,
        key: &'a str,
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Option<Value>>> {
        Box::pin(async move {
            let key = key.to_string();
            let text = self
                .database
                .read_async(move |ctx| lookups::read(ctx.db, &key))
                .await?;
            Ok(text.and_then(|text| serde_json::from_str(&text).ok()))
        })
    }

    fn write<'a>(
        &'a self,
        key: &'a str,
        value: &'a Value,
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            let (key, value) = (key.to_string(), value.clone());
            self.database
                .write_async(move |ctx| lookups::write(ctx.db, &key, &value))
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Config;

    use crate::test_host::TestHost;
    use serde_json::json;

    #[tokio::test]
    async fn a_sync_write_admitted_after_its_sync_was_cancelled_is_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        let database = Arc::new(Database::new(
            Config::new(dir.path().to_path_buf()),
            TestHost::quiet(),
        ));
        database
            .write(|ctx| games::add_account(ctx.db, "Alice", true))
            .expect("account");
        let store = DbLichessStore::new(Arc::clone(&database));
        let cancelled = || false;
        let refused = store
            .save_games_page("Alice", &[], &[], &cancelled)
            .await
            .expect_err("cancelled");
        assert_eq!(refused.message, "Sync was cancelled.");
        let refused = store
            .save_games_cursor("Alice", 1, &cancelled)
            .await
            .expect_err("cancelled");
        assert_eq!(refused.message, "Sync was cancelled.");
        let accounts = store.accounts().await.expect("accounts");
        assert_eq!(accounts[0].last_synced_at, None);
        database.close_async().await;
    }

    #[tokio::test]
    async fn a_login_a_logout_overtook_saves_neither_token_nor_account() {
        let dir = tempfile::tempdir().expect("temp dir");
        let database = Arc::new(Database::new(
            Config::new(dir.path().to_path_buf()),
            TestHost::quiet(),
        ));
        let store = DbLichessStore::new(Arc::clone(&database));
        let refused = store
            .save_login("Alice", "ciphertext", &|| false)
            .await
            .expect_err("logged out");
        assert_eq!(refused.message, "Login was cancelled by logout.");
        assert!(store.accounts().await.expect("accounts").is_empty());
        let token = database
            .read(|ctx| games::token_ciphertext(ctx.db, "Alice"))
            .expect("read");
        assert_eq!(token, None);
        database.close_async().await;
    }

    #[tokio::test]
    async fn a_cache_write_queued_before_logout_does_not_restore_the_account_cache() {
        use crate::lichess::accounts::LichessStore;
        use std::sync::atomic::{AtomicBool, Ordering};

        let dir = tempfile::tempdir().expect("temp dir");
        let database = Arc::new(Database::new(
            Config::new(dir.path().to_path_buf()),
            TestHost::quiet(),
        ));
        let store = DbLichessStore::new(Arc::clone(&database));
        let permit = database.hold_execution().await.expect("hold lane");
        let signed_in = AtomicBool::new(true);
        let current = || signed_in.load(Ordering::SeqCst);
        let profile = json!({ "username": "Alice" });
        let write = store.write_api_cache("alice:profile", &profile, &current);
        tokio::pin!(write);
        assert!(futures_util::poll!(&mut write).is_pending());
        signed_in.store(false, Ordering::SeqCst);
        drop(permit);
        write.await.expect("stale writes are skipped");
        assert!(
            store
                .read_api_cache("alice:profile")
                .await
                .expect("cache")
                .is_none()
        );
        database.close_async().await;
    }
}
