use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
use serde_json::Value;
use tokio::sync::watch;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    ChesscomAccount, ChesscomPlayer, ChesscomRating, ChesscomSpeed, LichessGame,
};
use kchess_core_base::host::{Host, Level};
use kchess_core_base::net::{Builder, Http, read_bounded, retry_after};
use kchess_core_base::tasks::{SingleFlight, lock};
use kchess_core_store::store::chesscom as store;
use kchess_core_store::store::chesscom::{Archive, MonthArchive};
use kchess_core_store::store::games::MAX_GAMES;
use kchess_core_store::store::{Database, StoreContext};
use kchess_domain::chesscom::{ArchivedGame, ArchivedMonth};
use kchess_readers::chesscom::{archive_month, month_games};

const BASE_URL: &str = kchess_core_base::sources::CHESSCOM.url;

const MAX_RETRY_WAIT: Duration = Duration::from_secs(60);
const RETRIES: usize = 2;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const BODY_CEILING: Duration = Duration::from_secs(10 * 60);
const RESENDS: [Duration; 2] = [Duration::from_millis(200), Duration::from_secs(1)];
const DOWNLOAD_RESENDS: [Duration; 6] = [
    Duration::from_millis(200),
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(8),
    Duration::from_secs(15),
    Duration::from_secs(30),
];
const DOWNLOAD_PATIENCE: Duration = Duration::from_secs(120);
const MAX_BODY: usize = 64 * 1024 * 1024;

pub struct Chesscom {
    http: Http,
    base: String,
    database: Arc<Database>,
    host: Arc<dyn Host>,
    lifetime: CancellationToken,
    turn: tokio::sync::Mutex<()>,
    syncs: SingleFlight<Result<usize>>,
    epochs: Mutex<HashMap<String, u64>>,
    removals: watch::Sender<()>,
}

type Current<'a> = &'a (dyn Fn() -> bool + Sync);

struct Answer {
    status: StatusCode,
    etag: Option<String>,
    last_modified: Option<String>,
    retry_after: Option<Duration>,
    body: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq)]
enum Wanted {
    Answer,
    MonthOfDownload,
}

impl Wanted {
    fn resends(self) -> &'static [Duration] {
        match self {
            Wanted::Answer => &RESENDS,
            Wanted::MonthOfDownload => &DOWNLOAD_RESENDS,
        }
    }
}

enum Unanswered {
    Broken,
    Cut,
    Failed(CoreError),
}

fn cancelled() -> CoreError {
    CoreError::new(kchess_contracts::said::SYNC_WAS_CANCELLED)
}

fn unreachable() -> CoreError {
    CoreError::new(kchess_contracts::said::CHESS_COM_COULD_NOT_BE_REACHED_TRY)
}

fn no_such_player(name: &str) -> CoreError {
    CoreError::new(kchess_contracts::said::no_chess_com_player_is_called(
        name.to_string(),
    ))
}

fn spelled(profile: &Value, name: &str) -> String {
    profile
        .get("url")
        .and_then(Value::as_str)
        .and_then(|url| url.trim_end_matches('/').rsplit('/').next())
        .filter(|spelled| spelled.eq_ignore_ascii_case(name))
        .map_or_else(|| name.to_string(), str::to_string)
}

fn player_of(name: &str, profile: &Value, stats: &Value) -> ChesscomPlayer {
    let text = |key: &str| {
        profile
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    let millis = |value: Option<&Value>| value.and_then(Value::as_i64).map(|at| at * 1000);
    let ratings = [
        (ChesscomSpeed::Bullet, "chess_bullet"),
        (ChesscomSpeed::Blitz, "chess_blitz"),
        (ChesscomSpeed::Rapid, "chess_rapid"),
        (ChesscomSpeed::Daily, "chess_daily"),
        (ChesscomSpeed::Daily960, "chess960_daily"),
    ]
    .into_iter()
    .filter_map(|(speed, key)| {
        let stat = stats.get(key)?;
        let last = stat.get("last")?;
        let best = stat.get("best");
        let record = stat.get("record");
        let count = |key: &str| {
            record
                .and_then(|record| record.get(key))
                .and_then(Value::as_i64)
                .unwrap_or_default()
        };
        Some(ChesscomRating {
            speed,
            rating: last.get("rating")?.as_i64()?,
            deviation: last.get("rd").and_then(Value::as_i64),
            rated_at: millis(last.get("date")),
            best: best
                .and_then(|best| best.get("rating"))
                .and_then(Value::as_i64),
            best_at: millis(best.and_then(|best| best.get("date"))),
            win: count("win"),
            draw: count("draw"),
            loss: count("loss"),
        })
    })
    .collect();
    ChesscomPlayer {
        username: spelled(profile, name),
        title: text("title"),
        name: text("name"),
        joined_at: millis(profile.get("joined")),
        seen_at: millis(profile.get("last_online")),
        ratings,
    }
}

fn this_month() -> String {
    let days = kchess_core_base::time::now_ms().div_euclid(86_400_000);
    let (year, month, _) = kchess_domain::calendar::civil_from_days(days).unwrap_or((1970, 1, 1));
    format!("{year:04}/{month:02}")
}

impl Chesscom {
    pub fn new(
        database: Arc<Database>,
        host: Arc<dyn Host>,
        origin: Option<String>,
        lifetime: CancellationToken,
    ) -> Result<Chesscom> {
        let http = Http::build(
            kchess_host::http::client()
                .user_agent(format!("{} (game sync)", kchess_contracts::USER_AGENT))
                .connect_timeout(Duration::from_secs(15)),
            None,
            Some(REQUEST_TIMEOUT),
            host.as_ref(),
        )
        .map_err(|cause| {
            CoreError::caused_by(kchess_contracts::said::COULD_NOT_START_A_CONNECTION, cause)
        })?;
        Ok(Chesscom {
            http,
            base: origin.unwrap_or_else(|| BASE_URL.to_string()),
            database,
            host,
            lifetime,
            turn: tokio::sync::Mutex::new(()),
            syncs: SingleFlight::default(),
            epochs: Mutex::new(HashMap::new()),
            removals: watch::Sender::new(()),
        })
    }

    pub fn abort(&self) {
        self.lifetime.cancel();
    }

    fn epoch(&self, name: &str) -> u64 {
        lock(&self.epochs)
            .get(&name.to_lowercase())
            .copied()
            .unwrap_or(0)
    }

    fn current(&self, name: &str, epoch: u64) -> bool {
        self.epoch(name) == epoch && !self.lifetime.is_cancelled()
    }

    async fn overtaken(&self, current: Current<'_>) {
        let mut removals = self.removals.subscribe();
        tokio::select! {
            () = self.lifetime.cancelled() => {}
            () = async {
                while current() {
                    if removals.changed().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                }
            } => {}
        }
    }

    async fn get(
        &self,
        wanted: Wanted,
        path: &str,
        validators: (Option<&str>, Option<&str>),
        current: Current<'_>,
    ) -> Result<Answer> {
        let url = format!("{}{path}", self.base);
        let mut throttled = 0;
        let mut resends = wanted.resends().iter();
        let mut lost: Option<Instant> = None;
        loop {
            let answer = {
                let _turn = self.turn.lock().await;
                if !current() {
                    return Err(cancelled());
                }
                let mut request = self.http.get(&url).header("Accept", "application/json");
                if let Some(etag) = validators.0 {
                    request = request.header(IF_NONE_MATCH, etag);
                }
                if let Some(modified) = validators.1 {
                    request = request.header(IF_MODIFIED_SINCE, modified);
                }
                tokio::select! {
                    () = self.overtaken(current) => return Err(cancelled()),
                    answer = Self::read(request) => answer,
                }
            };
            let wait = match answer {
                Ok(answer)
                    if answer.status != StatusCode::TOO_MANY_REQUESTS || throttled == RETRIES =>
                {
                    return Ok(answer);
                }
                Ok(answer) => {
                    throttled += 1;
                    let wait = answer
                        .retry_after
                        .unwrap_or(Duration::from_secs(5))
                        .min(MAX_RETRY_WAIT);
                    self.host.log(
                        Level::Info,
                        "chesscom",
                        &format!("Rate limited; trying again in {}s", wait.as_secs()),
                    );
                    wait
                }
                Err(Unanswered::Cut) if wanted == Wanted::Answer => return Err(unreachable()),
                Err(Unanswered::Broken | Unanswered::Cut) => match resends.next() {
                    Some(wait)
                        if lost.get_or_insert_with(Instant::now).elapsed() < DOWNLOAD_PATIENCE =>
                    {
                        self.host.log(
                            Level::Info,
                            "chesscom",
                            "The connection broke before Chess.com's whole answer came; asking again",
                        );
                        *wait
                    }
                    _ => return Err(unreachable()),
                },
                Err(Unanswered::Failed(cause)) => return Err(cause),
            };
            tokio::select! {
                () = self.overtaken(current) => return Err(cancelled()),
                () = tokio::time::sleep(wait) => {}
            }
        }
    }

    async fn read(request: Builder) -> std::result::Result<Answer, Unanswered> {
        let sent = tokio::time::timeout(REQUEST_TIMEOUT, request.send()).await;
        let mut response = match sent {
            Ok(Ok(response)) => response,
            Ok(Err(cause)) if cause.never_answered() => return Err(Unanswered::Broken),
            Ok(Err(_)) | Err(_) => return Err(Unanswered::Cut),
        };
        let status = response.status();
        let header = |name| {
            response
                .headers()
                .get(name)
                .and_then(|value: &reqwest::header::HeaderValue| value.to_str().ok())
                .map(str::to_string)
        };
        let (etag, last_modified, retry_after) = if status == StatusCode::TOO_MANY_REQUESTS {
            (None, None, retry_after(response.headers()))
        } else {
            (header(ETAG), header(LAST_MODIFIED), None)
        };
        let body = tokio::time::timeout(BODY_CEILING, read_bounded(&mut response, MAX_BODY))
            .await
            .map_err(|_| Unanswered::Failed(unreachable()))?
            .map_err(|_| Unanswered::Cut)?
            .ok_or_else(|| {
                Unanswered::Failed(CoreError::new(
                    kchess_contracts::said::CHESS_COM_SENT_MORE_THAN_KCHESS_READS,
                ))
            })?;
        Ok(Answer {
            status,
            etag,
            last_modified,
            retry_after,
            body,
        })
    }

    fn json(answer: &Answer) -> Result<Value> {
        serde_json::from_slice(&answer.body).map_err(|_| {
            CoreError::new(kchess_contracts::said::CHESS_COM_SENT_AN_ANSWER_KCHESS_CANNOT)
        })
    }

    fn player_json(name: &str, answer: &Answer) -> Result<Value> {
        match answer.status {
            StatusCode::OK => Self::json(answer),
            StatusCode::NOT_FOUND | StatusCode::GONE => Err(no_such_player(name)),
            _ => Err(unreachable()),
        }
    }

    async fn player(&self, name: &str, current: Current<'_>) -> Result<String> {
        let answer = self
            .get(
                Wanted::Answer,
                &format!("/pub/player/{}", name.to_lowercase()),
                (None, None),
                current,
            )
            .await?;
        Ok(spelled(&Self::player_json(name, &answer)?, name))
    }

    pub async fn profile(&self, name: &str) -> Result<ChesscomPlayer> {
        let current = || !self.lifetime.is_cancelled();
        let player = name.to_lowercase();
        let path = format!("/pub/player/{player}");
        let profile = Self::player_json(
            name,
            &self
                .get(Wanted::Answer, &path, (None, None), &current)
                .await?,
        )?;
        let stats = Self::player_json(
            name,
            &self
                .get(
                    Wanted::Answer,
                    &format!("{path}/stats"),
                    (None, None),
                    &current,
                )
                .await?,
        )?;
        Ok(player_of(name, &profile, &stats))
    }

    pub async fn add(&self, name: &str) -> Result<Vec<ChesscomAccount>> {
        let epoch = self.epoch(name);
        let current = || self.current(name, epoch);
        let spelled = self.player(name, &current).await?;
        let added = spelled.clone();
        self.database
            .write_admitted(|| {
                if !current() {
                    return Err(cancelled());
                }
                Ok(move |ctx: &StoreContext| store::add_account(ctx.db, &added))
            })
            .await?;
        self.sync_logged(&spelled, epoch).await?;
        self.accounts().await
    }

    async fn accounts(&self) -> Result<Vec<ChesscomAccount>> {
        self.database
            .read_async(|ctx| store::accounts(ctx.db))
            .await
    }

    pub async fn remove(&self, name: &str) -> Result<Vec<ChesscomAccount>> {
        let key = name.to_lowercase();
        *lock(&self.epochs).entry(key.clone()).or_insert(0) += 1;
        self.removals.send_replace(());
        self.syncs.forget(&key);
        let name = name.to_string();
        self.database
            .write_async(move |ctx| store::remove_account(ctx.db, &name))
            .await
    }

    pub async fn sync(&self, name: Option<&str>) -> Result<Vec<ChesscomAccount>> {
        let epochs = lock(&self.epochs).clone();
        let names: Vec<String> = self
            .accounts()
            .await?
            .into_iter()
            .map(|account| account.username)
            .filter(|stored| name.is_none_or(|wanted| stored.eq_ignore_ascii_case(wanted)))
            .collect();
        let mut first_error = None;
        for name in &names {
            let epoch = epochs.get(&name.to_lowercase()).copied().unwrap_or(0);
            if let Err(cause) = self.sync_logged(name, epoch).await {
                first_error.get_or_insert(cause);
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => self.accounts().await,
        }
    }

    async fn sync_logged(&self, name: &str, epoch: u64) -> Result<usize> {
        let result = self.sync_one(name, epoch).await;
        if let Err(cause) = &result {
            self.host.log(
                Level::Warn,
                "chesscom",
                &format!("Game sync failed: {name} {}", cause.message),
            );
        }
        result
    }

    async fn sync_one(&self, name: &str, epoch: u64) -> Result<usize> {
        let run = async {
            let result = self.run(name, epoch).await;
            if let Ok(fetched) = &result {
                self.host.log(
                    Level::Info,
                    "chesscom",
                    &format!("Game sync completed: {name} fetched={fetched}"),
                );
            }
            result
        };
        self.syncs.run(&name.to_lowercase(), run).await
    }

    async fn run(&self, name: &str, epoch: u64) -> Result<usize> {
        let current = || self.current(name, epoch);
        let started_at = kchess_core_base::time::now_ms();
        let months = self.listed_months(name, &current).await?;
        let owner = name.to_string();
        let stored = self
            .database
            .read_async(move |ctx| store::archives(ctx.db, &owner))
            .await?;
        let known: HashMap<&str, &Archive> = stored
            .iter()
            .map(|archive| (archive.month.as_str(), archive))
            .collect();
        let now = this_month();
        let mut fetched = 0usize;
        for month in months.iter().rev() {
            let previous = known.get(month.as_str()).copied();
            if previous.is_some_and(|archive| archive.complete) {
                continue;
            }
            let ended = month.as_str() < now.as_str();
            if fetched >= MAX_GAMES as usize {
                let archive = Archive {
                    month: month.clone(),
                    etag: None,
                    last_modified: None,
                    complete: ended,
                };
                self.save(name, archive, Vec::new(), &current).await?;
                continue;
            }
            fetched += self
                .read_month(name, month, previous, ended, &current)
                .await?;
        }
        if !current() {
            return Err(cancelled());
        }
        let owner = name.to_string();
        self.database
            .write_admitted(|| {
                if !current() {
                    return Err(cancelled());
                }
                Ok(move |ctx: &StoreContext| store::finish_sync(ctx.db, &owner, started_at))
            })
            .await?;
        Ok(fetched)
    }

    async fn listed_months(&self, name: &str, current: Current<'_>) -> Result<Vec<String>> {
        let player = name.to_lowercase();
        let list = self
            .get(
                Wanted::Answer,
                &format!("/pub/player/{player}/games/archives"),
                (None, None),
                current,
            )
            .await?;
        let index = Self::player_json(name, &list)?;
        let listed = index
            .get("archives")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                CoreError::new(kchess_contracts::said::CHESS_COM_SENT_AN_ANSWER_KCHESS_CANNOT)
            })?;
        let mut months: Vec<String> = listed
            .iter()
            .filter_map(Value::as_str)
            .filter_map(archive_month)
            .collect();
        months.sort();
        months.dedup();
        Ok(months)
    }

    async fn read_month(
        &self,
        name: &str,
        month: &str,
        previous: Option<&Archive>,
        ended: bool,
        current: Current<'_>,
    ) -> Result<usize> {
        let etag = previous.and_then(|archive| archive.etag.clone());
        let last_modified = previous.and_then(|archive| archive.last_modified.clone());
        let player = name.to_lowercase();
        let answer = self
            .get(
                Wanted::Answer,
                &format!("/pub/player/{player}/games/{month}"),
                (etag.as_deref(), last_modified.as_deref()),
                current,
            )
            .await?;
        match answer.status {
            StatusCode::NOT_MODIFIED => {
                if ended {
                    let archive = Archive {
                        month: month.to_owned(),
                        etag,
                        last_modified,
                        complete: true,
                    };
                    self.save(name, archive, Vec::new(), current).await?;
                }
            }
            StatusCode::OK => {
                let body = Self::json(&answer)?;
                let games = month_games(name, &body).ok_or_else(|| {
                    CoreError::new(kchess_contracts::said::CHESS_COM_SENT_AN_ANSWER_KCHESS_CANNOT)
                })?;
                let count = games.len();
                let archive = Archive {
                    month: month.to_owned(),
                    etag: answer.etag.clone(),
                    last_modified: answer.last_modified.clone(),
                    complete: ended,
                };
                self.save(name, archive, games, current).await?;
                return Ok(count);
            }
            StatusCode::NOT_FOUND | StatusCode::GONE => {}
            _ => return Err(unreachable()),
        }
        Ok(0)
    }

    pub async fn player_games(
        &self,
        name: &str,
        from: Option<&str>,
        cancel: &CancellationToken,
        on_game: &mut (dyn FnMut(&ArchivedGame) -> Result<()> + Send),
    ) -> Result<()> {
        let stopped = || CoreError::new(kchess_contracts::said::DOWNLOAD_CANCELLED);
        let current = || !cancel.is_cancelled() && !self.lifetime.is_cancelled();
        let player = name.to_lowercase();
        let read = async {
            let mut months = self.listed_months(name, &current).await?;
            months.retain(|month| from.is_none_or(|from| month.as_str() >= from));
            for month in &months {
                let answer = self
                    .get(
                        Wanted::MonthOfDownload,
                        &format!("/pub/player/{player}/games/{month}"),
                        (None, None),
                        &current,
                    )
                    .await?;
                match answer.status {
                    StatusCode::OK => {}
                    StatusCode::NOT_FOUND | StatusCode::GONE => continue,
                    _ => return Err(unreachable()),
                }
                let month: ArchivedMonth = serde_json::from_slice(&answer.body).map_err(|_| {
                    CoreError::new(kchess_contracts::said::CHESS_COM_SENT_AN_ANSWER_KCHESS_CANNOT)
                })?;
                for game in month.games() {
                    on_game(game)?;
                }
            }
            Ok(())
        };
        tokio::select! {
            () = cancel.cancelled() => Err(stopped()),
            result = read => match result {
                Err(_) if cancel.is_cancelled() => Err(stopped()),
                other => other,
            },
        }
    }

    async fn save(
        &self,
        name: &str,
        read: Archive,
        games: Vec<LichessGame>,
        current: Current<'_>,
    ) -> Result<()> {
        if !current() {
            return Err(cancelled());
        }
        let archive = MonthArchive {
            username: name.to_owned(),
            read,
            games,
        };
        self.database
            .write_admitted(|| {
                if !current() {
                    return Err(cancelled());
                }
                Ok(move |ctx: &StoreContext| store::save_archive(ctx.db, &archive))
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kchess_core_base::host::{Config, CoreEvent};
    use kchess_core_base::net::{Answer as Answered, NetError, Transport, answer};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct Flaky {
        broken: AtomicUsize,
        cut: AtomicUsize,
        down_once_cut: bool,
        drip: Duration,
        sent: AtomicUsize,
    }

    impl Transport for Flaky {
        fn execute(&self, request: reqwest::Request) -> Answered {
            self.sent.fetch_add(1, Ordering::SeqCst);
            let one_of = |left: &AtomicUsize| {
                left.try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                    left.checked_sub(1)
                })
                .is_ok()
            };
            let broken = one_of(&self.broken);
            let url = request.url().clone();
            let path = url.path().to_string();
            let body = if path.ends_with("/stats") {
                "{}".to_string()
            } else if path.ends_with("/archives") {
                let months = ["2020/01", "2020/02", "2020/03"]
                    .map(|month| format!("https://api.chess.com/pub/player/alice/games/{month}"));
                serde_json::json!({ "archives": months }).to_string()
            } else if let Some((_, month)) = path.split_once("/games/") {
                serde_json::json!({ "games": [{ "pgn": month }] }).to_string()
            } else {
                r#"{"username":"alice"}"#.to_string()
            };
            let cut = path.ends_with("/2020/02") && !broken && one_of(&self.cut);
            if cut && self.down_once_cut {
                self.broken.store(usize::MAX, Ordering::SeqCst);
            }
            let kept = if cut { body.len() / 2 } else { body.len() };
            let drip = self.drip;
            let chunks = futures_util::stream::unfold(
                body.as_bytes()[..kept]
                    .chunks(4)
                    .map(|chunk| Ok(chunk.to_vec()))
                    .chain(cut.then(|| Err(std::io::Error::other("connection reset by peer"))))
                    .collect::<Vec<std::io::Result<Vec<u8>>>>()
                    .into_iter(),
                move |mut left| async move {
                    let chunk = left.next()?;
                    tokio::time::sleep(drip).await;
                    Some((chunk.map(Into::into), left))
                },
            );
            Box::pin(async move {
                if broken {
                    return Err(NetError::Transport {
                        timeout: false,
                        message: "connection reset by peer".into(),
                    });
                }
                answer(url, 200, &[("content-type", "application/json")], chunks)
            })
        }
    }

    struct Served(Arc<Flaky>);

    impl Host for Served {
        fn log(&self, _: Level, _: &str, _: &str) {}
        fn emit(&self, _: CoreEvent) {}
        fn transport(&self) -> Option<Arc<dyn Transport>> {
            Some(Arc::clone(&self.0) as Arc<dyn Transport>)
        }
    }

    fn chesscom_over(flaky: &Arc<Flaky>) -> (Chesscom, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let host: Arc<dyn Host> = Arc::new(Served(Arc::clone(flaky)));
        let database = Arc::new(Database::new(
            Config::new(dir.path().to_path_buf()),
            Arc::clone(&host),
        ));
        let origin = Some("http://chess.test".into());
        let chesscom = Chesscom::new(database, host, origin, CancellationToken::new()).unwrap();
        (chesscom, dir)
    }

    async fn profile_over(broken: usize, drip: Duration) -> (Result<ChesscomPlayer>, usize) {
        let flaky = Arc::new(Flaky {
            broken: broken.into(),
            drip,
            ..Flaky::default()
        });
        let (chesscom, _dir) = chesscom_over(&flaky);
        let profile = chesscom.profile("alice").await;
        (profile, flaky.sent.load(Ordering::SeqCst))
    }

    async fn download_over(flaky: &Arc<Flaky>) -> (Result<()>, Vec<String>) {
        let (chesscom, _dir) = chesscom_over(flaky);
        let mut read = Vec::new();
        let result = chesscom
            .player_games("alice", None, &CancellationToken::new(), &mut |game| {
                read.push(game.pgn.clone());
                Ok(())
            })
            .await;
        (result, read)
    }

    #[tokio::test(start_paused = true)]
    async fn a_download_asks_again_for_a_month_cut_part_way_and_keeps_the_others() {
        let flaky = Arc::new(Flaky {
            cut: 3.into(),
            ..Flaky::default()
        });
        let (result, read) = download_over(&flaky).await;
        result.unwrap();
        assert_eq!(read, ["2020/01", "2020/02", "2020/03"], "each month once");
        assert_eq!(flaky.sent.load(Ordering::SeqCst), 4 + 3);
    }

    #[tokio::test(start_paused = true)]
    async fn a_download_whose_link_stays_down_ends_after_its_resends() {
        let flaky = Arc::new(Flaky {
            cut: 1.into(),
            down_once_cut: true,
            ..Flaky::default()
        });
        let (result, _) = download_over(&flaky).await;
        assert!(result.is_err());
        assert_eq!(
            flaky.sent.load(Ordering::SeqCst),
            3 + DOWNLOAD_RESENDS.len()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_accounts_sync_does_not_wait_for_a_link_lost_part_way() {
        let flaky = Arc::new(Flaky {
            cut: 1.into(),
            down_once_cut: true,
            ..Flaky::default()
        });
        let (chesscom, _dir) = chesscom_over(&flaky);
        assert!(chesscom.add("alice").await.is_err());
        assert_eq!(flaky.sent.load(Ordering::SeqCst), 4);
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_is_asked_again_when_its_connection_breaks() {
        let (profile, sent) = profile_over(2, Duration::ZERO).await;
        assert_eq!(profile.unwrap().username, "alice");
        assert_eq!(sent, 4);
        let (profile, sent) = profile_over(3, Duration::ZERO).await;
        assert!(profile.is_err());
        assert_eq!(sent, 3);
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_still_arriving_is_read_past_the_deadline() {
        let (profile, _) = profile_over(0, REQUEST_TIMEOUT / 2).await;
        assert_eq!(profile.unwrap().username, "alice");
        let (profile, _) = profile_over(0, REQUEST_TIMEOUT + Duration::from_secs(1)).await;
        assert!(profile.is_err());
    }
}
