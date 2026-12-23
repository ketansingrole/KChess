use kchess_contracts::check::{EnginePath, SettingsFilePath, check};
use kchess_contracts::core_api::SettingsApi;
use kchess_contracts::setting_key::SettingKey;
use kchess_contracts::types::{AppData, CoreSettings, Settings};

use crate::core::Core;
use kchess_contracts::error::{CoreError, Result};

impl SettingsApi for Core {
    async fn load_data(&self) -> Result<AppData> {
        self.app_data().await
    }

    async fn stored_settings(&self) -> Result<CoreSettings> {
        Ok(self.get_settings().await?.core())
    }

    async fn desktop_settings(&self) -> Result<Settings> {
        self.get_settings().await
    }

    async fn save_settings(&self, settings: CoreSettings) -> Result<CoreSettings> {
        let _writing = self.settings_writes.lock().await;
        let mut merged = self.get_settings().await?.into_inner();
        merged.core = settings.into_inner();
        Ok(self.persist_settings(Settings::new(merged)?).await?.core())
    }

    async fn save_engine_path(&self, path: EnginePath) -> Result<CoreSettings> {
        let _writing = self.settings_writes.lock().await;
        let mut merged = self.get_settings().await?.into_inner();
        merged.core.engine_path = path.as_str().to_string();
        Ok(self.persist_settings(Settings::new(merged)?).await?.core())
    }

    async fn save_desktop_settings(
        &self,
        settings: Settings,
        base: Option<Settings>,
    ) -> Result<Settings> {
        let _writing = self.settings_writes.lock().await;
        let settings = match base {
            Some(base) => {
                let mut merged = self.get_settings().await?.into_inner();
                for key in SettingKey::ALL {
                    if !key.same(&settings, &base) {
                        key.copy(&settings, &mut merged);
                    }
                }
                Settings::new(merged)?
            }
            None => settings,
        };
        self.persist_settings(settings).await
    }

    async fn settings_export(&self, path: SettingsFilePath) -> Result<()> {
        let settings = self.get_settings().await?;
        let text = serde_json::to_string_pretty(&serde_json::json!({
            BACKUP_KEY: settings,
        }))
        .map_err(|cause| {
            CoreError::caused_by(kchess_contracts::said::COULD_NOT_WRITE_THE_SETTINGS, cause)
        })?;
        kchess_core_base::disk::replace_file(std::path::Path::new(path.as_str()), |out| {
            out.write_all(text.as_bytes())
        })
        .map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_SAVE_THE_SETTINGS_THERE,
                cause,
            )
        })
    }

    async fn settings_import(&self, path: SettingsFilePath) -> Result<Settings> {
        let mut restored = read_backup(std::path::Path::new(path.as_str()))?.into_inner();
        let _writing = self.settings_writes.lock().await;
        let current = self.get_settings().await?;
        for key in [SettingKey::EnginePath, SettingKey::SecondEnginePath] {
            key.copy(&current, &mut restored);
        }
        self.persist_settings(Settings::new(restored)?).await
    }
}

const BACKUP_KEY: &str = "kchessSettings";

fn read_backup(path: &std::path::Path) -> Result<Settings> {
    const UNREADABLE: kchess_contracts::said::Said =
        kchess_contracts::said::THAT_FILE_IS_NOT_A_KCHESS_SETTINGS;
    let size = std::fs::metadata(path)
        .map_err(|cause| {
            CoreError::caused_by(kchess_contracts::said::COULD_NOT_READ_THAT_FILE, cause)
        })?
        .len();
    if size > 1024 * 1024 {
        return Err(CoreError::new(UNREADABLE));
    }
    let text = std::fs::read_to_string(path).map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_READ_THAT_FILE, cause)
    })?;
    let mut value: serde_json::Value =
        serde_json::from_str(&text).map_err(|_| CoreError::new(UNREADABLE))?;
    let settings = value
        .get_mut(BACKUP_KEY)
        .map(serde_json::Value::take)
        .ok_or_else(|| CoreError::new(UNREADABLE))?;
    check::<Settings>(settings).map_err(CoreError::new)
}
