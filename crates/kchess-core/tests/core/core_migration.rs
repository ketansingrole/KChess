use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, OnceLock, Weak};

use kchess_contracts::{CoreEvent, HostReply, HostRequest};
use kchess_core::{Config, Core, Host, Level};
use kchess_core_store::store::{Database, games};
use rusqlite::Connection;
use serde_json::json;

#[derive(Default)]
struct Sealer {
    core: OnceLock<Weak<Core>>,
    hold: std::sync::Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    asked: tokio::sync::Notify,
    refusals_left: std::sync::atomic::AtomicUsize,
    logs: std::sync::Mutex<Vec<String>>,
}

impl Host for Sealer {
    fn log(&self, _: Level, scope: &str, message: &str) {
        let line = format!("[{scope}] {message}");
        eprintln!("{line}");
        self.logs.lock().unwrap().push(line);
    }

    fn emit(&self, event: CoreEvent) {
        let CoreEvent::HostRequest(ask) = event else {
            return;
        };
        let Some(core) = self.core.get().and_then(Weak::upgrade) else {
            return;
        };
        let mut held = None;
        let answer = match ask.request {
            HostRequest::SecretsAvailable => HostReply::Value(json!(true)),
            HostRequest::SecretsEncrypt(login) => {
                self.asked.notify_one();
                held = self.hold.lock().unwrap().take();
                let refused = self
                    .refusals_left
                    .try_update(SeqCst, SeqCst, |left| left.checked_sub(1))
                    .is_ok();
                if refused {
                    HostReply::Error("The keychain refused.".into())
                } else {
                    HostReply::Value(json!(format!("sealed:{login}")))
                }
            }
            _ => HostReply::Error("Not in this test.".into()),
        };
        tokio::spawn(async move {
            if let Some(held) = held {
                held.await.ok();
            }
            core.host_reply(ask.id, answer).unwrap();
        });
    }
}

fn earlier_database(earlier: &tempfile::TempDir) -> std::path::PathBuf {
    let database = Database::new(
        Config::new(earlier.path().to_path_buf()),
        kchess_core_base::test_host::TestHost::quiet(),
    );
    database
        .read(|_| Ok(()))
        .expect("the earlier database opens");
    database.close();
    let legacy = earlier.path().join("kchess.db");
    Connection::open(&legacy)
        .and_then(|connection| {
            connection.execute_batch(
                "CREATE TABLE lichess_accounts (username TEXT, auth_kind TEXT, last_synced_at INTEGER);
                 INSERT INTO lichess_accounts VALUES ('Carol', 'oauth', 5);
                 CREATE TABLE lichess_tokens (username TEXT, token TEXT);
                 INSERT INTO lichess_tokens VALUES ('Carol', 'lip_carol');",
            )
        })
        .expect("the earlier database is written");
    legacy
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_earlier_databases_logins_are_sealed_and_removed_from_it() {
    let earlier = tempfile::tempdir().unwrap();
    let legacy = earlier_database(&earlier);
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Sealer::default());
    let config = Config {
        legacy_database_path: Some(legacy.clone()),
        ..Config::new(dir.path().to_path_buf())
    };
    let core = Arc::new(Core::open(config, Arc::clone(&host) as Arc<dyn Host>).unwrap());
    host.core.set(Arc::downgrade(&core)).unwrap();

    let data = core.call("loadData", vec![]).await.expect("loadData");
    assert_eq!(data["accounts"][0]["username"], json!("Carol"));
    assert_eq!(data["accounts"][0]["connected"], json!(true));
    let sealed = core
        .database_for_tests()
        .read(|c| games::token_ciphertext(c.db, "Carol"))
        .expect("the token");
    assert_eq!(sealed.as_deref(), Some("sealed:lip_carol"));
    let left: i64 = Connection::open(&legacy)
        .and_then(|earlier| {
            earlier.query_row("SELECT COUNT(*) FROM lichess_tokens", [], |row| row.get(0))
        })
        .expect("the earlier database");
    assert_eq!(left, 0, "the plaintext login is gone");
    core.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_import_whose_first_call_is_cancelled_still_seals_the_logins() {
    let earlier = tempfile::tempdir().unwrap();
    let legacy = earlier_database(&earlier);
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Sealer::default());
    let (release, held) = tokio::sync::oneshot::channel();
    *host.hold.lock().unwrap() = Some(held);
    let config = Config {
        legacy_database_path: Some(legacy),
        ..Config::new(dir.path().to_path_buf())
    };
    let core = Arc::new(Core::open(config, Arc::clone(&host) as Arc<dyn Host>).unwrap());
    host.core.set(Arc::downgrade(&core)).unwrap();

    let first = tokio::spawn({
        let core = Arc::clone(&core);
        async move { core.call("loadData", vec![]).await }
    });
    host.asked.notified().await;
    first.abort();
    let _ = first.await;
    release.send(()).unwrap();

    let data = core.call("loadData", vec![]).await.expect("loadData");
    assert_eq!(data["accounts"][0]["connected"], json!(true));
    let sealed = core
        .database_for_tests()
        .read(|c| games::token_ciphertext(c.db, "Carol"))
        .expect("the token");
    assert_eq!(sealed.as_deref(), Some("sealed:lip_carol"));
    core.close().await;
}

async fn start(
    dir: &std::path::Path,
    legacy: &std::path::Path,
    refuse: usize,
) -> (serde_json::Value, Option<String>) {
    let host = Arc::new(Sealer::default());
    host.refusals_left.store(refuse, SeqCst);
    let config = Config {
        legacy_database_path: Some(legacy.to_path_buf()),
        ..Config::new(dir.to_path_buf())
    };
    let core = Arc::new(Core::open(config, Arc::clone(&host) as Arc<dyn Host>).unwrap());
    host.core.set(Arc::downgrade(&core)).unwrap();
    let data = core.call("loadData", vec![]).await.expect("loadData");
    let sealed = core
        .database_for_tests()
        .read(|c| games::token_ciphertext(c.db, "Carol"))
        .expect("the token");
    core.close().await;
    (data["accounts"][0].clone(), sealed)
}

fn plaintext_logins(legacy: &std::path::Path) -> i64 {
    Connection::open(legacy)
        .and_then(|earlier| {
            earlier.query_row("SELECT COUNT(*) FROM lichess_tokens", [], |row| row.get(0))
        })
        .expect("the earlier database")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_login_the_keychain_refused_is_sealed_on_a_later_start() {
    let earlier = tempfile::tempdir().unwrap();
    let legacy = earlier_database(&earlier);
    let dir = tempfile::tempdir().unwrap();

    let (carol, sealed) = start(dir.path(), &legacy, 1).await;
    assert_eq!(carol["connected"], json!(false));
    assert_eq!(sealed, None);
    assert_eq!(plaintext_logins(&legacy), 1, "kept until sealed");

    let (carol, sealed) = start(dir.path(), &legacy, 0).await;
    assert_eq!(carol["connected"], json!(true));
    assert_eq!(sealed.as_deref(), Some("sealed:lip_carol"));
    assert_eq!(plaintext_logins(&legacy), 0, "gone once sealed");
}

fn import_without_sealing(dir: &std::path::Path, legacy: &std::path::Path) {
    let config = Config {
        legacy_database_path: Some(legacy.to_path_buf()),
        ..Config::new(dir.to_path_buf())
    };
    let database = Database::new(config, Arc::new(Sealer::default()));
    let data = database
        .write(|c| {
            kchess_core_store::store::import::migrate(c)?;
            games::load_app_data(c.db)
        })
        .expect("imported");
    assert!(!data.accounts[0].connected, "{data:?}");
    database.close();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_that_ended_after_the_import_seals_on_the_next() {
    let earlier = tempfile::tempdir().unwrap();
    let legacy = earlier_database(&earlier);
    let dir = tempfile::tempdir().unwrap();
    import_without_sealing(dir.path(), &legacy);
    let (carol, sealed) = start(dir.path(), &legacy, 0).await;
    assert_eq!(carol["connected"], json!(true));
    assert_eq!(sealed.as_deref(), Some("sealed:lip_carol"));
    assert_eq!(plaintext_logins(&legacy), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_login_unreadable_at_a_start_waits_for_the_next() {
    let earlier = tempfile::tempdir().unwrap();
    let legacy = earlier_database(&earlier);
    let dir = tempfile::tempdir().unwrap();
    let (carol, _) = start(dir.path(), &legacy, 1).await;
    assert_eq!(carol["connected"], json!(false));
    {
        let kept = earlier.path().join("kept.db");
        std::fs::rename(&legacy, &kept).unwrap();
        std::fs::write(&legacy, b"not a database at all, not even close to one").unwrap();
        let (carol, sealed) = start(dir.path(), &legacy, 0).await;
        assert_eq!((carol["connected"].clone(), sealed), (json!(false), None));
        std::fs::rename(&kept, &legacy).unwrap();
    }
    let (carol, sealed) = start(dir.path(), &legacy, 0).await;
    assert_eq!(carol["connected"], json!(true));
    assert_eq!(sealed.as_deref(), Some("sealed:lip_carol"));
    assert_eq!(plaintext_logins(&legacy), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_login_refused_at_every_start_is_given_up() {
    let earlier = tempfile::tempdir().unwrap();
    let legacy = earlier_database(&earlier);
    let dir = tempfile::tempdir().unwrap();
    for _ in 0..kchess_core_store::store::import::LEGACY_LOGIN_ATTEMPTS {
        let (carol, sealed) = start(dir.path(), &legacy, usize::MAX).await;
        assert_eq!((carol["connected"].clone(), sealed), (json!(false), None));
        assert_eq!(plaintext_logins(&legacy), 1);
    }
    let (carol, sealed) = start(dir.path(), &legacy, usize::MAX).await;
    assert_eq!((carol["connected"].clone(), sealed), (json!(false), None));
    assert_eq!(plaintext_logins(&legacy), 0, "given up");
    let (carol, sealed) = start(dir.path(), &legacy, 0).await;
    assert_eq!((carol["connected"].clone(), sealed), (json!(false), None));
}
