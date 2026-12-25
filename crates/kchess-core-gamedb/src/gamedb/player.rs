use std::fs::File;
use std::future::Future;
use std::io::{BufWriter, Write as _};
use std::path::PathBuf;

use sha2::{Digest as _, Sha256};
use tokio_util::sync::CancellationToken;

use super::{GameDbService, Reporter, import, schema};
use kchess_contracts::check::PgnPacking;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    DatabaseSource, GameDbImported, GameDbPhase as Phase, GameSite, PlayerGames, Speed,
};
use kchess_domain::calendar::{civil_from_days, days_from_civil};
use kchess_domain::chesscom::{ArchivedGame, Rules, TimeClass};

const LICHESS_SPEEDS: [Speed; 6] = [
    Speed::UltraBullet,
    Speed::Bullet,
    Speed::Blitz,
    Speed::Rapid,
    Speed::Classical,
    Speed::Correspondence,
];

pub(crate) fn id(site: GameSite, username: &str) -> String {
    let digest = Sha256::digest(format!("{}:{}", site.as_str(), username.to_lowercase()));
    format!("{}-{}", site.as_str(), &kchess_delta::hex(&digest)[..12])
}

pub(crate) fn name(site: GameSite, username: &str) -> String {
    let site = match site {
        GameSite::Lichess => "Lichess",
        GameSite::Chesscom => "Chess.com",
    };
    format!("{username} · {site}")
}

fn first_month(months: u32, now_ms: i64) -> (i64, i64) {
    let (year, month, _) = civil_from_days(now_ms.div_euclid(86_400_000)).unwrap_or((1970, 1, 1));
    let index = year * 12 + (month - 1) - (i64::from(months) - 1);
    (index.div_euclid(12), index.rem_euclid(12) + 1)
}

pub fn lichess_query(request: &PlayerGames, now_ms: i64) -> Vec<(&'static str, String)> {
    let speeds = request.speeds.as_deref().unwrap_or(&LICHESS_SPEEDS);
    let speeds: Vec<&str> = speeds.iter().map(|speed| speed.as_str()).collect();
    let mut query = vec![
        ("perfType", speeds.join(",")),
        ("moves", "true".to_string()),
        ("tags", "true".to_string()),
        ("opening", "true".to_string()),
        ("clocks", "true".to_string()),
        ("evals", "true".to_string()),
        ("literate", "false".to_string()),
    ];
    if request.rated {
        query.push(("rated", "true".to_string()));
    }
    if let Some(months) = request.months {
        let (year, month) = first_month(months, now_ms);
        let since = days_from_civil(year, month, 1).unwrap_or(0) * 86_400_000;
        query.push(("since", since.to_string()));
    }
    query
}

pub fn chesscom_from(request: &PlayerGames, now_ms: i64) -> Option<String> {
    let (year, month) = first_month(request.months?, now_ms);
    Some(format!("{year:04}/{month:02}"))
}

pub fn chesscom_keeps(request: &PlayerGames, game: &ArchivedGame) -> bool {
    if game.rules != Rules::Chess || game.pgn.trim().is_empty() {
        return false;
    }
    if request.rated && !game.rated {
        return false;
    }
    let Some(speeds) = &request.speeds else {
        return true;
    };
    let matching: &[Speed] = match game.time_class {
        TimeClass::Bullet => &[Speed::UltraBullet, Speed::Bullet],
        TimeClass::Blitz => &[Speed::Blitz],
        TimeClass::Rapid => &[Speed::Rapid, Speed::Classical],
        TimeClass::Daily => &[Speed::Correspondence],
        TimeClass::Other => &[],
    };
    matching.iter().any(|speed| speeds.contains(speed))
}

pub struct Sink {
    file: BufWriter<File>,
    reporter: Reporter,
    count: import::Count,
    last_piece_end: Vec<u8>,
}

const GAME_START: &[u8] = b"[Event ";

impl Sink {
    pub(super) fn new(file: File, reporter: Reporter) -> Sink {
        Sink {
            file: BufWriter::new(file),
            reporter,
            count: import::Count::default(),
            last_piece_end: b"\n".to_vec(),
        }
    }

    pub(super) fn saved(cause: std::io::Error) -> CoreError {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_SAVE_THE_PLAYERS_GAMES,
            cause,
        )
    }

    pub fn pgn(&mut self, text: &str) -> Result<()> {
        self.file.write_all(text.as_bytes()).map_err(Self::saved)?;
        self.file.flush().map_err(Self::saved)?;
        let mut seen = std::mem::take(&mut self.last_piece_end);
        seen.extend_from_slice(text.as_bytes());
        let starts = seen
            .windows(GAME_START.len() + 1)
            .filter(|window| window[0] == b'\n' && &window[1..] == GAME_START)
            .count();
        self.count.games += starts as u64;
        let keep = seen.len().min(GAME_START.len());
        self.last_piece_end = seen.split_off(seen.len() - keep);
        self.count.bytes += text.len() as u64;
        self.reporter.send(Phase::Downloading, self.count, false);
        Ok(())
    }

    pub fn game(&mut self, pgn: &str) -> Result<()> {
        let pgn = pgn.trim();
        for piece in [pgn.as_bytes(), b"\n\n"] {
            self.file.write_all(piece).map_err(Self::saved)?;
        }
        self.count.games += 1;
        self.count.bytes += pgn.len() as u64 + 2;
        self.reporter.send(Phase::Downloading, self.count, false);
        Ok(())
    }

    pub fn cancel(&self) -> CancellationToken {
        self.reporter.cancel.clone()
    }

    pub(super) fn finish(self) -> Result<(u64, Reporter)> {
        let Sink {
            file,
            reporter,
            count,
            ..
        } = self;
        let file = file.into_inner().map_err(|e| Self::saved(e.into_error()))?;
        file.sync_all().map_err(Self::saved)?;
        Ok((count.games, reporter))
    }
}

pub(super) struct Partial(pub(super) PathBuf);

impl Drop for Partial {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

impl GameDbService {
    pub async fn player_install<F, Fut>(
        &self,
        request: PlayerGames,
        fetch: F,
    ) -> Result<GameDbImported>
    where
        F: FnOnce(Sink) -> Fut,
        Fut: Future<Output = Result<Sink>>,
    {
        let id = &id(request.site, &request.username);
        let request = &request;
        self.download_run("player download", id, |running| async move {
            self.bring_player(id, request, &running.cancel, fetch).await
        })
        .await
    }

    async fn bring_player<F, Fut>(
        &self,
        id: &str,
        request: &PlayerGames,
        cancel: &CancellationToken,
        fetch: F,
    ) -> Result<import::Count>
    where
        F: FnOnce(Sink) -> Fut,
        Fut: Future<Output = Result<Sink>>,
    {
        let inner = &self.inner;
        inner.make_dir()?;
        let partial = Partial(inner.dir.join(format!("{id}.pgn.partial")));
        let file = File::create(&partial.0).map_err(Sink::saved)?;
        let mut reporter = Reporter::new(&inner.host, id, cancel);
        reporter.send(Phase::Downloading, import::Count::default(), true);
        let fetched = fetch(Sink::new(file, reporter)).await;
        if cancel.is_cancelled() {
            return Err(super::cancelled());
        }
        let sink = fetched?;
        let (games, mut reporter) = sink.finish()?;
        if games == 0 {
            return Err(CoreError::new(
                kchess_contracts::said::has_no_games_that_match(request.username.clone()),
            ));
        }
        let file = inner.file(id);
        let target = if file.is_file() {
            import::Target::Replace { file: file.clone() }
        } else {
            inner.new_target(
                id,
                name(request.site, &request.username),
                DatabaseSource::Player,
                None,
            )
        };
        reporter.send(Phase::Reading, import::Count::default(), true);
        let (path, label) = (
            partial.0.clone(),
            format!("{}:{}", request.site.as_str(), request.username),
        );
        let count = inner
            .run_import(target, PgnPacking::Plain, reporter, move || {
                import::Source::downloaded(&path, &label)
            })
            .await?;
        drop(partial);
        let kept = request.clone();
        tokio::task::spawn_blocking(move || {
            let db = schema::open_write(&file)?;
            schema::set_player(&db, &kept)
        })
        .await
        .map_err(|_| {
            CoreError::new(kchess_contracts::said::GAME_DATABASE_STOPPED_RETRY_THE_OPERATION)
        })??;
        inner.listed.forget();
        Ok(count)
    }
}
