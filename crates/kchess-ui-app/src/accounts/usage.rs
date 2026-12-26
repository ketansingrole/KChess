use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{Context, Task};
use kchess_contracts::calls;
use kchess_contracts::types::{AccountStorage, Keyed, UsageReport};

use super::Accounts;
use crate::core::AppCore;
use crate::loading::{Epoch, Turn};
use crate::log::ResultExt as _;
use crate::timer::Debounce;

#[derive(Default)]
pub(super) struct Storage {
    last_read: Option<Keyed<AccountStorage>>,
    places_showing_it: Rc<()>,
    reads: Epoch,
    later: Debounce,
}

pub const MEASURED_UNSEEN_AFTER: Duration = Duration::from_secs(10);

pub struct StorageShown {
    _counted_while_held: Rc<()>,
}

impl Accounts {
    pub fn downloaded(&self, username: &str) -> f64 {
        self.usage
            .accounts
            .get(&username.to_lowercase())
            .map_or(0.0, |account| account.total.bytes_in as f64)
    }

    pub fn storage(&self) -> Option<&Keyed<AccountStorage>> {
        self.storage.last_read.as_ref()
    }

    pub fn stored(&self, username: &str) -> Option<(f64, f64)> {
        let storage = self
            .storage()?
            .get(&username.to_lowercase())
            .copied()
            .unwrap_or_default();
        Some((
            storage.games as f64,
            (storage.bytes + storage.cache_bytes) as f64,
        ))
    }

    pub fn show_storage(&mut self, cx: &mut Context<Self>) -> StorageShown {
        let shown = StorageShown {
            _counted_while_held: Rc::clone(&self.storage.places_showing_it),
        };
        if self.refreshing.as_ref().is_none_or(Task::is_ready) {
            self.read_storage(cx);
        }
        shown
    }

    pub(super) fn follow_storage(&mut self, cx: &mut Context<Self>) {
        if Rc::strong_count(&self.storage.places_showing_it) > 1 {
            self.read_storage(cx);
        } else {
            self.storage
                .later
                .restart(MEASURED_UNSEEN_AFTER, cx, Self::read_storage);
        }
    }

    fn read_storage(&mut self, cx: &mut Context<Self>) {
        self.storage.later.cancel();
        let read = self.storage.reads.start();
        let storage = cx.global::<AppCore>().lookup(calls::AccountsStorage {});
        let task = cx.spawn(async move |this, cx| {
            let storage = storage.await.warn_on_err();
            this.update(cx, |this, cx| {
                if !this.storage.reads.is_current(read) {
                    return;
                }
                match storage {
                    Some(storage) => this.storage.last_read = Some(storage),
                    None => {
                        this.storage.last_read.get_or_insert_default();
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.storage.reads.hold(task);
    }

    pub(super) fn adopt_usage(
        &mut self,
        turn: Turn,
        usage: Result<UsageReport, kchess_contracts::CoreError>,
    ) {
        if self.usage_reads.is_current(turn)
            && let Some(usage) = usage.warn_on_err()
        {
            self.usage = usage;
        }
    }

    pub(super) fn total_downloaded(&self) -> f64 {
        self.usage
            .accounts
            .iter()
            .map(|(_, account)| account.total.bytes_in as f64)
            .sum()
    }
}
