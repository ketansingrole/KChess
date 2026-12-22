#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write the release feed as JSON"
    )
)]

use kchess_hack as _;

use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use futures::StreamExt as _;
use kchess_contracts::said::{self, Said};
use kchess_contracts::{CoreError, Level};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::log::{IoResultExt as _, ResultExt as _};

pub fn install_path() -> Option<PathBuf> {
    install::installed().and_then(installed_files)
}

fn installed_files(install: Install) -> Option<PathBuf> {
    match install.package {
        Package::Deb => install.path.parent().map(Path::to_path_buf),
        Package::MacZip | Package::WindowsInstaller | Package::AppImage => Some(install.path),
    }
}

pub(crate) struct Tools {
    pub(crate) codesign: std::ffi::OsString,
    pub(crate) powershell: std::ffi::OsString,
    pub(crate) ditto: std::ffi::OsString,
    pub(crate) elevate: std::ffi::OsString,
    pub(crate) after: u32,
}

impl Tools {
    pub(crate) fn system() -> Self {
        Self {
            codesign: "codesign".into(),
            powershell: "powershell".into(),
            ditto: "ditto".into(),
            elevate: "pkexec".into(),
            after: std::process::id(),
        }
    }
}

mod download;
mod install;
pub mod log;
mod patch;
mod signing;

use download::*;
pub use download::{
    Downloaded, Workspace, downloads_root, fetch_update, kept_folder, latest, on_runtime,
    prune_kept, recent,
};
use install::*;
pub use install::{
    InstallLock, apply, apply_on_quit, installed, last_install_error, leave_bridge_folder, tidy,
};
use signing::*;

use kchess_delta::{PREFIX, REPOSITORY, Version, sums};

const IDLE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Package {
    MacZip,
    WindowsInstaller,
    AppImage,
    Deb,
}

impl Package {
    pub fn for_platform() -> Option<Self> {
        Self::for_os(std::env::consts::OS)
    }

    fn for_os(os: &str) -> Option<Self> {
        match os {
            "macos" => Some(Self::MacZip),
            "windows" => Some(Self::WindowsInstaller),
            "linux" => Some(Self::AppImage),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    pub package: Package,
    pub path: PathBuf,
}

#[derive(Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub html_url: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
}

pub fn parse_version(text: &str) -> Option<Version> {
    Version::of_tag(text)
}

pub fn asset_name(version: &str, package: Package) -> Option<String> {
    use kchess_delta::Asset;
    let asset = match package {
        Package::MacZip => Asset::MacZip,
        Package::WindowsInstaller => Asset::WindowsInstaller,
        Package::AppImage => Asset::AppImage,
        Package::Deb => Asset::Deb,
    };
    Some(asset.name(version, kchess_delta::Arch::current()?))
}

pub(crate) fn sums_signed_by(key: &[u8], sums: &[u8], signature: &str) -> Result<(), CoreError> {
    sums::verify(key, sums, signature).map_err(|unsigned| {
        CoreError::new(said::UPDATE_NOT_SIGNED_BY_KCHESS).with_detail(match unsigned {
            sums::Unsigned::Unreadable => "the checksum signature could not be read",
            sums::Unsigned::NotTheKeys => "the checksums are signed by another key",
        })
    })
}

pub fn offer(release: &Release, current: &str, package: Option<Package>) -> Option<String> {
    let version = release.tag_name.trim_start_matches('v');
    let newer = parse_version(version)
        .zip(parse_version(current))
        .is_some_and(|(latest, current)| latest > current);
    let name = asset_name(version, package?)?;
    (newer && release.assets.iter().any(|asset| asset.name == name)).then(|| version.to_string())
}

pub fn skipped(releases: Vec<Release>, current: &str, update: &str) -> Vec<Release> {
    let (Some(current), Some(update)) = (parse_version(current), parse_version(update)) else {
        return Vec::new();
    };
    let mut skipped: Vec<(Version, Release)> = releases
        .into_iter()
        .filter(|release| !release.draft && !release.prerelease)
        .filter_map(|release| Some((parse_version(&release.tag_name)?, release)))
        .filter(|(version, _)| current < *version && *version < update)
        .collect();
    skipped.sort_by_key(|(version, _)| std::cmp::Reverse(*version));
    skipped.dedup_by(|a, b| a.0 == b.0);
    skipped.into_iter().map(|(_, release)| release).collect()
}

fn log(message: &str) {
    log::write(Level::Info, "updates", message);
}

#[cfg(test)]
mod tests;
