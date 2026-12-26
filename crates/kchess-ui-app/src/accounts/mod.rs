mod chesscom;
mod details;
mod login;
mod online;
mod picker;
mod players;
mod reads;
mod syncs;
#[cfg(test)]
mod testing;
mod usage;

pub use online::set_active_account;
pub use picker::{account_choices, account_label, fill_account_select};
pub use usage::{MEASURED_UNSEEN_AFTER, StorageShown};

use kchess_ui::notice::PushNotice as _;
use std::collections::HashMap;

use gpui_kit::{App, AppContext as _, Entity, Global, SharedString, Window};
use kchess_contracts::types::{
    Account, AppData, ChesscomAccount, LoginCheck, ProfileArea, UsageReport,
};

use crate::core::Reads;
use crate::loading::Epoch;

pub struct Accounts {
    pub data: Option<AppData>,
    pub usage: UsageReport,
    pub chesscom: Vec<ChesscomAccount>,
    pub login_checks: Vec<LoginCheck>,
    details: HashMap<String, AccountDetails>,
    details_asked: std::collections::HashSet<String>,
    pub busy: bool,
    syncs: usize,
    reads: Reads,
    refreshing: Option<gpui_kit::Task<()>>,
    usage_reads: Epoch,
    storage: usage::Storage,
    login_reads: Epoch,
    kid_writes: HashMap<String, Epoch>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountDetails {
    pub kid: Option<bool>,
}

#[derive(Clone)]
pub struct AccountsHandle(pub Entity<Accounts>);

impl Global for AccountsHandle {}

pub fn init(cx: &mut App) {
    let accounts = cx.new(|cx| {
        crate::prefs::observe(cx, |prefs| prefs.online_account.clone());
        Accounts {
            data: None,
            usage: UsageReport::default(),
            chesscom: Vec::new(),
            login_checks: Vec::new(),
            details: HashMap::new(),
            details_asked: std::collections::HashSet::new(),
            busy: false,
            syncs: 0,
            reads: Reads::default(),
            refreshing: None,
            usage_reads: Epoch::default(),
            storage: usage::Storage::default(),
            login_reads: Epoch::default(),
            kid_writes: HashMap::new(),
        }
    });
    cx.set_global(AccountsHandle(accounts.clone()));
    accounts.update(cx, |accounts, cx| {
        accounts.refresh(cx);
        accounts.check_logins(cx);
    });
    crate::core::on_profile_change(cx, &[ProfileArea::Accounts, ProfileArea::Usage], {
        let accounts = accounts.downgrade();
        move |cx| {
            accounts
                .update(cx, |accounts, cx| accounts.refresh(cx))
                .ok();
        }
    });
}

pub fn handle(cx: &App) -> Entity<Accounts> {
    cx.global::<AccountsHandle>().0.clone()
}

pub fn active(cx: &App) -> Option<String> {
    handle(cx).read(cx).active(cx)
}

fn say(window: &mut Window, cx: &mut App, message: impl Into<SharedString>) {
    window.push_notice(message.into(), cx);
}

impl Accounts {
    pub fn syncing(&self) -> bool {
        self.syncs > 0
    }

    pub fn working(&self) -> bool {
        self.busy || self.syncing()
    }

    pub fn all(&self) -> &[Account] {
        self.data.as_ref().map_or(&[], |data| &data.accounts)
    }

    pub fn game_count(&self) -> i64 {
        self.data.as_ref().map_or(0, |data| data.game_count)
    }

    pub fn chesscom(&self) -> &[ChesscomAccount] {
        &self.chesscom
    }

    pub fn can_sync(&self) -> bool {
        !self.all().is_empty() || !self.chesscom().is_empty()
    }

    pub fn connected(&self) -> Vec<String> {
        self.all()
            .iter()
            .filter(|account| account.connected)
            .map(|account| account.username.clone())
            .collect()
    }

    pub fn with_chesscom(&self) -> Vec<String> {
        self.all()
            .iter()
            .map(|account| account.username.clone())
            .chain(
                self.chesscom()
                    .iter()
                    .map(|player| kchess_domain::chesscom::account_of(&player.username)),
            )
            .collect()
    }

    pub fn tracked(&self) -> Vec<Account> {
        self.all()
            .iter()
            .filter(|account| !account.connected)
            .cloned()
            .collect()
    }
}

#[derive(Clone, Copy, Default)]
pub struct AccountHooks {
    pub connected: Option<fn(&mut App)>,
    pub signed_out: Option<fn(bool, &mut App)>,
    pub restart_pages: Option<fn(&mut Window, &mut App)>,
}

impl Global for AccountHooks {}

fn hooks(cx: &App) -> AccountHooks {
    cx.try_global::<AccountHooks>().copied().unwrap_or_default()
}
