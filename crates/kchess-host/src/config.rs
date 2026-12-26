use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const PROFILE_LOCK: &str = "profile.lock";

pub fn wait_until_profile_free(profile: &Path) -> std::io::Result<()> {
    match std::fs::OpenOptions::new()
        .read(true)
        .open(profile.join(PROFILE_LOCK))
    {
        Ok(lock) => lock.lock_shared(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    #[serde(skip)]
    pub data_dir: PathBuf,
    pub legacy_database_path: Option<PathBuf>,
    pub bundled_engine_path: Option<PathBuf>,
    pub variant_engine_path: Option<PathBuf>,
    pub managed_engine_dir: Option<PathBuf>,
    pub voice_helper_path: Option<PathBuf>,
    pub system_credentials: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub test: Option<TestSwitches>,
}

impl Config {
    pub fn new(data_dir: PathBuf) -> Config {
        Config {
            data_dir,
            ..Config::default()
        }
    }

    pub fn test_switches(&self) -> Option<&TestSwitches> {
        self.test.as_ref().filter(|_| crate::dev_overrides())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TestSwitches {
    pub lichess_origin: Option<String>,
    pub chesscom_origin: Option<String>,
    pub openai_origin: Option<String>,
    pub voice_model: Option<TestVoiceModel>,
    pub voice_audio: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestVoiceModel {
    pub archive: PathBuf,
    pub name: String,
    pub sha256: String,
}

impl TestSwitches {
    pub fn from_vars(honoured: bool, var: impl Fn(&str) -> Option<String>) -> Option<TestSwitches> {
        let var = |name: &str| var(name).filter(|value| !value.is_empty());
        if !honoured || var("KCHESS_STORE_DEBUG").as_deref() != Some("1") {
            return None;
        }
        let origin = |name: &str| var(name).map(|origin| origin.trim_end_matches('/').to_string());
        let voice_model = match (
            var("KCHESS_TEST_VOICE_ARCHIVE"),
            var("KCHESS_TEST_VOICE_NAME"),
            var("KCHESS_TEST_VOICE_SHA256"),
        ) {
            (Some(archive), Some(name), Some(sha256)) => Some(TestVoiceModel {
                archive: PathBuf::from(archive),
                name,
                sha256,
            }),
            _ => None,
        };
        Some(TestSwitches {
            lichess_origin: origin("KCHESS_TEST_LICHESS_BASE"),
            chesscom_origin: origin("KCHESS_TEST_CHESSCOM_BASE"),
            openai_origin: None,
            voice_model,
            voice_audio: var("KCHESS_TEST_VOICE_AUDIO").map(PathBuf::from),
        })
    }
}
