use super::*;
use crate::connection::NOBODY;
use crate::lichess::decode::{object, present};
use crate::lichess::stream::Backoff;
use kchess_contracts::CoreEvent;
use kchess_contracts::types::{ProfileArea, ProfileChange};

const SYNC_PAGE: usize = 1000;
const FIRST_GAMES: usize = 100;
const REST_OF_FIRST_PAGE: usize = SYNC_PAGE - FIRST_GAMES + 1;
const SYNC_OVERLAP_MS: i64 = 60_000;
const DROPS_WITHOUT_NEW_GAMES: u32 = 4;
pub(super) const MOST_RESUMES: u32 = 100;

struct GamesPage {
    games: Vec<LichessGame>,
    reviews: Vec<StoredReview>,
    settled: Vec<String>,
    downgraded: bool,
    dropped: Option<CoreError>,
}

fn page_after(asked: usize, oldest: Option<i64>) -> (Option<i64>, usize) {
    if asked == FIRST_GAMES {
        (oldest.map(|at| at + 1), REST_OF_FIRST_PAGE)
    } else {
        (oldest, SYNC_PAGE)
    }
}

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
        let mut oldest: Option<i64> = None;
        let mut until: Option<i64> = None;
        let mut drops = DROPS_WITHOUT_NEW_GAMES;
        let mut resumes = 0;
        let mut downgraded = false;
        let mut first_games_wanted = row.last_synced_at.is_none();
        let mut most = if first_games_wanted {
            FIRST_GAMES
        } else {
            SYNC_PAGE
        };
        while fetched < MAX_GAMES {
            let page = self.fetch_games_page(name, since, until, most).await?;
            let games = &page.games;
            downgraded |= page.downgraded;
            if !current() {
                return Err(sync_cancelled());
            }
            if !games.is_empty() {
                self.store
                    .save_games_page(name, games, &page.reviews, &current)
                    .await?;
            }
            if !current() {
                return Err(sync_cancelled());
            }
            self.store.mark_checked(&page.settled, &current).await?;
            let new_games = games
                .iter()
                .filter(|game| oldest.is_none_or(|bound| game.created_at < bound))
                .count();
            fetched += new_games;
            oldest = games.iter().map(|game| game.created_at).chain(oldest).min();
            if new_games > 0 {
                drops = 0;
                if std::mem::take(&mut first_games_wanted) {
                    self.announce_first_games();
                }
            }
            let asked = std::mem::replace(&mut most, SYNC_PAGE);
            let Some(cause) = page.dropped else {
                if games.len() < asked || new_games == 0 {
                    break;
                }
                (until, most) = page_after(asked, oldest);
                continue;
            };
            let newest_first =
                games.is_sorted_by(|newer, older| newer.created_at >= older.created_at);
            if drops == DROPS_WITHOUT_NEW_GAMES || resumes == MOST_RESUMES || !newest_first {
                return Err(cause);
            }
            self.host.log(
                Level::Info,
                "lichess",
                &format!(
                    "Game sync for {name} goes on after {fetched} games: {}",
                    cause.message
                ),
            );
            tokio::select! {
                () = tokio::time::sleep(Backoff::default().after(drops)) => {}
                () = self.lifetime().cancelled() => return Err(sync_cancelled()),
            }
            if !current() {
                return Err(sync_cancelled());
            }
            drops += 1;
            resumes += 1;
            until = oldest.map(|at| at + 1);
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

    fn announce_first_games(&self) {
        self.host.emit(CoreEvent::ProfileChanged(ProfileChange {
            areas: vec![ProfileArea::LichessGames],
            origin: NOBODY,
        }));
    }

    async fn fetch_games_page(
        &self,
        account: &str,
        since: Option<i64>,
        until: Option<i64>,
        most: usize,
    ) -> CoreResult<GamesPage> {
        let mut query = vec![("max", most.to_string()), ("ongoing", "true".to_string())];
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
        let ((records, dropped), downgraded) = self
            .as_owner_downgraded(account, UsageKind::Games, |auth| {
                self.client
                    .get(&path, &auth)
                    .query(&query)
                    .lane(Lane::Export)
                    .records_until_dropped::<Value>("game")
            })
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
        Ok(GamesPage {
            games,
            reviews,
            settled,
            downgraded,
            dropped,
        })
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
            let ids = chunk.join(",");
            let (records, _) = self
                .as_owner_downgraded(account, UsageKind::Games, |auth| {
                    self.client
                        .post("/api/games/export/_ids", &auth)
                        .query(&query)
                        .lane(Lane::Export)
                        .text(ids.clone())
                        .records("game", usize::MAX, Some::<Value>)
                })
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
