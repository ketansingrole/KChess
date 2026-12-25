use std::collections::HashMap;

use gpui_kit::{AppContext as _, Window};
use kchess_contracts::calls;
use kchess_contracts::types::{Account, AppData};

use super::{Accounts, handle};
use crate::core::{AppCore, Reads};
use crate::loading::Epoch;

pub(super) fn account(username: &str, connected: bool) -> kchess_contracts::types::Account {
    kchess_contracts::types::Account {
        username: username.into(),
        connected,
        last_synced_at: None,
        synced_play_time: None,
        game_alerts: true,
    }
}

struct Shown;

impl gpui_kit::Render for Shown {
    fn render(
        &mut self,
        _: &mut Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        let busy = handle(cx).read(cx).busy;
        use gpui_kit::ParentElement as _;
        gpui_kit::div().child(if busy { "Busy" } else { "Ready" })
    }
}

pub(super) fn accounts_holding(
    accounts: Vec<kchess_contracts::types::Account>,
    cx: &mut gpui_kit::TestAppContext,
) -> (crate::tests::TestCore, gpui_kit::AnyWindowHandle) {
    cx.executor().allow_parking();
    let core = cx.update(|cx| {
        gpui_kit::init(cx);
        let core = crate::tests::start_core(cx);
        super::init(cx);
        core
    });
    let data = cx.update(|cx| cx.global::<AppCore>().request(calls::LoadData {}));
    let mut data = futures::executor::block_on(data).expect("the core's data");
    data.accounts = accounts;
    cx.run_until_parked();
    cx.update(|cx| super::handle(cx).update(cx, |this, _| this.adopt(data)));
    let window = crate::tests::open_window(cx, Default::default(), |_, cx| cx.new(|_| Shown)).0;
    cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
        .expect("the window");
    (core, window)
}

struct Reading(gpui_kit::Entity<Accounts>);

impl gpui_kit::Render for Reading {
    fn render(
        &mut self,
        _: &mut Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        let busy = self.0.read(cx).busy;
        use gpui_kit::ParentElement as _;
        gpui_kit::div().child(if busy { "Busy" } else { "Ready" })
    }
}

pub(super) fn with_player(
    cx: &mut gpui_kit::TestAppContext,
) -> (gpui_kit::Entity<Accounts>, gpui_kit::AnyWindowHandle) {
    let settings = kchess_contracts::defaults::default_settings().core();
    let accounts = cx.new(|_| Accounts {
        data: None,
        usage: Default::default(),
        chesscom: Vec::new(),
        login_checks: Vec::new(),
        details: HashMap::new(),
        details_asked: std::collections::HashSet::new(),
        busy: false,
        syncs: 0,
        reads: Reads::default(),
        refreshing: None,
        usage_reads: Epoch::default(),
        storage: Default::default(),
        login_reads: Epoch::default(),
        kid_writes: HashMap::new(),
    });
    accounts.update(cx, |accounts, _| {
        accounts.adopt(AppData {
            settings,
            accounts: vec![Account {
                username: "Player".into(),
                connected: true,
                last_synced_at: None,
                synced_play_time: None,
                game_alerts: true,
            }],
            game_count: 0,
        })
    });
    let reading = accounts.clone();
    let window =
        crate::tests::open_window(cx, Default::default(), |_, cx| cx.new(|_| Reading(reading))).0;
    cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
        .expect("the window");
    (accounts, window)
}

pub(super) fn act(
    accounts: &gpui_kit::Entity<Accounts>,
    window: gpui_kit::AnyWindowHandle,
    cx: &mut gpui_kit::TestAppContext,
    action: impl FnOnce(&mut Accounts, &mut Window, &mut gpui_kit::Context<Accounts>),
) {
    cx.update_window(window, |_, window, cx| {
        accounts.update(cx, |accounts, cx| action(accounts, window, cx))
    })
    .expect("the window");
}
