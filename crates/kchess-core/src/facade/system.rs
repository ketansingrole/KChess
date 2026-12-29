use std::sync::Arc;

use kchess_contracts::check::PicturePath;
use kchess_contracts::core_api::{AiApi as _, SystemApi};
use kchess_contracts::types::{
    AccountStorage, CustomThemeReport, Keyed, NetworkState, OwnPicture, OwnPictureOf, Revised,
    UsageReport,
};

use crate::core::Core;
use crate::host::Level;
use kchess_contracts::error::{CoreError, Result};

impl SystemApi for Core {
    async fn usage(&self) -> Result<UsageReport> {
        self.usage.report().await
    }

    async fn accounts_storage(&self) -> Result<Keyed<AccountStorage>> {
        self.usage.accounts_storage().await
    }

    async fn free_space(&self) -> Result<Option<u64>> {
        let data_dir = self.data_dir();
        Ok(
            tokio::task::spawn_blocking(move || kchess_host::disk::free_bytes(&data_dir))
                .await
                .ok()
                .flatten(),
        )
    }

    async fn profile_size(&self) -> Result<u64> {
        let data_dir = self.data_dir();
        tokio::task::spawn_blocking(move || kchess_host::disk::folder_bytes(&data_dir))
            .await
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::THE_PROFILES_SIZE_COULD_NOT_BE_READ,
                    cause,
                )
            })
    }

    async fn leftover_size(&self) -> Result<u64> {
        let data_dir = self.data_dir();
        tokio::task::spawn_blocking(move || crate::leftovers::bytes(&data_dir))
            .await
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::THE_EARLIER_VERSIONS_FILES_COULD_NOT_BE,
                    cause,
                )
            })
    }

    async fn remove_leftovers(&self) -> Result<()> {
        let data_dir = self.data_dir();
        tokio::task::spawn_blocking(move || crate::leftovers::remove(&data_dir))
            .await
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::THE_EARLIER_VERSIONS_FILES_COULD_NOT_BE_2,
                    cause,
                )
            })?
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::THE_EARLIER_VERSIONS_FILES_COULD_NOT_BE_2,
                    cause,
                )
            })
    }

    async fn reset_usage(&self) -> Result<()> {
        self.usage.reset().await
    }

    async fn delete_all_data(&self) -> Result<()> {
        self.claim.ask_to_erase()?;
        if let Err(cause) = self.sign_out(None).await {
            self.host.log(
                Level::Warn,
                "privacy",
                &format!(
                    "Signing out before deleting all data failed: {}",
                    cause.message
                ),
            );
        }
        if let Err(cause) = self.ai_disconnect().await {
            self.host.log(
                Level::Warn,
                "privacy",
                &format!(
                    "Disconnecting ChatGPT before deleting all data failed: {}",
                    cause.message
                ),
            );
        }
        self.capabilities.forget_credentials().await?;
        self.database.close_async().await;
        self.gamedb.close().await;
        crate::core::erase_keeping_the_mark(&self.claim, &*self.host);
        if let Some(legacy) = self.database.legacy_database() {
            crate::store::import::remove_legacy_database(legacy).map_err(|cause| {
                CoreError::caused_by(kchess_contracts::said::COULD_NOT_DELETE_KCHESSS_DATA, cause)
            })?;
        }
        Ok(())
    }

    async fn custom_themes(&self) -> Result<CustomThemeReport> {
        let (host, data_dir) = (Arc::clone(&self.host), self.data_dir());
        tokio::task::spawn_blocking(move || crate::themes::custom_themes(&*host, &data_dir))
            .await
            .map_err(|_| CoreError::new(kchess_contracts::said::CUSTOM_THEMES_COULD_NOT_BE_READ))?
    }

    async fn own_pictures(&self) -> Result<Vec<OwnPicture>> {
        let used = crate::own_pictures::used(&self.get_settings().await?);
        let (host, data_dir) = (Arc::clone(&self.host), self.data_dir());
        tokio::task::spawn_blocking(move || {
            crate::own_pictures::kept(&*host, &data_dir, &used, std::time::SystemTime::now())
        })
        .await
        .map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::THAT_PICTURE_COULD_NOT_BE_USED,
                cause,
            )
        })
    }

    async fn add_own_picture(&self, path: PicturePath, of: OwnPictureOf) -> Result<OwnPicture> {
        let data_dir = self.data_dir();
        tokio::task::spawn_blocking(move || {
            crate::own_pictures::add(&data_dir, std::path::Path::new(path.as_str()), of)
        })
        .await
        .map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::THAT_PICTURE_COULD_NOT_BE_USED,
                cause,
            )
        })?
    }

    async fn network(&self) -> Result<NetworkState> {
        let Some(connectivity) = self.host.connectivity() else {
            return Ok(NetworkState { online: true });
        };
        connectivity.watch(Arc::clone(&self.host));
        Ok(connectivity.state())
    }

    async fn watch_network(&self) -> Result<Revised<NetworkState>> {
        let Some(connectivity) = self.host.connectivity() else {
            return Ok(Revised {
                revision: 0,
                value: NetworkState { online: true },
            });
        };
        connectivity.watch(Arc::clone(&self.host));
        Ok(connectivity.revised())
    }

    async fn until_lichess_answers(&self) -> Result<()> {
        self.services.until_lichess_answers().await
    }
}
