use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;
use tokio::time::Instant;

use rusqlite::Connection;
use sha2::{Digest as _, Sha256};
use tokio::io::AsyncWriteExt as _;
use tokio_util::sync::CancellationToken;

use super::{GameDbService, Reporter, Running, import};
use crate::download;
use crate::host::Level;
use crate::store::sql::Sql as _;
use crate::usage::Meter;
use kchess_contracts::check::PgnPacking;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{DatabaseSource, GameDbImported, GameDbPhase as Phase, UsageKind};

pub(crate) const ID: &str = "master";
pub(crate) const NAME: &str = "Broadcast games";
pub(crate) const ATTRIBUTION: &str = "Lichess broadcast games, database.lichess.org, CC BY-SA 4.0";

pub(super) const SILENCE: Duration = Duration::from_secs(60);
const MAX_MONTH: u64 = 1024 * 1024 * 1024;
const MAX_INDEX: u64 = 1024 * 1024;
const INDEX_TIMEOUT: Duration = Duration::from_secs(60);

const PREFIX: &str = "lichess_db_broadcast_";
const SUFFIX: &str = ".pgn.zst";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Month {
    pub month: String,
    pub file: String,
    pub sha256: String,
}

pub(super) fn month_of<'a>(file: &'a str, prefix: &str) -> Option<&'a str> {
    let month = file.strip_prefix(prefix)?.strip_suffix(SUFFIX)?;
    let bytes = month.as_bytes();
    let valid = bytes.len() == 7
        && bytes[4] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(at, b)| at == 4 || b.is_ascii_digit())
        && matches!(month[5..].parse::<u8>(), Ok(1..=12));
    valid.then_some(month)
}

pub(crate) fn months(list: &str, sums: &str) -> (Vec<Month>, usize) {
    archive_months(list, sums, PREFIX)
}

pub(super) fn archive_months(list: &str, sums: &str, prefix: &str) -> (Vec<Month>, usize) {
    let digests: HashMap<&str, &str> = sums
        .lines()
        .filter_map(|line| {
            let (digest, file) = line.trim().split_once(char::is_whitespace)?;
            let file = file.trim_start().trim_start_matches('*');
            let valid = digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit());
            valid.then_some((file, digest))
        })
        .collect();
    let mut months = BTreeMap::new();
    let mut unchecked = HashSet::new();
    for line in list.lines() {
        let file = line.trim().rsplit('/').next().unwrap_or_default();
        let Some(month) = month_of(file, prefix) else {
            continue;
        };
        let Some(digest) = digests.get(file) else {
            unchecked.insert(file);
            continue;
        };
        months.insert(
            month.to_string(),
            Month {
                month: month.to_string(),
                file: file.to_string(),
                sha256: digest.to_ascii_lowercase(),
            },
        );
    }
    (months.into_values().collect(), unchecked.len())
}

pub(super) fn installed(db: &Connection) -> Result<HashSet<String>> {
    let mut statement = db
        .prepare("SELECT file FROM imports WHERE finished_at IS NOT NULL AND file IS NOT NULL")
        .sql()?;
    let files = statement
        .query_map([], |row| row.get::<_, String>(0))
        .sql()?
        .collect::<rusqlite::Result<HashSet<String>>>()
        .sql()?;
    Ok(files)
}

static WORDING: download::Wording = download::Wording {
    what: kchess_contracts::said::THE_BROADCAST_GAMES,
    from: kchess_contracts::said::LICHESS,
};

pub(super) struct Partial(pub PathBuf);

impl Drop for Partial {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

pub(super) async fn fetch_text(
    client: &crate::net::Http,
    url: &str,
    cancel: &CancellationToken,
    usage: download::Usage<'_>,
    wording: &download::Wording,
) -> Result<String> {
    let limits = download::Limits {
        max_bytes: MAX_INDEX,
        deadline: Some(Instant::now() + INDEX_TIMEOUT),
    };
    let body = download::open(client, || client.get(url), limits, cancel, usage, wording)
        .await?
        .bytes()
        .await?;
    String::from_utf8(body)
        .map_err(|_| CoreError::new(kchess_contracts::said::LICHESSS_LIST_OF_GAMES_COULD_NOT_BE))
}

pub(super) async fn fetch_file(
    client: &crate::net::Http,
    url: &str,
    path: &std::path::Path,
    expected: &Expected<'_>,
    cancel: &CancellationToken,
    usage: download::Usage<'_>,
    reporter: &mut Reporter,
) -> Result<()> {
    let staging =
        |cause| CoreError::caused_by(kchess_contracts::said::COULD_NOT_SAVE_THE_DOWNLOAD, cause);
    let limits = download::Limits {
        max_bytes: expected.max_bytes,
        deadline: None,
    };
    let mut body = download::open(
        client,
        || client.get(url),
        limits,
        cancel,
        usage,
        expected.wording,
    )
    .await?;
    let mut count = import::Count {
        total_bytes: body.total().unwrap_or(0),
        ..import::Count::default()
    };
    reporter.send(Phase::Downloading, count, true);
    let mut file = tokio::fs::File::create(path).await.map_err(staging)?;
    let mut hasher = Sha256::new();
    let received: Result<()> = async {
        while let Some(chunk) = body.next().await? {
            hasher.update(&chunk);
            file.write_all(&chunk).await.map_err(staging)?;
            count.bytes = body.received();
            reporter.send(Phase::Downloading, count, false);
        }
        Ok(())
    }
    .await;
    let flushed = file.flush().await.map_err(staging);
    drop(file);
    received?;
    flushed?;
    if kchess_delta::hex(&hasher.finalize()) != expected.sha256 {
        return Err(CoreError::new(expected.broken.clone()));
    }
    Ok(())
}

pub(super) struct Expected<'a> {
    pub sha256: &'a str,
    pub max_bytes: u64,
    pub wording: &'a download::Wording,
    pub broken: kchess_contracts::said::Said,
}

impl GameDbService {
    pub async fn master_install(
        &self,
        archive: &str,
        keep: Option<u32>,
        meter: &dyn Meter,
    ) -> Result<GameDbImported> {
        self.download_run("broadcast games download", ID, |running| async move {
            self.bring_months(archive, keep, meter, &running).await
        })
        .await
    }

    async fn bring_months(
        &self,
        archive: &str,
        keep: Option<u32>,
        meter: &dyn Meter,
        running: &Running,
    ) -> Result<import::Count> {
        let inner = &self.inner;
        let cancel = &running.cancel;
        let client = download::client(&*self.inner.host, Some(SILENCE))?;
        let usage = download::Usage {
            meter,
            kind: UsageKind::Database,
        };
        let list = format!("{archive}list.txt");
        let list = fetch_text(&client, &list, cancel, usage, &WORDING).await?;
        let sums = format!("{archive}sha256sums.txt");
        let sums = fetch_text(&client, &sums, cancel, usage, &WORDING).await?;
        let (mut months, unchecked) = months(&list, &sums);
        if unchecked > 0 {
            inner.host.log(
                Level::Warn,
                "gamedb",
                &format!("{unchecked} month(s) of broadcast games have no checksum yet; left out"),
            );
        }
        if let Some(keep) = keep {
            let older = months.len().saturating_sub(keep as usize);
            months.drain(..older);
        }
        if months.is_empty() {
            return Err(CoreError::new(
                kchess_contracts::said::LICHESS_LISTS_NO_BROADCAST_GAMES_TO_DOWNLOAD,
            ));
        }
        let file = inner.file(ID);
        let held = if file.is_file() {
            inner.reader(ID)?.run(installed).await?
        } else {
            HashSet::new()
        };
        inner.make_dir()?;
        let mut total = import::Count::default();
        for month in months.into_iter().filter(|m| !held.contains(&m.file)) {
            let partial = Partial(
                inner
                    .dir
                    .join(format!("{ID}-{}{SUFFIX}.partial", month.month)),
            );
            let mut reporter = Reporter::new(&inner.host, ID, cancel);
            reporter.earlier = total;
            reporter.month = Some(month.month.clone());
            let url = format!("{archive}{}", month.file);
            let expected = Expected {
                sha256: &month.sha256,
                max_bytes: MAX_MONTH,
                wording: &WORDING,
                broken: kchess_contracts::said::the_broadcast_games_of_did_not_arrive(
                    month.month.clone(),
                ),
            };
            fetch_file(
                &client,
                &url,
                &partial.0,
                &expected,
                cancel,
                usage,
                &mut reporter,
            )
            .await?;
            let target = if file.is_file() {
                import::Target::Existing { file: file.clone() }
            } else {
                inner.new_target(
                    ID,
                    NAME.to_string(),
                    DatabaseSource::Master,
                    Some(ATTRIBUTION.to_string()),
                )
            };
            reporter.send(Phase::Reading, import::Count::default(), true);
            let (path, name) = (partial.0.clone(), month.file.clone());
            let count = inner
                .run_import(target, PgnPacking::Zstd, reporter, move || {
                    import::Source::downloaded(&path, &name)
                })
                .await?;
            drop(partial);
            total.games += count.games;
            total.skipped += count.skipped;
        }
        Ok(total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_archive_lists_its_months_by_name_with_their_digests() {
        let digest = |c: char| c.to_string().repeat(64);
        let list = "https://database.lichess.org/broadcast/lichess_db_broadcast_2026-10.pgn.zst\n\
            https://elsewhere.example/lichess_db_broadcast_2026-09.pgn.zst\n\
            lichess_db_broadcast_2026-08.pgn.zst\n\
            https://database.lichess.org/broadcast/lichess_db_broadcast_2026-13.pgn.zst\n\
            https://database.lichess.org/broadcast/notes.txt\n\
            https://database.lichess.org/broadcast/lichess_db_broadcast_2026-07.pgn.zst";
        let sums = format!(
            "{}  lichess_db_broadcast_2026-10.pgn.zst\n{} *lichess_db_broadcast_2026-09.pgn.zst\n\
             {}  lichess_db_broadcast_2026-08.pgn.zst\nnot-a-digest  lichess_db_broadcast_2026-07.pgn.zst\n",
            digest('a'),
            digest('B'),
            digest('c'),
        );
        let (months, unchecked) = months(list, &sums);
        let named: Vec<(&str, &str)> = months
            .iter()
            .map(|m| (m.month.as_str(), m.file.as_str()))
            .collect();
        assert_eq!(
            named,
            [
                ("2026-08", "lichess_db_broadcast_2026-08.pgn.zst"),
                ("2026-09", "lichess_db_broadcast_2026-09.pgn.zst"),
                ("2026-10", "lichess_db_broadcast_2026-10.pgn.zst"),
            ]
        );
        assert_eq!(months[1].sha256, digest('b'));
        assert_eq!(unchecked, 1);
    }
}
