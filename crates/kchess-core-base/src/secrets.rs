use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use kchess_contracts::error::{CoreError, Result};
use kchess_host::disk::IoResultExt as _;

pub(crate) const SEALED: &str = "kcs1:";
const SERVICE: &str = "KChess";
const ID_FILE: &str = "credentials.id";
const TEST_KEY_FILE: &str = "credentials.test-key";
const NONCE: usize = 12;
const TAG: usize = 16;

const UNAVAILABLE: kchess_contracts::said::Said =
    kchess_contracts::said::OS_CREDENTIAL_STORAGE_IS_UNAVAILABLE_UNLOCK_THE;

pub(crate) fn is_sealed(text: &str) -> bool {
    text.starts_with(SEALED)
}

pub(crate) trait KeyStore: Send + Sync {
    fn available(&self) -> bool;
    fn read(&self) -> Result<Option<String>>;
    fn write(&self, key: &str) -> Result<()>;
    fn remove(&self) -> Result<()>;
}

pub struct Credentials {
    keys: Box<dyn KeyStore>,
    key: Mutex<Option<[u8; 32]>>,
}

impl Credentials {
    pub fn for_profile(data_dir: &Path, in_file: bool) -> Credentials {
        if in_file {
            return Credentials::new(Box::new(FileKeys(data_dir.join(TEST_KEY_FILE))));
        }
        Credentials::new(Box::new(SystemKeys {
            data_dir: data_dir.to_path_buf(),
        }))
    }

    pub(crate) fn new(keys: Box<dyn KeyStore>) -> Credentials {
        Credentials {
            keys,
            key: Mutex::new(None),
        }
    }

    pub(crate) fn available(&self) -> bool {
        self.keys.available()
    }

    pub(crate) fn seal(&self, plain: &str) -> Result<String> {
        if !self.available() {
            return Err(CoreError::new(
                kchess_contracts::said::OS_CREDENTIAL_ENCRYPTION_IS_UNAVAILABLE,
            ));
        }
        let key = self.key(true)?;
        let mut nonce = [0u8; NONCE];
        getrandom::fill(&mut nonce).map_err(|e| {
            CoreError::caused_by(
                kchess_contracts::said::THE_CREDENTIAL_COULD_NOT_BE_ENCRYPTED,
                e,
            )
        })?;
        let sealed = cipher(&key)
            .encrypt(&nonce.into(), plain.as_bytes())
            .map_err(|_| {
                CoreError::new(kchess_contracts::said::THE_CREDENTIAL_COULD_NOT_BE_ENCRYPTED)
            })?;
        let mut data = nonce.to_vec();
        data.extend_from_slice(&sealed);
        Ok(format!("{SEALED}{}", STANDARD.encode(data)))
    }

    pub(crate) fn open(&self, sealed: &str) -> Result<String> {
        let invalid = || CoreError::new(kchess_contracts::said::INVALID_ENCRYPTED_CREDENTIAL);
        let data = sealed
            .strip_prefix(SEALED)
            .and_then(|body| STANDARD.decode(body).ok())
            .filter(|data| data.len() >= NONCE + TAG)
            .ok_or_else(invalid)?;
        if !self.available() {
            return Err(CoreError::new(
                kchess_contracts::said::OS_CREDENTIAL_ENCRYPTION_IS_UNAVAILABLE,
            ));
        }
        let key = self.key(false)?;
        let plain = cipher(&key)
            .decrypt(
                &Nonce::try_from(&data[..NONCE]).map_err(|_| invalid())?,
                &data[NONCE..],
            )
            .map_err(|_| {
                CoreError::new(kchess_contracts::said::A_SAVED_CREDENTIAL_COULD_NOT_BE_READ)
            })?;
        String::from_utf8(plain).map_err(|_| invalid())
    }

    pub fn forget(&self) -> Result<()> {
        *crate::tasks::lock(&self.key) = None;
        self.keys.remove()
    }

    fn key(&self, create: bool) -> Result<[u8; 32]> {
        let mut cached = crate::tasks::lock(&self.key);
        if let Some(key) = *cached {
            return Ok(key);
        }
        let stored = match self.keys.read()? {
            Some(stored) => stored,
            None if !create => {
                return Err(CoreError::new(
                    kchess_contracts::said::THE_KCHESS_CREDENTIAL_KEY_IS_UNAVAILABLE_RECONNECT,
                ));
            }
            None => {
                let mut bytes = [0u8; 32];
                getrandom::fill(&mut bytes).map_err(|e| {
                    CoreError::caused_by(
                        kchess_contracts::said::COULD_NOT_CREATE_THE_CREDENTIAL_KEY,
                        e,
                    )
                })?;
                let created = kchess_delta::hex(&bytes);
                self.keys.write(&created)?;
                if self.keys.read()?.as_deref() != Some(created.as_str()) {
                    return Err(CoreError::new(
                        kchess_contracts::said::THE_OS_CREDENTIAL_KEY_COULD_NOT_BE,
                    ));
                }
                created
            }
        };
        let key = unhex(&stored)
            .ok_or_else(|| CoreError::new(kchess_contracts::said::INVALID_KCHESS_CREDENTIAL_KEY))?;
        *cached = Some(key);
        Ok(key)
    }
}

fn cipher(key: &[u8; 32]) -> Aes256Gcm {
    Aes256Gcm::new(&Key::<Aes256Gcm>::from(*key))
}

fn unhex(text: &str) -> Option<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut key = [0u8; 32];
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(key)
}

fn write_private(path: &Path, text: &str) -> Result<()> {
    kchess_host::disk::write_private(path, text.as_bytes()).map_err(|e| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_READ_OR_SAVE_THE_CREDENTIAL,
            e,
        )
    })
}

fn read_optional(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text.trim().to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_READ_OR_SAVE_THE_CREDENTIAL,
            e,
        )),
    }
}

struct SystemKeys {
    data_dir: PathBuf,
}

impl SystemKeys {
    fn account(&self, create: bool) -> Result<Option<String>> {
        let path = self.data_dir.join(ID_FILE);
        let id = match read_optional(&path)? {
            Some(id) => id,
            None if !create => return Ok(None),
            None => {
                let mut bytes = [0u8; 16];
                getrandom::fill(&mut bytes).map_err(|e| {
                    CoreError::caused_by(
                        kchess_contracts::said::COULD_NOT_CREATE_THE_CREDENTIAL_KEY,
                        e,
                    )
                })?;
                let id = kchess_delta::hex(&bytes);
                write_private(&path, &id)?;
                id
            }
        };
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(CoreError::new(
                kchess_contracts::said::INVALID_KCHESS_CREDENTIAL_KEY,
            ));
        }
        Ok(Some(format!("credentials-{id}")))
    }

    fn entry(account: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(SERVICE, account).map_err(|_| CoreError::new(UNAVAILABLE))
    }
}

impl KeyStore for SystemKeys {
    fn available(&self) -> bool {
        keyring::Entry::store_status().is_ok()
    }

    fn read(&self) -> Result<Option<String>> {
        let Some(account) = self.account(false)? else {
            return Ok(None);
        };
        match Self::entry(&account)?.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(CoreError::new(UNAVAILABLE)),
        }
    }

    fn write(&self, key: &str) -> Result<()> {
        let account = self
            .account(true)?
            .ok_or_else(|| CoreError::new(UNAVAILABLE))?;
        Self::entry(&account)?
            .set_password(key)
            .map_err(|_| CoreError::new(UNAVAILABLE))
    }

    fn remove(&self) -> Result<()> {
        let Some(account) = self.account(false)? else {
            return Ok(());
        };
        match Self::entry(&account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(CoreError::new(
                kchess_contracts::said::COULD_NOT_REMOVE_KCHESSS_KEY_FROM_THE,
            )),
        }
    }
}

struct FileKeys(PathBuf);

impl KeyStore for FileKeys {
    fn available(&self) -> bool {
        true
    }

    fn read(&self) -> Result<Option<String>> {
        read_optional(&self.0)
    }

    fn write(&self, key: &str) -> Result<()> {
        write_private(&self.0, key)
    }

    fn remove(&self) -> Result<()> {
        std::fs::remove_file(&self.0).ok_if_missing().map_err(|e| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_READ_OR_SAVE_THE_CREDENTIAL,
                e,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[derive(Default)]
    struct Memory {
        key: Mutex<Option<String>>,
        fail: std::sync::atomic::AtomicBool,
        drop_writes: bool,
    }

    impl KeyStore for Arc<Memory> {
        fn available(&self) -> bool {
            true
        }
        fn read(&self) -> Result<Option<String>> {
            if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(CoreError::new(UNAVAILABLE));
            }
            Ok(self.key.lock().unwrap().clone())
        }
        fn write(&self, key: &str) -> Result<()> {
            if !self.drop_writes {
                *self.key.lock().unwrap() = Some(key.to_string());
            }
            Ok(())
        }
        fn remove(&self) -> Result<()> {
            *self.key.lock().unwrap() = None;
            Ok(())
        }
    }

    #[test]
    fn a_forgotten_key_leaves_no_token_readable_and_is_gone_from_the_store() {
        let memory = Arc::new(Memory::default());
        let credentials = Credentials::new(Box::new(Arc::clone(&memory)));
        let sealed = credentials.seal("lip_token").unwrap();
        credentials.forget().unwrap();
        assert_eq!(*memory.key.lock().unwrap(), None);
        assert!(credentials.open(&sealed).is_err());
        credentials.forget().unwrap();
    }

    #[test]
    fn a_forgotten_test_key_file_is_removed() {
        let dir = std::env::temp_dir().join(format!("kchess-forget-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let credentials = Credentials::for_profile(&dir, true);
        credentials.seal("lip_token").unwrap();
        assert!(dir.join(TEST_KEY_FILE).exists());
        credentials.forget().unwrap();
        assert!(!dir.join(TEST_KEY_FILE).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_sealed_token_opens_with_the_same_key_in_another_app() {
        let memory = Arc::new(Memory::default());
        let sealed = Credentials::new(Box::new(Arc::clone(&memory)))
            .seal("lip_token")
            .unwrap();
        assert!(is_sealed(&sealed));
        assert!(!sealed.contains("lip_token"));
        let other = Credentials::new(Box::new(Arc::clone(&memory)));
        assert_eq!(other.open(&sealed).unwrap(), "lip_token");
    }

    #[test]
    fn sealing_twice_gives_different_text() {
        let credentials = Credentials::new(Box::new(Arc::new(Memory::default())));
        assert_ne!(
            credentials.seal("t").unwrap(),
            credentials.seal("t").unwrap()
        );
    }

    #[test]
    fn opening_never_creates_a_key() {
        let memory = Arc::new(Memory::default());
        let sealed = Credentials::new(Box::new(Arc::new(Memory::default())))
            .seal("lip_token")
            .unwrap();
        let error = Credentials::new(Box::new(Arc::clone(&memory)))
            .open(&sealed)
            .unwrap_err();
        assert_eq!(
            error.message,
            "The KChess credential key is unavailable. Reconnect your account."
        );
        assert!(memory.key.lock().unwrap().is_none());
    }

    #[test]
    fn a_locked_store_is_an_error_and_keeps_the_key() {
        let memory = Arc::new(Memory::default());
        *memory.key.lock().unwrap() = Some("ab".repeat(32));
        memory.fail.store(true, std::sync::atomic::Ordering::SeqCst);
        let error = Credentials::new(Box::new(Arc::clone(&memory)))
            .seal("t")
            .unwrap_err();
        assert_eq!(error.said, UNAVAILABLE);
        memory
            .fail
            .store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            memory.key.lock().unwrap().as_deref(),
            Some("ab".repeat(32).as_str())
        );
    }

    #[test]
    fn a_store_that_drops_the_key_fails_the_login() {
        let memory = Arc::new(Memory {
            drop_writes: true,
            ..Memory::default()
        });
        let error = Credentials::new(Box::new(memory)).seal("t").unwrap_err();
        assert_eq!(
            error.message,
            "The OS credential key could not be saved. Retry login."
        );
    }

    #[test]
    fn tampered_or_foreign_text_is_refused() {
        let credentials = Credentials::new(Box::new(Arc::new(Memory::default())));
        let sealed = credentials.seal("lip_token").unwrap();
        let mut bytes = STANDARD.decode(&sealed[SEALED.len()..]).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        let tampered = format!("{SEALED}{}", STANDARD.encode(bytes));
        assert_eq!(
            credentials.open(&tampered).unwrap_err().message,
            "A saved credential could not be read. Reconnect your account."
        );
        assert_eq!(
            credentials.open("djEwAAAA").unwrap_err().message,
            "Invalid encrypted credential."
        );
        assert_eq!(
            credentials.open("kcs1:AAAA").unwrap_err().message,
            "Invalid encrypted credential."
        );
    }

    #[test]
    fn the_test_key_file_is_private_and_reused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(TEST_KEY_FILE);
        let sealed = Credentials::new(Box::new(FileKeys(path.clone())))
            .seal("lip_token")
            .unwrap();
        let reopened = Credentials::new(Box::new(FileKeys(path.clone())));
        assert_eq!(reopened.open(&sealed).unwrap(), "lip_token");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_credential_file_is_replaced_whole_and_stays_private() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(ID_FILE);
        std::fs::write(&path, "an older, longer id that must not show through").unwrap();
        write_private(&path, "abc").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "abc");
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [std::ffi::OsString::from(ID_FILE)]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_profile_id_names_the_key_and_is_reused() {
        let dir = tempfile::tempdir().unwrap();
        let keys = SystemKeys {
            data_dir: dir.path().to_path_buf(),
        };
        assert_eq!(keys.account(false).unwrap(), None);
        let created = keys.account(true).unwrap().unwrap();
        assert!(created.starts_with("credentials-"));
        assert_eq!(keys.account(false).unwrap(), Some(created));
        std::fs::write(dir.path().join(ID_FILE), "../escape").unwrap();
        assert_eq!(
            keys.account(false).unwrap_err().message,
            "Invalid KChess credential key."
        );
    }
}
