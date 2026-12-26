use std::time::Duration;
use tokio::time::Instant;

use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use super::master::{Expected, Partial, SILENCE, fetch_file, installed};
use super::{GameDbService, Reporter, Running, import};
use crate::download;
use crate::usage::Meter;
use kchess_contracts::check::PgnPacking;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{DatabaseSource, GameDbImported, GameDbPhase as Phase, UsageKind};

pub(crate) const ID: &str = "tcec";
pub(crate) const NAME: &str = "TCEC engine games";
pub(crate) const ATTRIBUTION: &str = "TCEC games, tcec-chess.com, CC BY-SA 3.0";
pub(crate) const ASSET: &str = crate::sources::TCEC_ASSET;
const STANDARD_COMPETITIONS_ENTRY: &str = "TCEC-everything-compet-traditional.pgn";
const MAX_ASSET: u64 = 512 * 1024 * 1024;
const MAX_RELEASE: u64 = 1024 * 1024;
const RELEASE_TIMEOUT: Duration = Duration::from_secs(60);

static WORDING: download::Wording = download::Wording {
    what: kchess_contracts::said::THE_ENGINE_GAMES,
    from: kchess_contracts::said::GITHUB,
};

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct Latest {
    tag: String,
    sha256: String,
}

fn latest(text: &str) -> Result<Latest> {
    let release: Release = serde_json::from_str(text).map_err(|_| {
        CoreError::new(kchess_contracts::said::GITHUBS_LIST_OF_ENGINE_GAMES_COULD_NOT)
    })?;
    let tag = release.tag_name;
    if !is_plain_name(&tag) {
        return Err(CoreError::new(
            kchess_contracts::said::GITHUBS_LIST_OF_ENGINE_GAMES_COULD_NOT,
        ));
    }
    let sha256 = release
        .assets
        .iter()
        .find(|asset| asset.name == ASSET)
        .and_then(|asset| asset.digest.as_deref()?.strip_prefix("sha256:"))
        .filter(|digest| digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| {
            CoreError::new(kchess_contracts::said::TCECS_LATEST_GAMES_ARE_NOT_READY_TO)
        })?;
    Ok(Latest { tag, sha256 })
}

fn is_plain_name(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 64
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && !tag.starts_with('.')
}

fn recorded_file(tag: &str) -> String {
    format!("{tag}/{ASSET}")
}

fn is_standard_competitions(name: &str) -> bool {
    name.rsplit(['/', '\\']).next() == Some(STANDARD_COMPETITIONS_ENTRY)
}

impl GameDbService {
    pub async fn tcec_install(
        &self,
        latest: &str,
        downloads: &str,
        meter: &dyn Meter,
    ) -> Result<GameDbImported> {
        self.download_run("engine games download", ID, |running| async move {
            self.bring_release(latest, downloads, meter, &running).await
        })
        .await
    }

    async fn bring_release(
        &self,
        latest_url: &str,
        downloads: &str,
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
        let mut reporter = Reporter::new(&inner.host, ID, cancel);
        reporter.send(Phase::Downloading, import::Count::default(), true);
        let text = release_text(&client, latest_url, cancel, usage).await?;
        let release = latest(&text)?;
        let file = inner.file(ID);
        let label = recorded_file(&release.tag);
        if file.is_file() && inner.reader(ID)?.run(installed).await?.contains(&label) {
            return Ok(import::Count::default());
        }
        inner.make_dir()?;
        let partial = Partial(inner.dir.join(format!("{ID}-{}.zip.partial", release.tag)));
        let expected = Expected {
            sha256: &release.sha256,
            max_bytes: MAX_ASSET,
            wording: &WORDING,
            broken: kchess_contracts::said::THE_ENGINE_GAMES_DID_NOT_ARRIVE_INTACT,
        };
        let url = format!("{downloads}{}/{ASSET}", release.tag);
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
            import::Target::Replace { file: file.clone() }
        } else {
            inner.new_target(
                ID,
                NAME.to_string(),
                DatabaseSource::Tcec,
                Some(ATTRIBUTION.to_string()),
            )
        };
        reporter.send(Phase::Reading, import::Count::default(), true);
        let path = partial.0.clone();
        let count = inner
            .run_import(target, PgnPacking::Zip, reporter, move || {
                Ok(import::Source::downloaded(&path, &label)?.only(is_standard_competitions))
            })
            .await?;
        drop(partial);
        inner.listed.forget();
        Ok(count)
    }
}

async fn release_text(
    client: &crate::net::Http,
    url: &str,
    cancel: &CancellationToken,
    usage: download::Usage<'_>,
) -> Result<String> {
    let limits = download::Limits {
        max_bytes: MAX_RELEASE,
        deadline: Some(Instant::now() + RELEASE_TIMEOUT),
    };
    let request = || {
        client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
    };
    let body = download::open(client, request, limits, cancel, usage, &WORDING)
        .await?
        .bytes()
        .await?;
    String::from_utf8(body)
        .map_err(|_| CoreError::new(kchess_contracts::said::GITHUBS_LIST_OF_ENGINE_GAMES_COULD_NOT))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(tag: &str, digest: Option<&str>) -> String {
        serde_json::json!({
            "tag_name": tag,
            "assets": [
                { "name": "MD5SUM", "digest": format!("sha256:{}", "1".repeat(64)) },
                { "name": ASSET, "digest": digest },
            ],
        })
        .to_string()
    }

    #[test]
    fn the_latest_release_names_its_tag_and_the_zips_digest() {
        let digest = format!("sha256:{}", "AB".repeat(32));
        assert_eq!(
            latest(&answer("S29-final", Some(&digest))).unwrap(),
            Latest {
                tag: "S29-final".into(),
                sha256: "ab".repeat(32),
            }
        );
        let error = latest(&answer("S29-final", None)).unwrap_err();
        assert!(error.message.contains("not ready"), "{}", error.message);
        let short = format!("sha256:{}", "a".repeat(10));
        assert!(latest(&answer("S29-final", Some(&short))).is_err());
        for tag in ["../x", "a/b", "", ".hidden", "https://example.com"] {
            assert!(latest(&answer(tag, Some(&digest))).is_err(), "{tag}");
        }
        assert!(latest("not json").is_err());
    }
}
