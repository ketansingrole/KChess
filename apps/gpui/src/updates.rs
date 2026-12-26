use kchess_ui::text;
use std::path::PathBuf;
use std::time::Duration;

use futures::StreamExt as _;
use gpui_kit::{App, AppContext as _, Context, Entity, Global, Task};
use kchess_contracts::said::{self, Said};
use kchess_contracts::{CoreError, Level};

use crate::settings::{SettingsChanged, SettingsHandle};

use kchess_updater::{
    Downloaded, Install, InstallLock, Package, Release, Workspace, apply, apply_on_quit,
    asset_name, downloads_root, fetch_update, installed, kept_folder, last_install_error, latest,
    offer, on_runtime, prune_kept, recent, skipped, tidy,
};
pub(crate) use kchess_updater::{install_path, parse_version};

use kchess_delta::{REPOSITORY, sums};

const FEED: &str = "https://api.github.com";
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const CHECK_AGAIN_AFTER: [Duration; 3] = [
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(15 * 60),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Downloaded,
    Installing,
    Error,
    Disabled,
    Store,
}

pub(crate) struct Updates {
    pub phase: Phase,
    pub current: String,
    pub version: Option<String>,
    pub released: Option<String>,
    pub checked_at: Option<i64>,
    pub progress: Option<(u64, u64)>,
    pub error: Option<String>,
    not_installed: Option<String>,
    release: Option<Release>,
    skipped: Option<(String, Vec<Release>)>,
    skipped_work: Option<Task<()>>,
    staged: Option<PathBuf>,
    staged_hold: Option<std::fs::File>,
    restart: bool,
    install: Option<Install>,
    workspace: Option<Workspace>,
    feed: Option<String>,
    work: Option<Task<()>>,
    _timer: Option<Task<()>>,
    _again: Option<Task<()>>,
    failed_checks: usize,
}

#[derive(Clone)]
pub(crate) struct UpdatesHandle(pub Entity<Updates>);

impl Global for UpdatesHandle {}

pub(crate) const CLIENT: &str = "GPUI";

pub(crate) fn client_version(version: &str) -> String {
    format!("{version} · {CLIENT}")
}

pub(crate) fn current_version() -> String {
    env!("KCHESS_VERSION").to_string()
}

pub(crate) fn update_key() -> Option<Vec<u8>> {
    sums::parse_key(include_str!("../update-key.pub"))
}

fn log(message: &str) {
    crate::log::write(Level::Info, "updates", message);
}

fn connect_log() {
    kchess_updater::log::set(crate::log::write);
}

pub(crate) fn leave_bridge_folder() -> bool {
    connect_log();
    kchess_updater::leave_bridge_folder()
}

pub(crate) fn init(cx: &mut App) {
    connect_log();
    let store = kchess_host::app_store();
    let install = (!cfg!(debug_assertions) && !store)
        .then(installed)
        .flatten();
    let root = install.as_ref().and_then(|_| downloads_root().ok());
    tidy(install.as_ref(), root.as_deref());
    if let (Some(install), Some(root)) = (&install, &root)
        && let Ok(_installing) = InstallLock::take(root, &install.path)
    {
        let current = parse_version(&current_version());
        prune_kept(root, |kept| kept.is_none() || kept <= current);
    }
    let failed = last_install_error(install.as_ref(), root.as_deref());
    let feed = crate::core::layout(cx)
        .update_feed()
        .filter(|_| !store)
        .or_else(|| install.is_some().then(|| FEED.to_string()));
    let workspace = feed.as_ref().and_then(|_| {
        downloads_root()
            .and_then(|root| Workspace::open(&root))
            .inspect_err(|cause| log(&format!("no download folder: {cause:#}")))
            .ok()
    });
    let phase = if failed.is_some() {
        Phase::Error
    } else if feed.is_some() {
        Phase::Idle
    } else if store {
        Phase::Store
    } else {
        Phase::Disabled
    };
    let updates = cx.new(|cx| {
        let mut updates = Updates::new(phase, failed.as_ref(), cx);
        updates.install = install;
        updates.workspace = workspace;
        updates.feed = feed;
        updates.schedule(cx);
        updates
    });
    let quitting = updates.clone();
    crate::quit::after_quit(cx, move |cx| {
        let on_quit = crate::settings::frontend(cx).update_install_on_quit;
        let updates = quitting.read(cx);
        let reopen = updates.restart;
        let (true, Some(staged), Some(install)) = (
            on_quit || reopen,
            updates.staged.clone(),
            updates.install.clone(),
        ) else {
            return None;
        };
        Some(Box::new(move || {
            if let Err(cause) = apply_on_quit(&staged, &install, reopen) {
                log(&format!("{cause:#}"));
            }
        }))
    });
    cx.set_global(UpdatesHandle(updates));
}

impl Updates {
    fn new(phase: Phase, failed: Option<&Said>, cx: &mut Context<Self>) -> Updates {
        let settings = cx.global::<SettingsHandle>().0.clone();
        cx.subscribe(&settings, |this, _, _: &SettingsChanged, cx| {
            this.schedule(cx);
            if this.phase == Phase::Available && crate::settings::frontend(cx).update_auto_download
            {
                this.download(cx);
            }
        })
        .detach();
        Updates {
            phase,
            current: current_version(),
            version: None,
            released: None,
            checked_at: None,
            progress: None,
            error: None,
            not_installed: failed.map(kchess_ui::text::said),
            release: None,
            skipped: None,
            skipped_work: None,
            staged: None,
            staged_hold: None,
            restart: false,
            install: None,
            workspace: None,
            feed: None,
            work: None,
            _timer: None,
            _again: None,
            failed_checks: 0,
        }
    }

    pub(crate) fn failure(&self) -> Option<String> {
        self.error.clone().or_else(|| self.not_installed.clone())
    }

    pub(crate) fn can_check(&self) -> bool {
        self.feed.is_some()
    }

    fn package(&self) -> Option<Package> {
        self.install
            .as_ref()
            .map(|install| install.package)
            .or_else(Package::for_platform)
    }

    fn schedule(&mut self, cx: &mut Context<Self>) {
        let auto = crate::settings::frontend(cx).update_auto_check;
        if !auto || !self.can_check() {
            self._timer = None;
            self._again = None;
            return;
        }
        if self._timer.is_some() {
            return;
        }
        self.check(cx);
        self._timer = Some(crate::timer::every(CHECK_EVERY, cx, |this, cx| {
            this.check(cx);
            true
        }));
    }

    pub(crate) fn check(&mut self, cx: &mut Context<Self>) {
        let Some(feed) = self.feed.clone() else {
            return;
        };
        if matches!(
            self.phase,
            Phase::Checking | Phase::Downloading | Phase::Downloaded | Phase::Installing
        ) {
            return;
        }
        self.phase = Phase::Checking;
        self.error = None;
        cx.notify();
        let answer = on_runtime(latest(feed));
        self.work = Some(cx.spawn(async move |this, cx| {
            let answer = answer
                .await
                .unwrap_or_else(|_| Err(CoreError::new(said::UPDATE_ANSWER_UNREADABLE)));
            this.update(cx, |this, cx| {
                this.checked_at = Some(crate::dates::now_millis());
                match answer {
                    Ok(release) => {
                        this.failed_checks = 0;
                        this._again = None;
                        this.found(release, cx);
                    }
                    Err(cause) => {
                        this.phase = Phase::Error;
                        this.check_again(&cause, cx);
                        this.error = Some(kchess_ui::text::said(&cause.said));
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn check_again(&mut self, cause: &CoreError, cx: &mut Context<Self>) {
        let wait = CHECK_AGAIN_AFTER
            .get(self.failed_checks)
            .copied()
            .filter(|_| crate::settings::frontend(cx).update_auto_check);
        let Some(wait) = wait else {
            log(&format!("check failed: {cause:#}"));
            return;
        };
        self.failed_checks += 1;
        log(&format!(
            "check failed: {cause:#}; checking again in {} s",
            wait.as_secs()
        ));
        self._again = Some(kchess_ui_app::timer::after(wait, cx, |this, cx| {
            this.check(cx)
        }));
    }

    fn found(&mut self, release: Release, cx: &mut Context<Self>) {
        let Some(version) = offer(&release, &self.current, self.package()) else {
            log(&format!("up to date at {}", self.current));
            self.phase = Phase::UpToDate;
            self.not_installed = None;
            self.version = None;
            self.release = None;
            self.stage(None);
            return;
        };
        if self.staged.is_some() {
            if self.version.as_deref() == Some(version.as_str()) {
                log(&format!("found {version}, downloaded before"));
                self.phase = Phase::Downloaded;
                self.released = release.published_at.clone();
                self.release = Some(release);
                self.fetch_skipped(cx);
                return;
            }
            self.stage(None);
        }
        self.phase = Phase::Available;
        let auto_download = crate::settings::frontend(cx).update_auto_download;
        log(&format!(
            "found {version}{}",
            if auto_download { ", downloading" } else { "" }
        ));
        crate::notifications::centre::record(
            kchess_contracts::types::NotificationInputFields {
                title: text::app::kchess_is_available(&version),
                link: kchess_contracts::types::NotificationLink::Update {
                    version: version.clone(),
                },
                key: Some("update".into()),
                ..Default::default()
            },
            cx,
        );
        self.version = Some(version);
        self.released = release.published_at.clone();
        self.release = Some(release);
        if auto_download {
            self.download(cx);
        }
    }

    pub(crate) fn download(&mut self, cx: &mut Context<Self>) {
        let (Some(release), Some(package)) = (self.release.clone(), self.package()) else {
            log("no download: no release or no package for this platform");
            return;
        };
        if !matches!(self.phase, Phase::Available | Phase::Error) {
            log(&format!("no download while {:?}", self.phase));
            return;
        }
        let version = release.tag_name.trim_start_matches('v').to_string();
        let Some(asset) = asset_name(&version, package).and_then(|name| {
            release
                .assets
                .iter()
                .find(|asset| asset.name == name)
                .cloned()
        }) else {
            log(&format!(
                "no download: {version} has no {package:?} package"
            ));
            return;
        };
        self.phase = Phase::Downloading;
        self.error = None;
        self.progress = None;
        cx.notify();
        let Some(workspace) = self.workspace.as_ref() else {
            self.phase = Phase::Error;
            self.error = Some(text::app::KCHESS_HAS_NO_PRIVATE_FOLDER_TO.into());
            cx.notify();
            return;
        };
        let work = workspace.path.join(&version);
        let folder = match downloads_root() {
            Ok(root) => {
                prune_kept(&root, |kept| kept != parse_version(&version));
                kept_folder(&root, &version)
            }
            Err(cause) => {
                log(&format!("no folder to keep downloads in: {cause:#}"));
                work.clone()
            }
        };
        let (sender, mut heard) = futures::channel::mpsc::unbounded();
        let done = on_runtime(fetch_update(
            release,
            asset,
            package,
            self.install.clone(),
            self.current.clone(),
            folder,
            work,
            sender,
            update_key(),
        ));
        self.work = Some(cx.spawn(async move |this, cx| {
            while let Some(progress) = heard.next().await {
                this.update(cx, |this, cx| {
                    this.progress = Some(progress);
                    cx.notify();
                })
                .ok();
            }
            let done = done
                .await
                .unwrap_or_else(|_| Err(CoreError::new(said::UPDATE_DOWNLOAD_STOPPED)));
            this.update(cx, |this, cx| {
                match done {
                    Ok(staged) => {
                        log(&format!("staged {}", staged.path.display()));
                        this.stage(Some(staged));
                        this.phase = Phase::Downloaded;
                        this.fetch_skipped(cx);
                    }
                    Err(cause) => {
                        log(&format!("download failed: {cause:#}"));
                        this.phase = Phase::Error;
                        this.error = Some(kchess_ui::text::said(&cause.said));
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub(crate) fn retries_install(&self) -> bool {
        self.phase == Phase::Error && self.staged.is_some()
    }

    pub(crate) fn install(&mut self, cx: &mut Context<Self>) {
        if self.phase == Phase::Installing || self.staged.is_none() {
            return;
        }
        if self.install.is_none() {
            self.phase = Phase::Error;
            self.error = Some(text::app::THIS_COPY_OF_KCHESS_IS_NOT.into());
            cx.notify();
            return;
        }
        self.phase = Phase::Installing;
        self.error = None;
        self.not_installed = None;
        cx.notify();
        let (saved, cancelled) = (cx.entity().downgrade(), cx.entity().downgrade());
        crate::quit::prepare_quit(
            cx,
            text::app::RESTART_WITHOUT_SAVING.as_str(),
            move |cx| {
                saved.update(cx, |this, cx| this.install_saved(cx)).ok();
            },
            move |cx| {
                cancelled
                    .update(cx, |this, cx| {
                        this.phase = Phase::Downloaded;
                        cx.notify();
                    })
                    .ok();
            },
        );
    }

    fn stage(&mut self, staged: Option<Downloaded>) {
        let (path, hold) = staged.map(|staged| (staged.path, staged.hold)).unzip();
        self.staged = path;
        self.staged_hold = hold.flatten();
    }

    fn install_saved(&mut self, cx: &mut Context<Self>) {
        let (Some(install), Some(staged)) = (self.install.clone(), self.staged.clone()) else {
            return;
        };
        if install.package == Package::WindowsInstaller {
            self.restart = true;
            return crate::quit::quit_saved(cx);
        }
        self.staged = None;
        let applied = staged.clone();
        let done = on_runtime(async move {
            downloads_root()
                .and_then(|root| InstallLock::take(&root, &install.path))
                .and_then(|installing| apply(&applied, &install, &installing, true))
        });
        self.work = Some(cx.spawn(async move |this, cx| {
            let done = done
                .await
                .unwrap_or_else(|_| Err(CoreError::new(said::UPDATE_NOT_INSTALLED)));
            this.update(cx, |this, cx| match done {
                Ok(()) => cx.quit(),
                Err(cause) => {
                    log(&format!("install failed: {cause:#}"));
                    if staged.exists() {
                        this.staged = Some(staged);
                    } else {
                        this.stage(None);
                    }
                    this.phase = Phase::Error;
                    this.error = Some(kchess_ui::text::said(&cause.said));
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    fn fetch_skipped(&mut self, cx: &mut Context<Self>) {
        let (Some(feed), Some(version)) = (self.feed.clone(), self.version.clone()) else {
            return;
        };
        if self.skipped.as_ref().is_some_and(|(of, _)| *of == version) {
            return;
        }
        let answer = on_runtime(recent(feed));
        self.skipped_work = Some(cx.spawn(async move |this, cx| {
            let answer = answer
                .await
                .unwrap_or_else(|_| Err(CoreError::new(said::UPDATE_ANSWER_UNREADABLE)));
            this.update(cx, |this, _| match answer {
                Ok(releases) => {
                    let skipped = skipped(releases, &this.current, &version);
                    this.skipped = Some((version, skipped));
                }
                Err(cause) => log(&format!(
                    "no notes of the releases before {version}: {cause:#}"
                )),
            })
            .ok();
        }));
    }

    pub(crate) fn notes(&self) -> Vec<crate::whats_new::Release> {
        let (Some(release), Some(version)) = (self.release.as_ref(), self.version.as_deref())
        else {
            return Vec::new();
        };
        let skipped = self
            .skipped
            .as_ref()
            .filter(|(of, _)| of == version)
            .map(|(_, skipped)| skipped.as_slice())
            .unwrap_or_default();
        std::iter::once(release)
            .chain(skipped)
            .filter_map(|release| {
                let version = release.tag_name.trim_start_matches('v');
                let date = release.published_at.as_deref().and_then(|at| at.get(..10));
                let notes =
                    crate::whats_new::Release::from_body(version, date, release.body.as_deref()?);
                (!notes.is_empty()).then_some(notes)
            })
            .collect()
    }

    pub(crate) fn release_page(&self) -> String {
        self.release
            .as_ref()
            .and_then(|release| release.html_url.clone())
            .filter(|url| url.starts_with(&format!("https://github.com/{REPOSITORY}/")))
            .unwrap_or_else(|| format!("https://github.com/{REPOSITORY}/releases"))
    }
}

#[cfg(test)]
mod tests;

pub(crate) mod view;
