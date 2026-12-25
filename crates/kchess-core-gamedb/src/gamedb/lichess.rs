use std::collections::HashSet;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest as _, Sha256};
use tokio_util::sync::CancellationToken;

use super::master::{Month, SILENCE, archive_months, fetch_text, installed, month_of};
use super::{GameDbService, Reporter, TREE_ROWS, import};
use crate::download;
use crate::usage::Meter;
use kchess_contracts::check::PgnPacking;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    DatabaseSource, GameDbImported, GameDbPhase as Phase, LichessArchive, LichessGames,
    LichessHeld, UsageKind,
};
use kchess_domain::perf::Speed;
use kchess_domain::time_control;

const PREFIX: &str = "lichess_db_standard_rated_";
const MAX_MONTH: u64 = 128 * 1024 * 1024 * 1024;
const SIZE_TIMEOUT: Duration = Duration::from_secs(30);
const CHUNKS_HELD_AHEAD: usize = 64;

const ID_PREFIX: &str = "lichess-";

pub(crate) fn id(min_rating: u32) -> String {
    format!("{ID_PREFIX}{min_rating}")
}

pub(crate) fn name(min_rating: u32) -> String {
    format!("Lichess {min_rating}+")
}

pub(crate) fn rating_of(id: &str) -> Option<u32> {
    id.strip_prefix(ID_PREFIX)?.parse().ok()
}

fn file_of(month: &str) -> String {
    format!("{PREFIX}{month}.pgn.zst")
}

pub(crate) fn strong(headers: &[u8], min_rating: u32) -> bool {
    let (mut white, mut black, mut speed_of, mut bot) = (None, None, None, false);
    for line in headers.split(|&b| b == b'\n') {
        let Some(line) = std::str::from_utf8(line).ok() else {
            continue;
        };
        let Some((key, value)) = line
            .trim()
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
            .and_then(|line| line.split_once(' '))
        else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        match key {
            "WhiteElo" => white = value.parse::<u32>().ok(),
            "BlackElo" => black = value.parse::<u32>().ok(),
            "TimeControl" => speed_of = time_control::speed_of(value),
            "WhiteTitle" | "BlackTitle" => bot |= value == "BOT",
            _ => {}
        }
    }
    let rated = |elo: Option<u32>| elo.is_some_and(|elo| elo >= min_rating);
    rated(white)
        && rated(black)
        && !bot
        && speed_of.is_some_and(|speed| !matches!(speed, Speed::UltraBullet | Speed::Bullet))
}

struct Arriving {
    receive: tokio::sync::mpsc::Receiver<io::Result<bytes::Bytes>>,
    chunk: bytes::Bytes,
}

impl Read for Arriving {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.chunk.is_empty() {
            match self.receive.blocking_recv() {
                Some(chunk) => self.chunk = chunk?,
                None => return Ok(0),
            }
        }
        let n = out.len().min(self.chunk.len());
        out[..n].copy_from_slice(&self.chunk.split_to(n));
        Ok(n)
    }
}

impl Seek for Arriving {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a download is read front to back",
        ))
    }
}

struct IndexingOnly {
    reporter: Reporter,
}

impl import::Watch for IndexingOnly {
    fn reading(&mut self, _: import::Count) {}

    fn indexing(&mut self, count: import::Count) {
        self.reporter.send(Phase::Indexing, count, true);
    }

    fn cancelled(&self) -> bool {
        self.reporter.cancel.is_cancelled()
    }
}

static WORDING: download::Wording = download::Wording {
    what: kchess_contracts::said::THE_LICHESS_GAMES,
    from: kchess_contracts::said::LICHESS,
};

impl GameDbService {
    pub async fn lichess_months(&self, archive: &str, meter: &dyn Meter) -> Result<LichessArchive> {
        let client = download::client(&*self.inner.host, Some(SILENCE))?;
        let cancel = CancellationToken::new();
        let usage = download::Usage {
            meter,
            kind: UsageKind::Database,
        };
        let list = format!("{archive}list.txt");
        let list = fetch_text(&client, &list, &cancel, usage, &WORDING).await?;
        let sums = format!("{archive}sha256sums.txt");
        let sums = fetch_text(&client, &sums, &cancel, usage, &WORDING).await?;
        let (months, _) = archive_months(&list, &sums, PREFIX);
        let mut held = Vec::new();
        for info in self.status().await?.databases {
            let Some(min_rating) = info.lichess_rating else {
                continue;
            };
            let files = self.inner.reader(&info.id)?.run(installed).await?;
            let mut months: Vec<String> = files
                .iter()
                .filter_map(|file| month_of(file, PREFIX).map(str::to_string))
                .collect();
            months.sort_unstable_by(|a, b| b.cmp(a));
            held.push(LichessHeld { min_rating, months });
        }
        held.sort_by_key(|held| held.min_rating);
        Ok(LichessArchive {
            months: months.into_iter().rev().map(|month| month.month).collect(),
            held,
        })
    }

    pub async fn lichess_size(
        &self,
        archive: &str,
        month: &str,
        meter: &dyn Meter,
    ) -> Result<Option<u64>> {
        let client = download::client(&*self.inner.host, Some(SILENCE))?;
        let url = format!("{archive}{}", file_of(month));
        let sent = client.head(&url).timeout(SIZE_TIMEOUT).send().await;
        meter.count("", UsageKind::Database, 1, 0);
        let response = sent.map_err(|cause| WORDING.network(&cause))?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(CoreError::new(
                kchess_contracts::said::lichess_has_no_games_for(month.to_string()),
            ));
        }
        if !response.status().is_success() {
            return Err(WORDING.status(response.status().as_u16()));
        }
        Ok(response
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok()?.parse().ok())
            .filter(|&bytes: &u64| bytes > 0))
    }

    pub async fn lichess_install(
        &self,
        archive: &str,
        request: LichessGames,
        meter: &dyn Meter,
    ) -> Result<GameDbImported> {
        let id = &id(request.min_rating);
        let request = &request;
        self.download_run("Lichess games download", id, |running| async move {
            self.bring_month(id, archive, request, meter, &running.cancel)
                .await
        })
        .await
    }

    async fn bring_month(
        &self,
        id: &str,
        archive: &str,
        request: &LichessGames,
        meter: &dyn Meter,
        cancel: &CancellationToken,
    ) -> Result<import::Count> {
        let inner = &self.inner;
        let name = name(request.min_rating);
        let client = download::client(&*self.inner.host, Some(SILENCE))?;
        let usage = download::Usage {
            meter,
            kind: UsageKind::Database,
        };
        let mut reporter = Reporter::new(&inner.host, id, cancel);
        reporter.send(Phase::Downloading, import::Count::default(), true);
        let list = format!("{archive}list.txt");
        let list = fetch_text(&client, &list, cancel, usage, &WORDING).await?;
        let sums = format!("{archive}sha256sums.txt");
        let sums = fetch_text(&client, &sums, cancel, usage, &WORDING).await?;
        let (months, _) = archive_months(&list, &sums, PREFIX);
        let file = inner.file(id);
        let held = if file.is_file() {
            inner.reader(id)?.run(installed).await?
        } else {
            HashSet::new()
        };
        let month = month_to_bring(&months, &held, request.month.as_deref(), &name)?;
        inner.make_dir()?;
        reporter.month = Some(month.month.clone());
        let url = format!("{archive}{}", month.file);
        let limits = download::Limits {
            max_bytes: MAX_MONTH,
            deadline: None,
        };
        let body = download::open(
            &client,
            || client.get(&url),
            limits,
            cancel,
            usage,
            &WORDING,
        )
        .await?;
        let total_bytes = body.total().unwrap_or(0);
        let (send, receive) = tokio::sync::mpsc::channel(CHUNKS_HELD_AHEAD);
        let kept = Arc::new(AtomicU64::new(0));
        let keep = strong_games(Arc::clone(&kept), request.min_rating);
        let input = import::Input {
            reader: Arriving {
                receive,
                chunk: bytes::Bytes::new(),
            },
            total_bytes,
            packing: PgnPacking::Zstd,
            label: Some(month.file.clone()),
            keep: Some(keep),
            entry: None,
        };
        let target = if file.is_file() {
            import::Target::Existing { file: file.clone() }
        } else {
            inner.new_target(id, name.clone(), DatabaseSource::Lichess, None)
        };
        let mut watch = IndexingOnly {
            reporter: Reporter::new(&inner.host, id, cancel),
        };
        watch.reporter.month = Some(month.month.clone());
        let (dir, host) = (inner.dir.clone(), Arc::clone(&inner.host));
        let reading = tokio::task::spawn_blocking(move || {
            let result = import::read_into(input, &target, &dir, TREE_ROWS, &mut watch);
            if let import::Target::New { file, .. } = &target
                && result.is_ok()
            {
                crate::store::restrict_database(file, host.as_ref(), "gamedb");
            }
            result
        });
        let downloading = pass_on(body, send, &mut reporter, &kept, total_bytes, &month);
        let (downloaded, read) = tokio::join!(downloading, reading);
        downloaded?;
        read.map_err(|_| CoreError::new(kchess_contracts::said::THE_IMPORT_STOPPED_TRY_AGAIN))?
    }
}

fn month_to_bring(
    months: &[Month],
    held: &HashSet<String>,
    wanted: Option<&str>,
    name: &str,
) -> Result<Month> {
    Ok(match wanted {
        Some(wanted) => {
            let month = months
                .iter()
                .find(|month| month.month == wanted)
                .ok_or_else(|| {
                    CoreError::new(kchess_contracts::said::lichess_has_no_games_for_yet(
                        wanted.to_string(),
                    ))
                })?;
            if held.contains(&month.file) {
                return Err(CoreError::new(kchess_contracts::said::already_has(
                    name.to_string(),
                    wanted.to_string(),
                )));
            }
            month
        }
        None => months
            .iter()
            .rev()
            .find(|month| !held.contains(&month.file))
            .ok_or_else(|| {
                CoreError::new(kchess_contracts::said::has_every_month(name.to_string()))
            })?,
    }
    .clone())
}

fn strong_games(kept: Arc<AtomicU64>, floor: u32) -> import::Keep {
    Box::new(move |headers| {
        let strong = strong(headers, floor);
        if strong {
            kept.fetch_add(1, Ordering::Relaxed);
        }
        strong
    })
}

async fn pass_on(
    mut body: download::Body<'_>,
    send: tokio::sync::mpsc::Sender<io::Result<bytes::Bytes>>,
    reporter: &mut Reporter,
    kept: &AtomicU64,
    total_bytes: u64,
    month: &Month,
) -> Result<()> {
    let mut hasher = Sha256::new();
    let mut count = import::Count {
        total_bytes,
        ..import::Count::default()
    };
    reporter.send(Phase::Downloading, count, true);
    loop {
        let next = tokio::select! {
            next = body.next() => next,
            () = send.closed() => return Ok(()),
        };
        let chunk = match next {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(error) => {
                send.send(Err(io::Error::other("the download failed")))
                    .await
                    .ok();
                return Err(error);
            }
        };
        hasher.update(&chunk);
        if send.send(Ok(chunk)).await.is_err() {
            return Ok(());
        }
        count.bytes = body.received();
        count.games = kept.load(Ordering::Relaxed);
        reporter.send(Phase::Downloading, count, false);
    }
    if kchess_delta::hex(&hasher.finalize()) != month.sha256 {
        send.send(Err(io::Error::other("the download is not the archive's")))
            .await
            .ok();
        return Err(CoreError::new(
            kchess_contracts::said::the_lichess_games_of_did_not_arrive(month.month.clone()),
        ));
    }
    Ok(())
}
