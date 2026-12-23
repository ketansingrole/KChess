use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt as _;
use kchess_contracts::types::{
    LookupMove, PositionLookup, PositionLookupKind, SavedLookup, TablebaseCategory, TablebasePhase,
    TablebaseProgress, TablebaseStatus, UsageKind,
};
use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::{CastlingMode, Chess, Position as _};
use shakmaty_syzygy::{AmbiguousWdl, SyzygyError, Tablebase};
use tokio_util::sync::CancellationToken;

use crate::download;
use crate::host::{Host, Level};
use crate::pinned_file::{self, PinnedFile};
use crate::tasks::lock;
use kchess_contracts::error::{CoreError, Result};
use kchess_core_base::meter::Meter;

pub mod slips;

pub use kchess_upstream::tablebases::FILES;
pub const PIECES: u32 = 5;
const PARALLEL: usize = 4;
const SILENCE: Duration = Duration::from_secs(60);
const REPORT_EVERY: u64 = 2 * 1024 * 1024;

const RUNNING: kchess_contracts::said::Said =
    kchess_contracts::said::THE_TABLEBASES_ARE_ALREADY_DOWNLOADING;
const DOWNLOADING: kchess_contracts::said::Said =
    kchess_contracts::said::THE_TABLEBASES_ARE_STILL_DOWNLOADING;
const CLOSING: kchess_contracts::said::Said = kchess_contracts::said::KCHESS_IS_CLOSING;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableFile {
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
}

impl TableFile {
    fn url(&self, base: &str) -> String {
        let folder = if self.name.ends_with(".rtbz") {
            "3-4-5-dtz"
        } else {
            "3-4-5-wdl"
        };
        format!("{}/{folder}/{}", base.trim_end_matches('/'), self.name)
    }
}

pub fn parse_files(text: &str) -> Result<Vec<TableFile>> {
    let refused = |line: &str| {
        CoreError::new(kchess_contracts::said::unreadable_tablebase_list_line(
            line.to_string(),
        ))
    };
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut parts = line.split_whitespace();
            let (Some(name), Some(bytes), Some(sha256), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                return Err(refused(line));
            };
            let plain = !name.is_empty()
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
                && (name.ends_with(".rtbw") || name.ends_with(".rtbz"));
            let hex = sha256.len() == 64 && sha256.chars().all(|c| c.is_ascii_hexdigit());
            match (plain, hex, bytes.parse::<u64>()) {
                (true, true, Ok(bytes)) => Ok(TableFile {
                    name: name.to_string(),
                    bytes,
                    sha256: sha256.to_ascii_lowercase(),
                }),
                _ => Err(refused(line)),
            }
        })
        .collect()
}

pub fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("tablebases")
}

#[derive(Default)]
struct State {
    running: Option<CancellationToken>,
    tables: Option<Arc<Tablebase<Chess>>>,
}

struct Inner {
    host: Arc<dyn Host>,
    meter: Arc<dyn Meter>,
    directory: PathBuf,
    base: String,
    files: Vec<TableFile>,
    state: Mutex<State>,
    downloading: tokio::sync::Mutex<()>,
    closing: CancellationToken,
}

#[derive(Clone)]
pub struct Tablebases {
    inner: Arc<Inner>,
}

impl Tablebases {
    pub fn new(
        host: Arc<dyn Host>,
        meter: Arc<dyn Meter>,
        directory: PathBuf,
        base: String,
        files: Vec<TableFile>,
    ) -> Tablebases {
        Tablebases {
            inner: Arc::new(Inner {
                host,
                meter,
                directory,
                base,
                files,
                state: Mutex::new(State::default()),
                downloading: tokio::sync::Mutex::new(()),
                closing: CancellationToken::new(),
            }),
        }
    }

    async fn present(&self) -> Vec<bool> {
        let (directory, files) = (self.inner.directory.clone(), self.inner.files.clone());
        tokio::task::spawn_blocking(move || {
            files
                .iter()
                .map(|file| {
                    std::fs::metadata(directory.join(&file.name))
                        .is_ok_and(|meta| meta.is_file() && meta.len() == file.bytes)
                })
                .collect()
        })
        .await
        .unwrap_or_default()
    }

    pub async fn status(&self) -> TablebaseStatus {
        let present = self.present().await;
        let files = &self.inner.files;
        let kept = || files.iter().zip(&present).filter(|(_, here)| **here);
        TablebaseStatus {
            installed: !files.is_empty() && present.iter().all(|here| *here),
            files: kept().count() as u32,
            total_files: files.len() as u32,
            bytes: kept().map(|(file, _)| file.bytes).sum(),
            total_bytes: files.iter().map(|file| file.bytes).sum(),
            pieces: PIECES,
            busy: lock(&self.inner.state).running.is_some(),
        }
    }

    pub async fn install(
        &self,
        report: impl Fn(TablebaseProgress) + Send + Sync + 'static,
    ) -> Result<TablebaseStatus> {
        let Ok(_held) = self.inner.downloading.try_lock() else {
            return Err(CoreError::new(RUNNING));
        };
        let token = {
            let mut state = lock(&self.inner.state);
            if self.inner.closing.is_cancelled() {
                return Err(CoreError::new(CLOSING));
            }
            let token = self.inner.closing.child_token();
            state.running = Some(token.clone());
            token
        };
        let _ended = crate::tasks::on_drop(|| {
            let mut state = lock(&self.inner.state);
            state.running = None;
            state.tables = None;
        });
        let report = Arc::new(report);
        let outcome = self.download(&token, Arc::clone(&report)).await;
        self.remove_parts().await;
        let status = TablebaseStatus {
            busy: false,
            ..self.status().await
        };
        let progress = |phase, message| TablebaseProgress {
            phase,
            received: status.bytes,
            total: status.total_bytes,
            message,
        };
        match outcome {
            Ok(()) => {
                report(progress(TablebasePhase::Done, None));
                Ok(status)
            }
            Err(_) if token.is_cancelled() => {
                report(progress(TablebasePhase::Cancelled, None));
                Ok(status)
            }
            Err(cause) => {
                self.inner.host.log(
                    Level::Warn,
                    "tablebase",
                    &format!("The tablebase download failed: {}", cause.message),
                );
                report(progress(TablebasePhase::Failed, Some(cause.said.clone())));
                Err(cause)
            }
        }
    }

    pub fn cancel(&self) {
        if let Some(token) = &lock(&self.inner.state).running {
            token.cancel();
        }
    }

    pub async fn shutdown(&self) {
        self.inner.closing.cancel();
        let _ended = self.inner.downloading.lock().await;
    }

    pub async fn delete(&self) -> Result<TablebaseStatus> {
        {
            let mut state = lock(&self.inner.state);
            if state.running.is_some() {
                return Err(CoreError::new(DOWNLOADING));
            }
            state.tables = None;
        }
        match tokio::fs::remove_dir_all(&self.inner.directory).await {
            Ok(()) => {}
            Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => {}
            Err(cause) => {
                return Err(CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_DELETE_THE_TABLEBASES,
                    cause,
                ));
            }
        }
        Ok(self.status().await)
    }

    async fn remove_parts(&self) {
        let Ok(mut entries) = tokio::fs::read_dir(&self.inner.directory).await else {
            return;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry.file_name().to_string_lossy().ends_with(".part")
                && let Err(cause) = tokio::fs::remove_file(entry.path()).await
            {
                self.inner.host.log(
                    Level::Warn,
                    "tablebase",
                    &format!("Could not remove an unfinished tablebase file: {cause}"),
                );
            }
        }
    }

    async fn download(
        &self,
        token: &CancellationToken,
        report: Arc<impl Fn(TablebaseProgress) + Send + Sync + 'static>,
    ) -> Result<()> {
        let directory = &self.inner.directory;
        tokio::fs::create_dir_all(directory)
            .await
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_CREATE_THE_TABLEBASES_FOLDER,
                    cause,
                )
            })?;
        let present = self.present().await;
        let total: u64 = self.inner.files.iter().map(|file| file.bytes).sum();
        let mut received = 0;
        let mut missing = Vec::new();
        for (file, here) in self.inner.files.iter().zip(present) {
            if here {
                received += file.bytes;
            } else {
                missing.push(file.clone());
            }
        }
        let received = AtomicU64::new(received);
        let reported = AtomicU64::new(0);
        let tell = |more: u64| {
            let now = received.fetch_add(more, Ordering::Relaxed) + more;
            let step = now / REPORT_EVERY;
            if reported.fetch_max(step, Ordering::Relaxed) < step {
                report(TablebaseProgress {
                    phase: TablebasePhase::Downloading,
                    received: now,
                    total,
                    message: None,
                });
            }
        };
        report(TablebaseProgress {
            phase: TablebasePhase::Downloading,
            received: received.load(Ordering::Relaxed),
            total,
            message: None,
        });
        let client = download::client(&*self.inner.host, Some(SILENCE))?;
        let mut fetches = futures_util::stream::iter(missing)
            .map(|file| self.fetch(&client, file, token, &tell))
            .buffer_unordered(PARALLEL);
        let mut first = None;
        while let Some(fetched) = fetches.next().await {
            if let Err(cause) = fetched {
                first.get_or_insert(cause);
            }
        }
        first.map_or(Ok(()), Err)
    }

    async fn fetch(
        &self,
        client: &crate::net::Http,
        file: TableFile,
        token: &CancellationToken,
        tell: &(impl Fn(u64) + Sync),
    ) -> Result<()> {
        let fetching = pinned_file::Fetching {
            client,
            usage: download::Usage {
                meter: &*self.inner.meter,
                kind: UsageKind::Analysis,
            },
            token,
            words: &WORDS,
        };
        let pinned = PinnedFile {
            name: &file.name,
            url: &file.url(&self.inner.base),
            bytes: file.bytes,
            sha256: &file.sha256,
        };
        pinned_file::fetch(fetching, &pinned, &self.inner.directory, tell).await
    }

    pub fn tables(&self) -> Option<Arc<Tablebase<Chess>>> {
        let mut state = lock(&self.inner.state);
        if let Some(tables) = &state.tables {
            return Some(Arc::clone(tables));
        }
        let mut tables = Tablebase::new();
        let added = tables.add_directory(&self.inner.directory).unwrap_or(0);
        if added == 0 {
            return None;
        }
        let tables = Arc::new(tables);
        state.tables = Some(Arc::clone(&tables));
        Some(tables)
    }

    pub async fn lookup(&self, fen: &str, now: i64) -> Option<PositionLookup> {
        let pos: Chess = fen
            .parse::<Fen>()
            .ok()?
            .into_position(CastlingMode::Standard)
            .ok()?;
        if !kchess_domain::position::tablebase_covers(&pos, PIECES as usize) {
            return None;
        }
        let fen = fen.to_string();
        let this = self.clone();
        let saved = tokio::task::spawn_blocking(move || {
            let tables = this.tables()?;
            match probe(&tables, &pos, &fen, now) {
                Ok(saved) => Some(saved),
                Err(SyzygyError::MissingTable { .. }) => None,
                Err(cause) => {
                    this.inner.host.log(
                        Level::Warn,
                        "tablebase",
                        &format!("A tablebase probe failed: {cause}"),
                    );
                    None
                }
            }
        })
        .await
        .ok()??;
        Some(PositionLookup {
            saved,
            cached: false,
            stale: false,
            message: None,
        })
    }
}

static WORDS: pinned_file::Words = pinned_file::Words {
    download: download::Wording {
        what: kchess_contracts::said::THE_TABLEBASES,
        from: kchess_contracts::said::LICHESS,
    },
    not_saved: kchess_contracts::said::COULD_NOT_SAVE_A_TABLEBASE_FILE,
    not_kept: kchess_contracts::said::COULD_NOT_KEEP_A_TABLEBASE_FILE,
    mismatch: kchess_contracts::said::A_TABLEBASE_FILE_DID_NOT_DOWNLOAD_CORRECTLY,
};

fn category(wdl: AmbiguousWdl) -> TablebaseCategory {
    match wdl {
        AmbiguousWdl::Win => TablebaseCategory::Win,
        AmbiguousWdl::MaybeWin => TablebaseCategory::MaybeWin,
        AmbiguousWdl::CursedWin => TablebaseCategory::CursedWin,
        AmbiguousWdl::Draw => TablebaseCategory::Draw,
        AmbiguousWdl::BlessedLoss => TablebaseCategory::BlessedLoss,
        AmbiguousWdl::MaybeLoss => TablebaseCategory::MaybeLoss,
        AmbiguousWdl::Loss => TablebaseCategory::Loss,
    }
}

fn judged(
    tables: &Tablebase<Chess>,
    pos: &Chess,
) -> std::result::Result<(AmbiguousWdl, i64), SyzygyError> {
    if pos.is_checkmate() {
        return Ok((AmbiguousWdl::Loss, 0));
    }
    if pos.is_stalemate() || pos.is_insufficient_material() {
        return Ok((AmbiguousWdl::Draw, 0));
    }
    let dtz = tables.probe_dtz(pos)?;
    let wdl = AmbiguousWdl::from_dtz_and_halfmoves(dtz, pos.halfmoves());
    Ok((wdl, i64::from(dtz.ignore_rounding().0)))
}

pub(crate) fn outcome(
    tables: &Tablebase<Chess>,
    pos: &Chess,
) -> std::result::Result<Option<i8>, SyzygyError> {
    if !kchess_domain::position::tablebase_covers(pos, PIECES as usize) {
        return Ok(None);
    }
    let wdl = match judged(tables, pos) {
        Ok((wdl, _)) => wdl,
        Err(SyzygyError::MissingTable { .. }) => return Ok(None),
        Err(cause) => return Err(cause),
    };
    Ok(Some(match wdl {
        AmbiguousWdl::Win => 2,
        AmbiguousWdl::MaybeWin => 1,
        AmbiguousWdl::CursedWin | AmbiguousWdl::Draw | AmbiguousWdl::BlessedLoss => 0,
        AmbiguousWdl::MaybeLoss => -1,
        AmbiguousWdl::Loss => -2,
    }))
}

pub fn verdict(
    tables: &Tablebase<Chess>,
    fen: &str,
) -> std::result::Result<Option<(i8, Option<String>)>, SyzygyError> {
    let Some(pos) = fen
        .parse::<Fen>()
        .ok()
        .and_then(|fen| fen.into_position::<Chess>(CastlingMode::Standard).ok())
    else {
        return Ok(None);
    };
    let Some(outcome) = outcome(tables, &pos)?.filter(|outcome| outcome.abs() != 1) else {
        return Ok(None);
    };
    let lookup = probe(tables, &pos, fen, 0)?;
    Ok(Some((
        outcome,
        lookup.moves.into_iter().next().map(|best| best.uci),
    )))
}

fn rank(wdl: AmbiguousWdl) -> u8 {
    match wdl {
        AmbiguousWdl::Loss => 0,
        AmbiguousWdl::MaybeLoss => 1,
        AmbiguousWdl::BlessedLoss => 2,
        AmbiguousWdl::Draw => 3,
        AmbiguousWdl::CursedWin => 4,
        AmbiguousWdl::MaybeWin => 5,
        AmbiguousWdl::Win => 6,
    }
}

fn probe(
    tables: &Tablebase<Chess>,
    pos: &Chess,
    fen: &str,
    now: i64,
) -> std::result::Result<SavedLookup, SyzygyError> {
    let (wdl, dtz) = judged(tables, pos)?;
    let mut moves = Vec::new();
    for m in pos.legal_moves() {
        let mut after = pos.clone();
        let san = SanPlus::from_move_and_play_unchecked(&mut after, m);
        let (theirs, their_dtz) = judged(tables, &after)?;
        let key = (
            rank(theirs),
            !after.is_checkmate(),
            !(theirs.signum() < 0 && m.is_zeroing()),
            std::cmp::Reverse(their_dtz),
            san.to_string(),
        );
        moves.push((
            key,
            LookupMove {
                uci: m.to_uci(CastlingMode::Standard).to_string(),
                san: san.to_string(),
                category: Some(category(theirs)),
                dtz: Some(Some(their_dtz)),
                ..LookupMove::default()
            },
        ));
    }
    moves.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(SavedLookup {
        kind: PositionLookupKind::Tablebase,
        fen: fen.to_string(),
        fetched_at: now,
        total: None,
        opening: None,
        category: Some(category(wdl)),
        dtz: Some(Some(dtz)),
        games: None,
        moves: moves.into_iter().map(|(_, entry)| entry).collect(),
    })
}

#[cfg(test)]
mod tests;
