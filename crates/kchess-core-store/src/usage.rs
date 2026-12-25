use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::host::{Host, Level};
use crate::store::{self, Database, usage::UsageRow};
use kchess_contracts::error::Result;
use kchess_contracts::types::{AccountStorage, Keyed, UsageReport};

pub(crate) const FLUSH_EVERY: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default)]
struct Cell {
    requests: i64,
    bytes_in: i64,
}

#[derive(Default)]
struct Pending {
    cells: BTreeMap<(String, String), Cell>,
    timer: Option<JoinHandle<()>>,
}

pub struct UsageBatch {
    me: Weak<UsageBatch>,
    database: Arc<Database>,
    host: Arc<dyn Host>,
    data_dir: std::path::PathBuf,
    pending: Mutex<Pending>,
}

impl UsageBatch {
    pub fn new(
        database: Arc<Database>,
        host: Arc<dyn Host>,
        data_dir: std::path::PathBuf,
    ) -> Arc<UsageBatch> {
        Arc::new_cyclic(|me| UsageBatch {
            me: me.clone(),
            database,
            host,
            data_dir,
            pending: Mutex::new(Pending::default()),
        })
    }

    pub(crate) fn record(&self, account: &str, kind: &str, requests: i64, bytes: i64) {
        let immediate = {
            let mut pending = lock(&self.pending);
            let cell = pending
                .cells
                .entry((account.to_lowercase(), kind.to_string()))
                .or_default();
            cell.requests += requests;
            cell.bytes_in += bytes;
            match tokio::runtime::Handle::try_current() {
                Ok(handle) => {
                    if pending.timer.is_none()
                        && let Some(this) = self.me.upgrade()
                    {
                        pending.timer = Some(handle.spawn(async move {
                            tokio::time::sleep(FLUSH_EVERY).await;
                            lock(&this.pending).timer = None;
                            this.flush().await;
                        }));
                    }
                    false
                }
                Err(_) => true,
            }
        };
        if immediate {
            self.flush_sync();
        }
    }

    fn take_rows(&self) -> Vec<UsageRow> {
        std::mem::take(&mut lock(&self.pending).cells)
            .into_iter()
            .map(|((account, kind), cell)| UsageRow {
                account,
                kind,
                requests: cell.requests,
                bytes_in: cell.bytes_in,
            })
            .collect()
    }

    fn flush_sync(&self) {
        let rows = self.take_rows();
        if rows.is_empty() {
            return;
        }
        let count = rows.len();
        self.log_flush(
            self.database
                .write(|ctx| store::usage::flush_usage(ctx.db, &rows)),
            count,
        );
    }

    pub async fn flush(&self) {
        let rows = self.take_rows();
        if rows.is_empty() {
            return;
        }
        let count = rows.len();
        self.log_flush(
            self.database
                .write_async(move |ctx| store::usage::flush_usage(ctx.db, &rows))
                .await,
            count,
        );
    }

    fn log_flush(&self, result: Result<()>, count: usize) {
        if let Err(cause) = result {
            self.host.log(
                Level::Warn,
                "usage",
                &format!("Dropping usage batch: {count} {}", cause.message),
            );
        }
    }

    pub fn forget(&self, accounts: &[String]) {
        let mut pending = lock(&self.pending);
        pending
            .cells
            .retain(|(account, _), _| !accounts.iter().any(|name| name.to_lowercase() == *account));
    }

    pub async fn report(&self) -> Result<UsageReport> {
        self.flush().await;
        let mut report = self.database.read_async(store::usage::usage_report).await?;
        let dir = self.data_dir.clone();
        report.db_bytes = tokio::task::spawn_blocking(move || database_bytes(&dir))
            .await
            .map_err(|cause| {
                kchess_contracts::error::CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_MEASURE_THE_DATABASES,
                    cause,
                )
            })?;
        Ok(report)
    }

    pub async fn accounts_storage(&self) -> Result<Keyed<AccountStorage>> {
        self.database
            .read_async(store::usage::accounts_storage)
            .await
    }

    pub async fn reset(&self) -> Result<()> {
        lock(&self.pending).cells.clear();
        self.database
            .write_async(|ctx| store::usage::reset_usage(ctx.db))
            .await
    }

    pub fn close(&self) {
        let mut pending = lock(&self.pending);
        if let Some(timer) = pending.timer.take() {
            timer.abort();
        }
        pending.cells.clear();
    }
}

fn database_bytes(data_dir: &Path) -> u64 {
    ["kchess.db", "kchess.db-wal"]
        .iter()
        .map(|name| {
            std::fs::metadata(data_dir.join(name))
                .map(|meta| meta.len())
                .unwrap_or(0)
        })
        .sum()
}

use crate::tasks::lock;
use kchess_contracts::types::UsageKind;

pub use kchess_core_base::meter::{Meter, Unmetered};

#[doc(hidden)]
#[derive(Default)]
pub struct UsageLog(Mutex<Vec<Value>>);

impl UsageLog {
    pub fn counted(&self) -> Vec<Value> {
        lock(&self.0).clone()
    }
}

impl Meter for UsageLog {
    fn count(&self, account: &str, kind: UsageKind, requests: u64, bytes: u64) {
        lock(&self.0).push(
            json!({ "account": account, "category": kind, "requests": requests, "bytes": bytes }),
        );
    }
}

impl Meter for UsageBatch {
    fn count(&self, account: &str, kind: UsageKind, requests: u64, bytes: u64) {
        self.record(account, kind.as_str(), requests as i64, bytes as i64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_host::TestHost;
    use serde_json::json;
    use std::path::Path;

    fn batch(dir: &Path) -> Arc<UsageBatch> {
        let host: Arc<dyn Host> = TestHost::quiet();
        let database = Arc::new(Database::new(
            crate::host::Config::new(dir.to_path_buf()),
            Arc::clone(&host),
        ));
        UsageBatch::new(database, host, dir.to_path_buf())
    }

    #[tokio::test]
    async fn forgetting_an_account_drops_its_pending_counts() {
        let dir = tempfile::tempdir().expect("temp dir");
        let batch = batch(dir.path());
        batch.record("Alice", "games", 1, 10);
        batch.record("Bob", "games", 1, 20);
        batch.forget(&["ALICE".to_string()]);
        let report = json!(batch.report().await.expect("report"));
        assert!(report["accounts"].get("alice").is_none());
        assert_eq!(report["accounts"]["bob"]["total"]["bytesIn"], json!(20));
    }

    #[tokio::test]
    async fn a_reset_clears_pending_and_stored_counts() {
        let dir = tempfile::tempdir().expect("temp dir");
        let batch = batch(dir.path());
        batch.record("Alice", "games", 1, 10);
        batch.flush().await;
        batch.record("Alice", "games", 1, 10);
        batch.reset().await.expect("reset");
        let report = json!(batch.report().await.expect("report"));
        assert!(
            report["accounts"]
                .as_object()
                .is_some_and(|accounts| accounts.is_empty())
        );
    }
}
