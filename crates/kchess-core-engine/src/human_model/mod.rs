use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{HumanModelStatus, UsageKind};
use kchess_core_base::meter::Meter;
use kchess_domain::games::human_model::HumanChance;
use shakmaty::Chess;
use tokio_util::sync::CancellationToken;

use crate::download;
use crate::host::{Host, Level};
use crate::tasks::lock;
use kchess_core_store::pinned_file::{self, PinnedFile};

mod network;
#[cfg(test)]
mod tests;

use network::Network;

const SILENCE: Duration = Duration::from_secs(60);

static WORDS: pinned_file::Words = pinned_file::Words {
    download: download::Wording {
        what: kchess_contracts::said::THE_HUMAN_PLAY_MODEL,
        from: kchess_contracts::said::HUGGING_FACE,
    },
    not_saved: kchess_contracts::said::COULD_NOT_SAVE_THE_HUMAN_PLAY_MODEL,
    not_kept: kchess_contracts::said::COULD_NOT_SAVE_THE_HUMAN_PLAY_MODEL,
    mismatch: kchess_contracts::said::THE_HUMAN_PLAY_MODEL_DID_NOT_DOWNLOAD_CORRECTLY,
};

#[derive(Clone, Debug)]
pub struct ModelFile {
    pub url: String,
    pub bytes: u64,
    pub sha256: String,
}

impl ModelFile {
    pub fn shipped(url: String) -> ModelFile {
        ModelFile {
            url,
            bytes: kchess_upstream::human_model::BYTES,
            sha256: kchess_upstream::human_model::SHA256.to_string(),
        }
    }

    fn pinned(&self) -> PinnedFile<'_> {
        PinnedFile {
            name: kchess_upstream::human_model::FILE,
            url: &self.url,
            bytes: self.bytes,
            sha256: &self.sha256,
        }
    }
}

pub fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("human-model")
}

#[derive(Default)]
struct State {
    running: Option<CancellationToken>,
    network: Option<Arc<Network>>,
}

struct Inner {
    host: Arc<dyn Host>,
    meter: Arc<dyn Meter>,
    directory: PathBuf,
    file: ModelFile,
    state: Mutex<State>,
    changing: tokio::sync::Mutex<()>,
    closing: CancellationToken,
}

#[derive(Clone)]
pub struct HumanModel {
    inner: Arc<Inner>,
}

impl HumanModel {
    pub fn new(
        host: Arc<dyn Host>,
        meter: Arc<dyn Meter>,
        directory: PathBuf,
        file: ModelFile,
    ) -> HumanModel {
        HumanModel {
            inner: Arc::new(Inner {
                host,
                meter,
                directory,
                file,
                state: Mutex::new(State::default()),
                changing: tokio::sync::Mutex::new(()),
                closing: CancellationToken::new(),
            }),
        }
    }

    pub async fn installed(&self) -> bool {
        pinned_file::present(&self.inner.directory, &self.inner.file.pinned()).await
    }

    pub async fn status(&self) -> HumanModelStatus {
        HumanModelStatus {
            installed: self.installed().await,
            bytes: self.inner.file.bytes,
            busy: lock(&self.inner.state).running.is_some(),
        }
    }

    pub async fn install(&self) -> Result<HumanModelStatus> {
        let Ok(_held) = self.inner.changing.try_lock() else {
            return Err(CoreError::new(
                kchess_contracts::said::THE_HUMAN_PLAY_MODEL_IS_ALREADY_DOWNLOADING,
            ));
        };
        if self.inner.closing.is_cancelled() {
            return Err(CoreError::new(kchess_contracts::said::KCHESS_IS_CLOSING));
        }
        let token = self.inner.closing.child_token();
        lock(&self.inner.state).running = Some(token.clone());
        let fetched = {
            let _ended = crate::tasks::on_drop(|| lock(&self.inner.state).running = None);
            self.fetch(&token).await
        };
        match fetched {
            Ok(()) => Ok(self.status().await),
            Err(_) if token.is_cancelled() => Ok(self.status().await),
            Err(cause) => {
                self.log(&format!("The download failed: {}", cause.message));
                Err(cause)
            }
        }
    }

    async fn fetch(&self, token: &CancellationToken) -> Result<()> {
        if self.installed().await {
            return Ok(());
        }
        let directory = &self.inner.directory;
        tokio::fs::create_dir_all(directory)
            .await
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_SAVE_THE_HUMAN_PLAY_MODEL,
                    cause,
                )
            })?;
        let client = download::client(&*self.inner.host, Some(SILENCE))?;
        let fetching = pinned_file::Fetching {
            client: &client,
            usage: download::Usage {
                meter: &*self.inner.meter,
                kind: UsageKind::Analysis,
            },
            token,
            words: &WORDS,
        };
        pinned_file::fetch(fetching, &self.inner.file.pinned(), directory, &|_| {}).await
    }

    pub fn cancel(&self) {
        if let Some(token) = &lock(&self.inner.state).running {
            token.cancel();
        }
    }

    pub async fn shutdown(&self) {
        self.inner.closing.cancel();
        let _ended = self.inner.changing.lock().await;
    }

    pub async fn delete(&self) -> Result<HumanModelStatus> {
        let Ok(_held) = self.inner.changing.try_lock() else {
            return Err(CoreError::new(
                kchess_contracts::said::THE_HUMAN_PLAY_MODEL_IS_ALREADY_DOWNLOADING,
            ));
        };
        lock(&self.inner.state).network = None;
        match tokio::fs::remove_dir_all(&self.inner.directory).await {
            Ok(()) => {}
            Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => {}
            Err(cause) => {
                return Err(CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_DELETE_THE_HUMAN_PLAY_MODEL,
                    cause,
                ));
            }
        }
        Ok(self.status().await)
    }

    pub async fn chances(&self, pos: Chess, rating: u32) -> Option<Vec<HumanChance>> {
        if !self.installed().await {
            return None;
        }
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let answered = this
                .network()
                .and_then(|network| network.chances(&pos, rating));
            match answered {
                Ok(chances) if !chances.is_empty() => Some(chances),
                Ok(_) => None,
                Err(cause) => {
                    this.log(&format!("The model could not be used: {cause:#}"));
                    None
                }
            }
        })
        .await
        .ok()?
    }

    fn network(&self) -> tract_onnx::prelude::TractResult<Arc<Network>> {
        if let Some(network) = &lock(&self.inner.state).network {
            return Ok(Arc::clone(network));
        }
        let path = self
            .inner
            .directory
            .join(kchess_upstream::human_model::FILE);
        let network = Arc::new(Network::read(&path)?);
        lock(&self.inner.state).network = Some(Arc::clone(&network));
        Ok(network)
    }

    fn log(&self, message: &str) {
        self.inner.host.log(Level::Warn, "human-model", message);
    }
}
