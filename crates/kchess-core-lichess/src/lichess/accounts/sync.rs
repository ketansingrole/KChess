use super::*;
use crate::lichess::decode::{object, present};

const SYNC_PAGE: usize = 1000;
const SYNC_OVERLAP_MS: i64 = 60_000;

impl Lichess {
    pub async fn sync_games(&self, username: Option<&str>) -> CoreResult<()> {
        let epochs = lock(&self.account_epochs).clone();
        let rows = self.store.accounts().await?;
        let rows: Vec<&AccountRow> = rows
            .iter()
            .filter(|row| {
                username.is_none_or(|wanted| row.username.to_lowercase() == wanted.to_lowercase())
            })
            .collect();
        let play_times = self.play_times(&rows).await;
        let mut first_error: Option<CoreError> = None;
        for row in rows {
            let key = row.username.to_lowercase();
            let play_time = play_times.get(&key).copied();
            let epoch = epochs.get(&key).copied().unwrap_or(0);
            if let Err(cause) = self.sync_account(row, play_time, epoch).await {
                self.host.log(
                    Level::Warn,
                    "lichess",
                    &format!("Game sync failed: {} {}", row.username, cause.message),
                );
                first_error.get_or_insert(cause);
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    async fn play_times(&self, rows: &[&AccountRow]) -> HashMap<String, i64> {
        let names: Vec<String> = rows.iter().map(|row| row.username.clone()).collect();
        match self.profiles(&names).await {
            Ok(users) => users
                .iter()
                .filter_map(|user| Some((user.username.to_lowercase(), user.played_seconds()?)))
                .collect(),
            Err(cause) => {
                self.host.log(
                    Level::Warn,
                    "lichess",
                    &format!(
                        "Play times before the sync were not read: {}",
                        cause.message
                    ),
                );
                HashMap::new()
            }
        }
    }

    async fn sync_account(
        &self,
        row: &AccountRow,
        play_time: Option<i64>,
        epoch: u64,
    ) -> CoreResult<usize> {
        let run = async {
            let result = self.run_sync(row, play_time, epoch).await;
            if let Ok(fetched) = &result {
                self.host.log(
                    Level::Info,
                    "lichess",
                    &format!("Game sync completed: {} fetched={fetched}", row.username),
                );
            }
            result
        };
        self.syncs.run(&row.username.to_lowercase(), run).await
    }

    async fn run_sync(
        &self,
        row: &AccountRow,
        play_time: Option<i64>,
        epoch: u64,
    ) -> CoreResult<usize> {
        let name = row.username.as_str();
        let current = || self.account_epoch(name) == epoch;
        let started_at = now_ms();
        self.refresh_pending_games(name, &current).await?;
        let since = row.last_synced_at.map(|at| at - SYNC_OVERLAP_MS);
        let mut fetched = 0usize;
        let mut until: Option<i64> = None;
        let mut downgraded = false;
        while fetched < MAX_GAMES {
            let (games, reviews, settled, page_downgraded) =
                self.fetch_games_page(name, since, until).await?;
            downgraded |= page_downgraded;
            if !current() {
                return Err(sync_cancelled());
            }
            if !games.is_empty() {
                self.store
                    .save_games_page(name, &games, &reviews, &current)
                    .await?;
            }
            if !current() {
                return Err(sync_cancelled());
            }
            self.store.mark_checked(&settled, &current).await?;
            fetched += games.len();
            if games.len() < SYNC_PAGE {
                break;
            }
            let oldest = games.iter().map(|game| game.created_at).min().unwrap_or(0);
            if until.is_some_and(|bound| oldest >= bound) {
                break;
            }
            until = Some(oldest);
        }
        if !downgraded || !row.connected {
            self.store
                .save_games_cursor(name, started_at, &current)
                .await?;
            if let Some(play_time) = play_time {
                self.store
                    .save_synced_play_time(name, play_time, &current)
                    .await?;
            }
        } else {
            self.host.log(
                Level::Warn,
                "lichess",
                &format!("Game sync for {name} used public games only; cursor unchanged."),
            );
        }
        self.forget_profile(name);
        Ok(fetched)
    }

    async fn fetch_games_page(
        &self,
        account: &str,
        since: Option<i64>,
        until: Option<i64>,
    ) -> CoreResult<(Vec<LichessGame>, Vec<StoredReview>, Vec<String>, bool)> {
        let mut query = vec![
            ("max", SYNC_PAGE.to_string()),
            ("ongoing", "true".to_string()),
        ];
        if let Some(since) = since {
            query.push(("since", since.to_string()));
        }
        if let Some(until) = until {
            query.push(("until", until.to_string()));
        }
        for flag in [
            "opening",
            "moves",
            "pgnInJson",
            "clocks",
            "evals",
            "accuracy",
        ] {
            query.push((flag, "true".to_string()));
        }
        let path = format!("/api/games/user/{}", path_segment(account));
        let (records, downgraded) = self
            .collect_records(account, reqwest::Method::GET, &path, &query, None)
            .await?;
        let mut games = Vec::with_capacity(records.len());
        let mut reviews = Vec::new();
        let mut settled = Vec::new();
        let now = now_ms();
        for value in &records {
            let raw = read_game(value)?;
            games.push(normalize_game(&raw, account));
            let review = review_from_lichess(value);
            if !is_game_in_progress(value)
                && (review.is_some() || now - raw.last_move_at > ANALYSIS_SETTLED_MS)
            {
                settled.push(raw.id.clone());
            }
            reviews.extend(review);
        }
        Ok((games, reviews, settled, downgraded))
    }

    async fn refresh_pending_games(
        &self,
        account: &str,
        current: &(dyn Fn() -> bool + Sync),
    ) -> CoreResult<()> {
        let ids = self.store.pending_game_ids(account).await?;
        let query: Vec<(&str, String)> = [
            "moves",
            "pgnInJson",
            "clocks",
            "opening",
            "evals",
            "accuracy",
        ]
        .into_iter()
        .map(|flag| (flag, "true".to_string()))
        .collect();
        for chunk in ids.chunks(300) {
            let requested: std::collections::HashSet<&str> =
                chunk.iter().map(String::as_str).collect();
            let (records, _) = self
                .collect_records(
                    account,
                    reqwest::Method::POST,
                    "/api/games/export/_ids",
                    &query,
                    Some(chunk.join(",")),
                )
                .await?;
            let mut games = Vec::new();
            let mut reviews = Vec::new();
            for value in &records {
                let raw = read_game(value)?;
                if requested.contains(raw.id.as_str()) {
                    games.push(normalize_game(&raw, account));
                    reviews.extend(review_from_lichess(value));
                }
            }
            self.store
                .save_games_page(account, &games, &reviews, current)
                .await?;
        }
        Ok(())
    }

    async fn collect_records(
        &self,
        account: &str,
        method: reqwest::Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<String>,
    ) -> CoreResult<(Vec<Value>, bool)> {
        self.as_owner_downgraded(account, UsageKind::Games, |auth| {
            let method = method.clone();
            let body = body.clone();
            async move {
                let mut request = self
                    .client
                    .request(method, path, &auth)
                    .query(query)
                    .lane(Lane::Export);
                if let Some(body) = body {
                    request = request.text(body);
                }
                request.records("game", usize::MAX, Some::<Value>).await
            }
        })
        .await
    }
}

fn sync_cancelled() -> CoreError {
    CoreError::new(kchess_contracts::said::SYNC_WAS_CANCELLED)
}

const ANALYSIS_SETTLED_MS: i64 = 86_400_000;

#[derive(Default, Deserialize)]
#[serde(default)]
struct StatusField {
    #[serde(deserialize_with = "present")]
    status: Option<Value>,
}

fn is_game_in_progress(raw: &Value) -> bool {
    let game: StatusField = object(raw).unwrap_or_default();
    kchess_domain::records::games::is_game_in_progress(game.status.as_ref())
}
