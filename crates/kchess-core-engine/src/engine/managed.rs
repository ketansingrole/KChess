#[cfg(test)]
mod tests;

use kchess_contracts::CoreEvent;
use std::fs;
use std::future::Future;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;

use super::uci::{EngineHub, UciController};
use crate::archive::{self, Refusal};
use crate::download;
use crate::host::{Host, Level};
use crate::usage::{Meter, Unmetered};
use kchess_contracts::error::{CoreError, Result};
use kchess_delta::hex;

pub const RELEASE_URL: &str = crate::sources::STOCKFISH.url;
const DOWNLOAD_BASE: &str = crate::sources::STOCKFISH_DOWNLOADS;

pub(crate) use kchess_upstream::stockfish::{PinnedRelease, SHIPPED};

fn download_allowed(release_url: &str, tag: &str, asset: &str, url: &str) -> bool {
    let official =
        release_url == RELEASE_URL || release_url.starts_with(crate::sources::STOCKFISH_TAGS);
    !official || url == format!("{DOWNLOAD_BASE}{tag}/{asset}")
}

pub(crate) fn tag_url(tag: &str) -> String {
    format!("{}{tag}", crate::sources::STOCKFISH_TAGS)
}

pub(crate) const MAX_DOWNLOAD_BYTES: u64 = 300 * 1024 * 1024;
pub(crate) const MAX_EXTRACTED_BYTES: u64 = 1024 * 1024 * 1024;
const RELEASE_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const VERSION_FILE: &str = "VERSION";

const COULD_NOT_START: kchess_contracts::said::Said =
    kchess_contracts::said::THE_DOWNLOADED_STOCKFISH_COULD_NOT_START_THE;

pub(crate) fn executable_name() -> &'static str {
    if cfg!(windows) {
        "stockfish.exe"
    } else {
        "stockfish"
    }
}

pub fn default_dir(data_dir: &Path, managed_override: Option<&Path>) -> PathBuf {
    managed_override
        .map(Path::to_path_buf)
        .unwrap_or_else(|| data_dir.join("engines").join("stockfish").join("current"))
}

pub(crate) fn node_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "linux" => "linux",
        "windows" => "win32",
        _ => "",
    }
}

pub(crate) fn node_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        _ => "",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub platform: &'static str,
    pub arch: &'static str,
}

impl Target {
    pub fn current() -> Target {
        Target {
            platform: node_platform(),
            arch: node_arch(),
        }
    }
}

pub(crate) fn can_download(platform: &str, arch: &str) -> bool {
    ["darwin", "win32", "linux"].contains(&platform) && ["arm64", "x64"].contains(&arch)
}

pub struct ManagedLocation {
    pub dir: PathBuf,
    pub release_url: String,
    pub github_token: Option<String>,
    pub target: Target,
    pub handoff: Option<Arc<dyn EngineHandoff>>,
    pub cancel: CancellationToken,
    pub exit_deadline: Duration,
    pub pinned: Option<&'static PinnedRelease>,
    pub meter: Arc<dyn Meter>,
    pub keep_alive: Option<tokio_util::task::task_tracker::TaskTrackerToken>,
}

impl ManagedLocation {
    pub fn new(dir: PathBuf) -> ManagedLocation {
        ManagedLocation {
            dir,
            release_url: RELEASE_URL.to_string(),
            github_token: None,
            target: Target::current(),
            handoff: None,
            cancel: CancellationToken::new(),
            exit_deadline: super::uci::EXIT_DEADLINE,
            pinned: None,
            meter: Arc::new(Unmetered),
            keep_alive: None,
        }
    }

    pub fn shipped(dir: PathBuf) -> ManagedLocation {
        ManagedLocation {
            release_url: tag_url(SHIPPED.tag),
            pinned: Some(&SHIPPED),
            ..ManagedLocation::new(dir)
        }
    }
}

pub trait EngineHandoff: Send + Sync {
    fn suspend(&self) -> Pin<Box<dyn Future<Output = Result<EngineGuard>> + Send + '_>>;
}

pub(crate) type EngineGuard = Box<dyn Send>;

type FolderOwners = Vec<(PathBuf, std::sync::Weak<dyn EngineHandoff>)>;

static FOLDER_OWNERS: std::sync::Mutex<FolderOwners> = std::sync::Mutex::new(Vec::new());

fn folder_key(dir: &Path) -> PathBuf {
    std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf())
}

fn same_owner(a: &Arc<dyn EngineHandoff>, b: &Arc<dyn EngineHandoff>) -> bool {
    std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))
}

#[must_use]
pub struct FolderUse {
    dir: PathBuf,
    owner: std::sync::Weak<dyn EngineHandoff>,
}

impl FolderUse {
    pub fn new(dir: &Path, owner: &Arc<dyn EngineHandoff>) -> FolderUse {
        let dir = folder_key(dir);
        let owner = Arc::downgrade(owner);
        let mut owners = crate::tasks::lock(&FOLDER_OWNERS);
        owners.retain(|(_, held)| held.strong_count() > 0);
        owners.push((dir.clone(), owner.clone()));
        FolderUse { dir, owner }
    }
}

impl Drop for FolderUse {
    fn drop(&mut self) {
        crate::tasks::lock(&FOLDER_OWNERS).retain(|(dir, held)| {
            held.strong_count() > 0 && !(*dir == self.dir && held.ptr_eq(&self.owner))
        });
    }
}

fn owners_of(location: &ManagedLocation) -> Vec<Arc<dyn EngineHandoff>> {
    let key = folder_key(&location.dir);
    let mut owners: Vec<Arc<dyn EngineHandoff>> = location.handoff.iter().cloned().collect();
    let sharing: Vec<Arc<dyn EngineHandoff>> = crate::tasks::lock(&FOLDER_OWNERS)
        .iter()
        .filter(|(dir, _)| *dir == key)
        .filter_map(|(_, owner)| owner.upgrade())
        .collect();
    for owner in sharing {
        if !owners.iter().any(|known| same_owner(known, &owner)) {
            owners.push(owner);
        }
    }
    owners
}

async fn suspend_owners(location: &ManagedLocation) -> Result<Vec<EngineGuard>> {
    let mut guards = Vec::new();
    for owner in owners_of(location) {
        guards.push(
            tokio::time::timeout(location.exit_deadline, owner.suspend())
                .await
                .map_err(|_| CoreError::new(super::uci::EXIT_TIMEOUT_MESSAGE))??,
        );
    }
    Ok(guards)
}

pub(crate) use kchess_contracts::types::EngineManaged as ManagedEngine;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallResult {
    pub installed: bool,
    pub path: PathBuf,
    pub version: String,
    pub updated: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct ReleaseAsset {
    pub name: String,
    #[serde(default)]
    pub browser_download_url: Option<String>,
    #[serde(default)]
    pub size: Option<f64>,
    #[serde(default)]
    pub digest: Option<String>,
}

pub(crate) async fn managed_engine(host: &dyn Host, dir: &Path) -> ManagedEngine {
    let path = dir.join(executable_name());
    let bytes = match tokio::fs::metadata(&path).await {
        Ok(metadata) if metadata.is_file() => metadata.len(),
        Ok(_) => return absent(&path),
        Err(cause) => {
            host.log(
                Level::Debug,
                "managed-engine",
                &format!("Managed engine check failed: {} {cause}", dir.display()),
            );
            return absent(&path);
        }
    };
    let version = tokio::fs::read_to_string(dir.join(VERSION_FILE))
        .await
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty());
    ManagedEngine {
        installed: true,
        path: path.to_string_lossy().into_owned(),
        version,
        bytes,
    }
}

fn absent(path: &Path) -> ManagedEngine {
    ManagedEngine {
        installed: false,
        path: path.to_string_lossy().into_owned(),
        version: None,
        bytes: 0,
    }
}

fn dir_lock(dir: &Path) -> Arc<AsyncMutex<()>> {
    static LOCKS: crate::tasks::KeyedLocks<PathBuf> = crate::tasks::KeyedLocks::new();
    LOCKS.of(dir.to_path_buf())
}

pub async fn delete_managed_engine(host: &dyn Host, location: &ManagedLocation) -> Result<()> {
    let result = delete(location).await;
    log_mutation_failure(host, &location.dir, &result);
    result
}

async fn delete(location: &ManagedLocation) -> Result<()> {
    let held = dir_lock(&location.dir).lock_owned().await;
    let suspended = suspend_owners(location).await?;
    let dir = location.dir.clone();
    let keep_alive = location.keep_alive.clone();
    tokio::task::spawn_blocking(move || {
        let _guards = (held, suspended, keep_alive);
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => Ok(()),
            Err(cause) if cause.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(cause) => Err(CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_DELETE_THE_STOCKFISH_FOLDER,
                cause,
            )),
        }
    })
    .await
    .map_err(|cause| {
        CoreError::new(
            kchess_contracts::said::COULD_NOT_DELETE_THE_STOCKFISH_FOLDER_STOPPED_PARTWAY,
        )
        .with_cause(cause)
    })?
}

pub async fn install_managed_engine(
    host: &dyn Host,
    location: &ManagedLocation,
) -> Result<InstallResult> {
    let held = dir_lock(&location.dir).lock_owned().await;
    let result = install(host, location, held).await;
    log_mutation_failure(host, &location.dir, &result);
    result
}

fn log_mutation_failure<T>(host: &dyn Host, dir: &Path, result: &Result<T>) {
    if let Err(error) = result {
        host.log(
            Level::Debug,
            "managed-engine",
            &format!(
                "Engine mutation failed: {} {}",
                dir.display(),
                error.message
            ),
        );
    }
}

fn received_whole(download: &Download, received: u64, digest: &str) -> Result<()> {
    if received as f64 != download.size {
        return Err(CoreError::new(
            kchess_contracts::said::STOCKFISH_DOWNLOAD_WAS_INCOMPLETE,
        ));
    }
    if digest != download.sha256 {
        return Err(CoreError::new(
            kchess_contracts::said::STOCKFISH_DOWNLOAD_FAILED_ITS_SHA_256_CHECK,
        ));
    }
    Ok(())
}

async fn install(
    host: &dyn Host,
    location: &ManagedLocation,
    held: tokio::sync::OwnedMutexGuard<()>,
) -> Result<InstallResult> {
    if kchess_host::app_store() {
        return Err(CoreError::new(
            kchess_contracts::said::THE_APP_STORE_VERSION_USES_THE_STOCKFISH,
        ));
    }
    let dir = location.dir.clone();
    let cancel = &location.cancel;
    let client = download::client(host, None).map_err(|cause| {
        CoreError::new(kchess_contracts::said::COULD_NOT_START_THE_STOCKFISH_DOWNLOAD_NO_CONNECTION)
            .with_cause(cause)
    })?;

    let release = fetch_release(
        &*location.meter,
        &client,
        &location.release_url,
        location.github_token.as_deref(),
        cancel,
    )
    .await?;
    let current = managed_engine(host, &dir).await;
    if current.installed && current.version.as_deref() == Some(release.tag.as_str()) {
        return Ok(InstallResult {
            installed: true,
            path: current.path.into(),
            version: release.tag,
            updated: false,
        });
    }
    let download = choose_download(location, &release)?;

    let staging = tempfile::Builder::new()
        .prefix("kchess-stockfish-")
        .tempdir()
        .map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_CREATE_A_STAGING_FOLDER,
                cause,
            )
        })?;
    let archive = staging.path().join(&download.name);
    let (digest, received) =
        download_archive(&*location.meter, &client, &download.url, &archive, cancel).await?;
    received_whole(&download, received, &digest)?;
    let kind = archive_kind(&download.name)
        .ok_or_else(|| CoreError::new(kchess_contracts::said::UNSUPPORTED_STOCKFISH_ARCHIVE))?;

    let extracted = staging.path().join("extracted");
    let source = extract_engine(kind, archive, extracted).await?;

    tokio::fs::create_dir_all(&dir).await.map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_CREATE_THE_STOCKFISH_FOLDER,
            cause,
        )
    })?;
    let path = dir.join(executable_name());
    let pending = dir.join(format!("{}.pending", executable_name()));
    let pending_version = dir.join(format!("{VERSION_FILE}.pending"));
    let version_text = format!("{}\n", release.tag);
    let prepared = async {
        let (from, to) = (source.clone(), pending.clone());
        tokio::task::spawn_blocking(move || kchess_host::executables::copy_executable(&from, &to))
            .await
            .map_err(std::io::Error::other)
            .and_then(|copied| copied)
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_STAGE_THE_STOCKFISH_EXECUTABLE,
                    cause,
                )
            })?;
        set_executable(&pending)?;
        probe_engine(&pending).await?;
        tokio::fs::write(&pending_version, &version_text)
            .await
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_STAGE_THE_STOCKFISH_VERSION,
                    cause,
                )
            })
    }
    .await;
    if let Err(error) = prepared {
        discard(&[pending, pending_version]).await;
        return Err(error);
    }

    publish(location, held, pending, pending_version, &path).await?;
    Ok(InstallResult {
        installed: true,
        path,
        version: release.tag,
        updated: true,
    })
}

struct Download {
    name: String,
    url: String,
    size: f64,
    sha256: String,
}

fn choose_download(location: &ManagedLocation, release: &Release) -> Result<Download> {
    let pin = match location.pinned {
        Some(pinned) => {
            if release.tag != pinned.tag {
                return Err(CoreError::new(
                    kchess_contracts::said::github_answered_stockfish_for_the_pinned(
                        release.tag.clone(),
                        pinned.tag.to_string(),
                    ),
                ));
            }
            let entry = pinned
                .assets
                .iter()
                .find(|(platform, arch, _, _)| {
                    *platform == location.target.platform && *arch == location.target.arch
                })
                .ok_or_else(|| {
                    CoreError::new(
                        kchess_contracts::said::NO_PINNED_STOCKFISH_DOWNLOAD_FOR_THIS_PLATFORM,
                    )
                })?;
            Some((entry.2, entry.3))
        }
        None => None,
    };
    let asset = match pin {
        Some((name, _)) => release.assets.iter().find(|asset| asset.name == name),
        None => pick_stockfish_asset(
            &release.assets,
            location.target.platform,
            location.target.arch,
        ),
    }
    .ok_or_else(|| {
        CoreError::new(kchess_contracts::said::NO_COMPATIBLE_OFFICIAL_STOCKFISH_DOWNLOAD_WAS_FOUND)
    })?
    .clone();
    let (Some(url), Some(size)) = (asset.browser_download_url.clone(), asset.size) else {
        return Err(CoreError::new(
            kchess_contracts::said::INVALID_STOCKFISH_DOWNLOAD_METADATA,
        ));
    };
    if !size.is_finite() || !is_plain_file_name(&asset.name) {
        return Err(CoreError::new(
            kchess_contracts::said::INVALID_STOCKFISH_DOWNLOAD_METADATA,
        ));
    }
    if !download_allowed(&location.release_url, &release.tag, &asset.name, &url) {
        return Err(CoreError::new(
            kchess_contracts::said::THE_STOCKFISH_DOWNLOAD_IS_NOT_FROM_THE,
        ));
    }
    let digest = match pin {
        Some((_, digest)) => digest.to_string(),
        None => expected_digest(asset.digest.as_deref()).ok_or_else(|| {
            CoreError::new(kchess_contracts::said::THE_STOCKFISH_RELEASE_HAS_NO_SHA_256)
        })?,
    };
    if size > MAX_DOWNLOAD_BYTES as f64 {
        return Err(DOWNLOAD_WORDING.too_large());
    }
    Ok(Download {
        name: asset.name,
        url,
        size,
        sha256: digest,
    })
}

async fn publish(
    location: &ManagedLocation,
    held: tokio::sync::OwnedMutexGuard<()>,
    pending: PathBuf,
    pending_version: PathBuf,
    path: &Path,
) -> Result<()> {
    let suspended = match suspend_owners(location).await {
        Ok(suspended) => suspended,
        Err(error) => {
            discard(&[pending, pending_version]).await;
            return Err(error);
        }
    };
    let renamed = {
        let (pending, path) = (pending.clone(), path.to_path_buf());
        let (pending_version, version_path) =
            (pending_version.clone(), location.dir.join(VERSION_FILE));
        let keep_alive = location.keep_alive.clone();
        tokio::task::spawn_blocking(move || {
            let _guards = (held, suspended, keep_alive);
            std::fs::rename(&pending, &path).map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_REPLACE_THE_STOCKFISH_EXECUTABLE,
                    cause,
                )
            })?;
            std::fs::rename(&pending_version, &version_path).map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_RECORD_THE_STOCKFISH_VERSION,
                    cause,
                )
            })
        })
    };
    let committed = renamed
        .await
        .map_err(|cause| {
            CoreError::new(
                kchess_contracts::said::COULD_NOT_REPLACE_THE_STOCKFISH_EXECUTABLE_STOPPED_PARTWAY,
            )
            .with_cause(cause)
        })
        .and_then(|renamed| renamed);
    if let Err(error) = committed {
        discard(&[pending, pending_version]).await;
        return Err(error);
    }
    Ok(())
}

struct Release {
    tag: String,
    assets: Vec<ReleaseAsset>,
}

static RELEASE_WORDING: download::Wording = download::Wording {
    what: kchess_contracts::said::THE_LIST_OF_STOCKFISH_RELEASES,
    from: kchess_contracts::said::GITHUB,
};

static DOWNLOAD_WORDING: download::Wording = download::Wording {
    what: kchess_contracts::said::STOCKFISH,
    from: kchess_contracts::said::GITHUB,
};

const MAX_RELEASE_BYTES: u64 = 10 * 1024 * 1024;

fn usage(meter: &dyn Meter) -> download::Usage<'_> {
    download::Usage {
        meter,
        kind: kchess_contracts::types::UsageKind::Other,
    }
}

async fn fetch_release(
    meter: &dyn Meter,
    client: &crate::net::Http,
    url: &str,
    token: Option<&str>,
    cancel: &CancellationToken,
) -> Result<Release> {
    let request = || {
        let request = client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json");
        match token {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    };
    let limits = download::Limits {
        max_bytes: MAX_RELEASE_BYTES,
        deadline: Some(tokio::time::Instant::now() + RELEASE_TIMEOUT),
    };
    let body = download::open(
        client,
        request,
        limits,
        cancel,
        usage(meter),
        &RELEASE_WORDING,
    )
    .await?
    .bytes()
    .await?;
    let value: Value = serde_json::from_slice(&body)
        .map_err(|_| CoreError::new(kchess_contracts::said::INVALID_STOCKFISH_RELEASE_METADATA))?;
    let tag = value.get("tag_name").and_then(Value::as_str);
    let assets = value.get("assets").and_then(Value::as_array);
    let (Some(tag), Some(assets)) = (tag, assets) else {
        return Err(CoreError::new(
            kchess_contracts::said::INVALID_STOCKFISH_RELEASE_METADATA,
        ));
    };
    let assets = assets
        .iter()
        .filter_map(|asset| serde_json::from_value::<ReleaseAsset>(asset.clone()).ok())
        .collect();
    Ok(Release {
        tag: tag.to_string(),
        assets,
    })
}

async fn download_archive(
    meter: &dyn Meter,
    client: &crate::net::Http,
    url: &str,
    archive: &Path,
    cancel: &CancellationToken,
) -> Result<(String, u64)> {
    let limits = download::Limits {
        max_bytes: MAX_DOWNLOAD_BYTES,
        deadline: Some(tokio::time::Instant::now() + DOWNLOAD_TIMEOUT),
    };
    let mut body = download::open(
        client,
        || client.get(url),
        limits,
        cancel,
        usage(meter),
        &DOWNLOAD_WORDING,
    )
    .await?;
    let mut file = tokio::fs::File::create(archive).await.map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_STAGE_THE_STOCKFISH_DOWNLOAD,
            cause,
        )
    })?;
    let mut hasher = Sha256::new();
    while let Some(chunk) = body.next().await? {
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_STAGE_THE_STOCKFISH_DOWNLOAD,
                cause,
            )
        })?;
    }
    file.flush().await.map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_STAGE_THE_STOCKFISH_DOWNLOAD,
            cause,
        )
    })?;
    Ok((hex(&hasher.finalize()), body.received()))
}

fn expected_digest(digest: Option<&str>) -> Option<String> {
    let lower = digest?.to_ascii_lowercase();
    let hex = lower.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hex.to_string())
}

fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\\')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArchiveKind {
    Zip,
    TarGz,
    Tar,
}

fn archive_kind(name: &str) -> Option<ArchiveKind> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        Some(ArchiveKind::Zip)
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        Some(ArchiveKind::TarGz)
    } else if lower.ends_with(".tar") {
        Some(ArchiveKind::Tar)
    } else {
        None
    }
}

async fn extract_engine(
    kind: ArchiveKind,
    archive: PathBuf,
    extracted: PathBuf,
) -> Result<PathBuf> {
    let stop = CancellationToken::new();
    let flag = stop.clone();
    let mut work = tokio::task::spawn_blocking(move || -> Result<Option<PathBuf>> {
        extract(kind, &archive, &extracted, Some(&flag))?;
        find_binary(&extracted)
    });
    let failed =
        || CoreError::new(kchess_contracts::said::STOCKFISH_ARCHIVE_COULD_NOT_BE_EXTRACTED);
    let found = match tokio::time::timeout(EXTRACT_TIMEOUT, &mut work).await {
        Ok(joined) => joined.map_err(|_| failed())??,
        Err(_) => {
            stop.cancel();
            let _ = work.await;
            return Err(failed());
        }
    };
    found.ok_or_else(|| {
        CoreError::new(kchess_contracts::said::STOCKFISH_EXECUTABLE_WAS_MISSING_FROM_THE_RELEASE)
    })
}

fn extract(
    kind: ArchiveKind,
    archive: &Path,
    root: &Path,
    cancel: Option<&CancellationToken>,
) -> Result<()> {
    fs::create_dir_all(root).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_EXTRACT_THE_STOCKFISH_ARCHIVE,
            cause,
        )
    })?;
    let file = fs::File::open(archive).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_READ_THE_STOCKFISH_ARCHIVE,
            cause,
        )
    })?;
    let to = archive::Unpack {
        root,
        budget: MAX_EXTRACTED_BYTES,
        prefix: None,
        cancel,
    };
    let unpacked = match kind {
        ArchiveKind::Zip => archive::unpack_zip(BufReader::new(file), &to),
        ArchiveKind::TarGz => {
            archive::unpack_tar(flate2::read::GzDecoder::new(BufReader::new(file)), &to)
        }
        ArchiveKind::Tar => archive::unpack_tar(BufReader::new(file), &to),
    };
    unpacked.map(|_| ()).map_err(|refusal| match refusal {
        Refusal::Unreadable(cause) => CoreError::wrap(
            kchess_contracts::said::COULD_NOT_EXTRACT_THE_STOCKFISH_ARCHIVE,
            cause,
        ),
        Refusal::Link => CoreError::new(kchess_contracts::said::STOCKFISH_ARCHIVE_CONTAINS_A_LINK),
        Refusal::UnsafePath | Refusal::Outside => {
            CoreError::new(kchess_contracts::said::STOCKFISH_ARCHIVE_HAS_AN_UNSAFE_PATH)
        }
        Refusal::Unsupported => {
            CoreError::new(kchess_contracts::said::STOCKFISH_ARCHIVE_CONTAINS_AN_UNSUPPORTED_ENTRY)
        }
        Refusal::TooLarge => {
            CoreError::new(kchess_contracts::said::STOCKFISH_ARCHIVE_IS_UNEXPECTEDLY_LARGE)
        }
        Refusal::Cancelled => {
            CoreError::new(kchess_contracts::said::STOCKFISH_ARCHIVE_COULD_NOT_BE_EXTRACTED)
        }
        Refusal::Io(cause) => CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_EXTRACT_THE_STOCKFISH_ARCHIVE,
            cause,
        ),
    })
}

fn find_binary(root: &Path) -> Result<Option<PathBuf>> {
    let entries = fs::read_dir(root).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_READ_THE_EXTRACTED_STOCKFISH_ARCHIVE,
            cause,
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_READ_THE_EXTRACTED_STOCKFISH_ARCHIVE,
                cause,
            )
        })?;
        let file_type = entry.file_type().map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_READ_THE_EXTRACTED_STOCKFISH_ARCHIVE,
                cause,
            )
        })?;
        let path = entry.path();
        if file_type.is_dir() {
            if let Some(found) = find_binary(&path)? {
                return Ok(Some(found));
            }
        } else if file_type.is_file() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let documentation = [".txt", ".md", ".pdf"]
                .iter()
                .any(|ext| name.ends_with(ext));
            if name.starts_with("stockfish") && !documentation {
                return Ok(Some(path));
            }
        }
    }
    Ok(None)
}

async fn probe_engine(path: &Path) -> Result<()> {
    struct Quiet;
    impl Host for Quiet {
        fn log(&self, _: Level, _: &str, _: &str) {}
        fn emit(&self, _event: CoreEvent) {}
    }
    let hub = EngineHub::new(Arc::new(Quiet));
    let engine = UciController::start(&hub, tokio::process::Command::new(path), PROBE_TIMEOUT)
        .map_err(|_| CoreError::new(COULD_NOT_START))?;
    let ready = engine.ready().await;
    engine.close();
    engine.closed().await;
    ready.map_err(|_| CoreError::new(COULD_NOT_START))
}

fn set_executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_MAKE_THE_STOCKFISH_EXECUTABLE_RUNNABLE,
                cause,
            )
        })?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

async fn discard(paths: &[PathBuf]) {
    for path in paths {
        let _ = tokio::fs::remove_file(path).await;
    }
}

pub(crate) fn pick_stockfish_asset<'a>(
    assets: &'a [ReleaseAsset],
    platform: &str,
    arch: &str,
) -> Option<&'a ReleaseAsset> {
    if platform == "darwin" {
        return if arch == "arm64" || arch == "x64" {
            pick_mac_asset(assets, arch)
        } else {
            None
        };
    }
    let os = match platform {
        "win32" => "windows",
        "linux" => "linux",
        _ => "",
    };
    let cpu = match arch {
        "x64" => "x86-64",
        "arm64" => "arm64",
        _ => "",
    };
    if os.is_empty() || cpu.is_empty() {
        return None;
    }
    let extension = if platform == "win32" { "zip" } else { "tar.gz" };
    let name = format!("stockfish-{os}-{cpu}-universal.{extension}");
    assets.iter().find(|asset| asset.name == name)
}

pub(crate) fn pick_mac_asset<'a>(
    assets: &'a [ReleaseAsset],
    arch: &str,
) -> Option<&'a ReleaseAsset> {
    let preferred: &[(&str, &str)] = if arch == "arm64" {
        &[
            ("macos", "m1-apple-silicon"),
            ("macos", "apple-silicon"),
            ("macos", "arm64"),
        ]
    } else {
        &[("macos", "x86-64"), ("macos", "x64")]
    };
    preferred
        .iter()
        .chain(std::iter::once(&("macos", "universal")))
        .find_map(|(first, second)| {
            assets
                .iter()
                .find(|asset| matches_in_order(&asset.name, first, second))
        })
}

fn matches_in_order(name: &str, first: &str, second: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower
        .find(first)
        .is_some_and(|index| lower[index + first.len()..].contains(second))
}
