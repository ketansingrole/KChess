use kchess_contracts::{CoreEvent, HostAsk, HostReply, HostRequest};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use kchess_core::net::Transport;
use kchess_core::{Config, Core, Host, Level, TestSwitches};
use kchess_core_store::store::games;
use serde_json::{Value, json};

pub const ALICE_LOGIN: &str = "Bearer lip_alice";

pub type Browser = Box<dyn Fn(String) + Send + Sync>;

#[derive(Default)]
pub struct SignedIn {
    core: OnceLock<Weak<Core>>,
    pub logs: Mutex<Vec<String>>,
    pub events: Mutex<Vec<(String, Value)>>,
    transport: Option<Arc<dyn Transport>>,
    pub browser: Mutex<Option<Browser>>,
}

impl Host for SignedIn {
    fn transport(&self) -> Option<Arc<dyn Transport>> {
        self.transport.clone()
    }

    fn log(&self, _: Level, scope: &str, message: &str) {
        self.logs
            .lock()
            .unwrap()
            .push(format!("[{scope}] {message}"));
    }

    fn emit(&self, event: CoreEvent) {
        let (event, payload) = (event.name(), event.into_payload().unwrap());
        if event != "host:request" {
            self.events
                .lock()
                .unwrap()
                .push((event.to_string(), payload));
            return;
        }
        let Some(core) = self.core.get().and_then(Weak::upgrade) else {
            return;
        };
        let Ok(ask) = serde_json::from_value::<HostAsk>(payload) else {
            return;
        };
        let answer = match ask.request {
            HostRequest::SecretsDecrypt(sealed) => HostReply::Value(json!(sealed)),
            HostRequest::SecretsEncrypt(plain) => HostReply::Value(json!(plain)),
            HostRequest::SecretsAvailable => HostReply::Value(json!(true)),
            HostRequest::OpenExternal(url) => match self.browser.lock().unwrap().as_ref() {
                Some(browser) => {
                    browser(url);
                    HostReply::done()
                }
                None => HostReply::Error("Not in this test.".into()),
            },
            _ => HostReply::Error("Not in this test.".into()),
        };
        tokio::spawn(async move {
            core.host_reply(ask.id, answer).unwrap();
        });
    }
}

pub struct Profile {
    pub core: Arc<Core>,
    pub host: Arc<SignedIn>,
    _dir: tempfile::TempDir,
}

impl Profile {
    pub fn events(&self) -> Vec<(String, Value)> {
        self.host.events.lock().unwrap().clone()
    }

    pub fn connect(&self, name: &str, login: &str) {
        self.core
            .database_for_tests()
            .write(|c| {
                games::add_account(c.db, name, true)?;
                games::import_token_ciphertext(c.db, Some(name), login)
            })
            .unwrap();
    }
}

pub async fn open(base: &str) -> Profile {
    open_switched(TestSwitches {
        lichess_origin: Some(base.to_string()),
        ..TestSwitches::default()
    })
}

pub async fn open_with_chesscom(base: &str) -> Profile {
    open_switched(TestSwitches {
        lichess_origin: Some(base.to_string()),
        chesscom_origin: Some(base.to_string()),
        ..TestSwitches::default()
    })
}

pub fn open_with_openai_alone(base: &str) -> Profile {
    let profile = open_switched(TestSwitches {
        openai_origin: Some(base.to_string()),
        ..TestSwitches::default()
    });
    profile
        .core
        .database_for_tests()
        .write(|c| games::remove_account(c.db, "Alice"))
        .unwrap();
    profile
}

pub fn open_simulated(origin: &str, transport: Arc<dyn Transport>) -> Profile {
    let switches = TestSwitches {
        lichess_origin: Some(origin.to_string()),
        ..TestSwitches::default()
    };
    open_on(switches, Some(transport))
}

fn open_switched(switches: TestSwitches) -> Profile {
    open_on(switches, None)
}

fn open_on(switches: TestSwitches, transport: Option<Arc<dyn Transport>>) -> Profile {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(SignedIn {
        transport,
        ..SignedIn::default()
    });
    let config = Config {
        test: Some(switches),
        ..Config::new(dir.path().to_path_buf())
    };
    let core = Arc::new(Core::open(config, Arc::clone(&host) as Arc<dyn Host>).unwrap());
    host.core.set(Arc::downgrade(&core)).unwrap();
    core.database_for_tests()
        .write(|c| {
            games::add_account(c.db, "Alice", true)?;
            games::import_token_ciphertext(c.db, Some("Alice"), "lip_alice")
        })
        .unwrap();
    Profile {
        core,
        host,
        _dir: dir,
    }
}
