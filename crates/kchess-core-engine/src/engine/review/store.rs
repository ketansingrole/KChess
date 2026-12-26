use std::sync::Arc;

use super::{GameToReview, ReviewUpdate, StoredReview};
use crate::store::{Database, StoreContext, reviews};
use crate::time::now_ms;
use kchess_contracts::error::Result;

const MOST_GAMES_PER_PASS: usize = 300;

#[derive(Clone)]
#[doc(hidden)]
pub struct ReviewStore(Arc<Database>);

impl ReviewStore {
    pub fn new(database: Arc<Database>) -> ReviewStore {
        ReviewStore(database)
    }

    pub(crate) async fn read_review(&self, key: &str) -> Result<Option<StoredReview>> {
        let key = key.to_string();
        self.0
            .read_async(move |ctx| reviews::read_review(ctx.host, ctx.db, &key))
            .await
    }

    pub(crate) async fn write_review_if(
        &self,
        review: StoredReview,
        current: &(dyn Fn() -> bool + Sync),
    ) -> Result<Option<ReviewUpdate>> {
        self.0
            .write_admitted(|| {
                let wanted = current();
                Ok(move |ctx: &StoreContext| {
                    wanted
                        .then(|| reviews::write_review(ctx.host, ctx.db, review))
                        .transpose()
                })
            })
            .await
    }

    pub(crate) async fn has_account(&self, username: &str) -> Result<bool> {
        let username = username.to_string();
        self.0
            .read_async(move |ctx| reviews::has_account(ctx.db, &username))
            .await
    }

    #[doc(hidden)]
    pub async fn mark_checked_if(
        &self,
        ids: &[String],
        current: &(dyn Fn() -> bool + Sync),
    ) -> Result<bool> {
        let ids = ids.to_vec();
        self.0
            .write_admitted(|| {
                let wanted = current();
                let at = now_ms() as f64;
                Ok(move |ctx: &StoreContext| {
                    if wanted {
                        reviews::mark_checked(ctx.db, &ids, at)?;
                    }
                    Ok(wanted)
                })
            })
            .await
    }

    #[doc(hidden)]
    pub async fn games_to_review(
        &self,
        accounts: &[String],
        since_ms: i64,
    ) -> Result<Vec<GameToReview>> {
        let accounts = accounts.to_vec();
        self.0
            .read_async(move |ctx| {
                reviews::games_to_review(
                    ctx.db,
                    &accounts,
                    since_ms as f64,
                    MOST_GAMES_PER_PASS as f64,
                )
            })
            .await
    }
}
