use std::sync::Arc;

use kchess_contracts::check::{FriendList, GameAccount, GameId, OptionalAccount, Username};
use kchess_contracts::core_api::GamesApi;
use kchess_contracts::types::{
    AppData, CachedProfile, ConnectedLichess, FollowingReport, GameLibraryOverview, GamePage,
    GamePageQuery, InsightsQuery, InsightsReport, LichessGame, LichessUser, RatingSeries,
    SpeedRecord,
};

use crate::core::Core;
use crate::store::games;
use crate::store::insights;
use crate::time::now_ms;
use kchess_contracts::error::{CoreError, Result};

impl GamesApi for Core {
    async fn sync_games(&self, username: Option<Username>) -> Result<AppData> {
        let username = username.map(|name| name.into_string());
        let run = crate::background::Run {
            kind: kchess_contracts::types::JobKind::AccountSync,
            stop: || {},
            stopped: |_: &()| false,
        };
        self.run_job(run, || {
            self.services.lichess().sync_games(username.as_deref())
        })
        .await?;
        self.app_data().await
    }

    async fn game_page(&self, query: GamePageQuery) -> Result<GamePage> {
        self.database
            .read_async(move |ctx| games::game_page(ctx, &query))
            .await
    }

    async fn game_library_overview(&self) -> Result<GameLibraryOverview> {
        self.database.read_async(games::game_library_overview).await
    }

    async fn insights(&self, query: InsightsQuery) -> Result<InsightsReport> {
        let now = now_ms() as f64;
        let tablebases = self.tablebases.clone();
        let read = self
            .database
            .read_async(move |ctx| {
                let tables = tablebases.tables();
                let key = insights::report_key(ctx.db, &query, tables.as_ref())?;
                if let Some(report) = ctx.cache.insights(ctx.db, &key, now) {
                    return Ok(Insights::Kept(report));
                }
                Ok(Insights::Read(InsightsRead {
                    stamp: ctx.cache.insights_stamp(ctx.db),
                    report: insights::counted(ctx.host, ctx.db, &query, now)?,
                    trends: insights::trend_rows(ctx.db, &query, now)?,
                    rows: insights::replay_rows(ctx.db, &query, now)?,
                    until: insights::unchanged_until(ctx.db, &query, now)?,
                    key,
                    tables,
                }))
            })
            .await?;
        let InsightsRead {
            stamp,
            key,
            mut report,
            trends,
            rows,
            until,
            tables,
        } = match read {
            Insights::Read(read) => read,
            Insights::Kept(report) => return Ok(report),
        };
        let pinned = tables.clone();
        let host = Arc::clone(&self.host);
        let report = self
            .tracker
            .spawn_blocking(move || {
                (report.time_use, report.tactics) = trends.reports(host.as_ref());
                (report.endgames, report.structures) =
                    insights::replay(rows.as_deref(), tables.as_deref())?;
                Ok::<_, CoreError>(report)
            })
            .await
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_REPLAY_YOUR_GAMES_FOR_INSIGHTS,
                    cause,
                )
            })??;
        self.database
            .cache()
            .remember_insights(stamp, key, pinned.as_ref(), now, until, &report);
        Ok(report)
    }

    async fn games_by_speed(&self, account: GameAccount) -> Result<Vec<SpeedRecord>> {
        self.database
            .read_async(move |ctx| insights::games_by_speed(ctx.db, account.as_str()))
            .await
    }

    async fn game_rating_history(&self, account: GameAccount) -> Result<Vec<RatingSeries>> {
        self.database
            .read_async(move |ctx| games::rating_history(ctx.db, account.as_str()))
            .await
    }

    async fn game_pgn(&self, account: GameAccount, id: GameId) -> Result<Option<String>> {
        self.database
            .read_async(move |ctx| games::game_pgn(ctx.db, account.as_str(), id.as_str()))
            .await
    }

    async fn synced_game(&self, id: GameId) -> Result<Option<LichessGame>> {
        self.database
            .read_async(move |ctx| games::synced_game(ctx.db, id.as_str()))
            .await
    }

    async fn cached_profile(&self, username: Username) -> Result<CachedProfile> {
        self.services
            .lichess()
            .cached_profile(username.as_str())
            .await
    }

    async fn profile(&self, username: Username) -> Result<LichessUser> {
        self.services.lichess().profile(username.as_str()).await
    }

    async fn rating_history(&self, username: Username) -> Result<Vec<RatingSeries>> {
        self.services
            .lichess()
            .rating_history(username.as_str())
            .await
    }

    async fn connect_lichess(&self) -> Result<ConnectedLichess> {
        let capabilities = Arc::clone(&self.capabilities);
        let focus = move || {
            let capabilities = Arc::clone(&capabilities);
            crate::tasks::spawn(async move {
                let _ = capabilities.focus().await;
            });
        };
        let connected = self
            .services
            .lichess()
            .connect_lichess(Some(&focus))
            .await?;
        Ok(ConnectedLichess {
            data: self.app_data().await?,
            username: connected.username,
        })
    }

    async fn stay_connected(&self, account: OptionalAccount) -> Result<()> {
        let wanted = account.into_string();
        let connected = self.is_connected(&wanted).await?;
        self.services
            .online()
            .stay_connected(if connected { &wanted } else { "" });
        Ok(())
    }

    async fn clear_account_data(&self, username: Username) -> Result<AppData> {
        let account = username.into_string();
        let lichess = self.services.lichess();
        lichess.cancel_account_syncs(std::slice::from_ref(&account));
        self.reviews
            .discard_account_reviews(std::slice::from_ref(&account));
        let cleared = account.clone();
        let data = self
            .database
            .write_async(move |ctx| games::clear_account_data(ctx.db, &cleared))
            .await?;
        lichess.forget_profile(&account);
        Ok(data)
    }

    async fn following(&self) -> Result<FollowingReport> {
        self.services.lichess().followed_users().await
    }

    async fn add_friends(&self, usernames: FriendList) -> Result<AppData> {
        let names = usernames.into_vec();
        let list = names.clone();
        let data = self
            .database
            .write_async(move |ctx| games::add_friends(ctx.db, &list))
            .await?;
        self.services.lichess().prime_profiles(&names).await?;
        Ok(data)
    }

    async fn set_game_alerts(&self, username: Username, on: bool) -> Result<AppData> {
        self.database
            .write_async(move |ctx| games::set_game_alerts(ctx.db, username.as_str(), on))
            .await
    }
}

enum Insights {
    Kept(InsightsReport),
    Read(InsightsRead),
}

struct InsightsRead {
    stamp: crate::store::InsightsStamp,
    key: String,
    report: InsightsReport,
    trends: insights::TrendRows,
    rows: Option<Vec<insights::ReplayRow>>,
    until: f64,
    tables: Option<std::sync::Arc<shakmaty_syzygy::Tablebase<shakmaty::Chess>>>,
}
