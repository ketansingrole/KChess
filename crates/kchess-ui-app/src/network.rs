use gpui_kit::{App, AppContext as _, Context, Entity, Global};
use kchess_contracts::CoreEvent;
use kchess_contracts::calls;
use kchess_contracts::subscription::Follow;
use kchess_contracts::types::{NetworkState, Revised};

use crate::follow::Follows;

pub struct Network {
    pub online: bool,
    follow: Follow<NetworkState>,
}

#[derive(Clone)]
pub struct NetworkHandle(pub Entity<Network>);

impl Global for NetworkHandle {}

pub fn online(cx: &App) -> bool {
    cx.try_global::<NetworkHandle>()
        .is_none_or(|network| network.0.read(cx).online)
}

impl Follows for Network {
    type Value = NetworkState;
    type Call = calls::WatchNetwork;

    const CALL: calls::WatchNetwork = calls::WatchNetwork {};

    fn follow(&mut self) -> &mut Follow<NetworkState> {
        &mut self.follow
    }

    fn revised(event: &CoreEvent) -> Option<Revised<NetworkState>> {
        match event {
            CoreEvent::NetworkRevised(revised) => Some(*revised),
            _ => None,
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        let online = self.follow.value().is_none_or(|state| state.online);
        if self.online != online {
            self.online = online;
            cx.notify();
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn go_offline(cx: &mut App) {
    let network = cx.new(|_| Network {
        online: false,
        follow: Follow::new(),
    });
    cx.set_global(NetworkHandle(network));
}

pub fn init(cx: &mut App) {
    let network = cx.new(|_| Network {
        online: true,
        follow: Follow::new(),
    });
    cx.set_global(NetworkHandle(network.clone()));
    crate::follow::start(network, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{AppCore, ClientEvent};

    fn at(revision: u64, online: bool) -> Revised<NetworkState> {
        Revised {
            revision,
            value: NetworkState { online },
        }
    }

    fn started(cx: &mut gpui_kit::TestAppContext) -> crate::scripted::Script {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::scripted::start(cx)
        })
    }

    fn reconnect(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| cx.emit(ClientEvent::Reconnected));
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_change_while_the_snapshot_is_on_its_way_is_kept(cx: &mut gpui_kit::TestAppContext) {
        let script = started(cx);
        script.answer::<calls::WatchNetwork>(at(3, true));
        let held = script.hold::<calls::WatchNetwork>();
        cx.update(init);
        cx.run_until_parked();
        cx.update(|cx| script.emit(cx, CoreEvent::NetworkRevised(at(4, false))));
        cx.run_until_parked();
        held.release_one(0);
        cx.run_until_parked();
        assert!(
            !cx.update(|cx| online(cx)),
            "the older snapshot must not win"
        );
        cx.update(|cx| script.emit(cx, CoreEvent::NetworkRevised(at(4, true))));
        cx.run_until_parked();
        assert!(
            !cx.update(|cx| online(cx)),
            "a revision already seen is ignored"
        );
        cx.update(|cx| script.emit(cx, CoreEvent::NetworkRevised(at(5, true))));
        cx.run_until_parked();
        assert!(cx.update(|cx| online(cx)));
    }

    #[gpui_kit::test]
    fn a_restarted_core_is_followed_from_its_own_first_revision(cx: &mut gpui_kit::TestAppContext) {
        let script = started(cx);
        script.answer::<calls::WatchNetwork>(at(9, true));
        cx.update(init);
        cx.run_until_parked();
        script.answer::<calls::WatchNetwork>(at(0, true));
        reconnect(cx);
        cx.update(|cx| script.emit(cx, CoreEvent::NetworkRevised(at(1, false))));
        cx.run_until_parked();
        assert!(!cx.update(|cx| online(cx)));
        assert_eq!(script.count::<calls::WatchNetwork>(), 2);
        assert_eq!(script.count::<calls::Network>(), 0);
    }

    #[gpui_kit::test]
    fn a_reply_from_before_reconnect_cannot_take_the_new_snapshots_place(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let script = started(cx);
        script.answer::<calls::WatchNetwork>(at(90, true));
        let held = script.hold::<calls::WatchNetwork>();
        cx.update(init);
        cx.run_until_parked();
        script.answer::<calls::WatchNetwork>(at(1, false));
        reconnect(cx);
        assert_eq!(held.waiting(), 2);
        held.release_one(0);
        cx.run_until_parked();
        held.release_one(0);
        cx.run_until_parked();
        assert!(!cx.update(|cx| online(cx)));
        cx.update(|cx| script.emit(cx, CoreEvent::NetworkRevised(at(2, true))));
        cx.run_until_parked();
        assert!(cx.update(|cx| online(cx)));
    }

    #[gpui_kit::test]
    fn a_failed_read_retries_only_while_its_subscription_is_current(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let script = started(cx);
        script.fail::<calls::WatchNetwork>("busy");
        cx.update(init);
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(script.count::<calls::WatchNetwork>(), 2);
        script.answer::<calls::WatchNetwork>(at(1, false));
        reconnect(cx);
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(30));
        cx.run_until_parked();
        assert_eq!(script.count::<calls::WatchNetwork>(), 3);
        assert!(!cx.update(|cx| online(cx)));
    }
}
