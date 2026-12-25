use gpui_kit::{AppContext as _, Window};
use kchess_contracts::calls;

use super::Accounts;
use crate::core::AppCore;
pub(super) use crate::fixtures::account;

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
    let reading = cx.update(|cx| super::handle(cx));
    let window =
        crate::tests::open_window(cx, Default::default(), |_, cx| cx.new(|_| Reading(reading))).0;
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
    let accounts = cx.new(|_| Accounts::default());
    accounts.update(cx, |accounts, _| {
        accounts.adopt(crate::fixtures::signed_in(&["Player"]))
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
