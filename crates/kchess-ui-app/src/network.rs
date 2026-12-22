use gpui_kit::{App, AppContext as _, Entity, Global};
use kchess_contracts::CoreEvent;
use kchess_contracts::calls;
use kchess_contracts::subscription::{Follow, Followed};
use kchess_contracts::types::{NetworkState, Revised};

use crate::core::{AppCore, ClientEvent};
use crate::log::ResultExt as _;

pub const LEGACY: &str = "KCHESS_NETWORK_LEGACY";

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

fn set(network: &Entity<Network>, online: bool, cx: &mut App) {
    network.update(cx, |network, cx| {
        if network.online != online {
            network.online = online;
            cx.notify();
        }
    });
}

fn ask(network: Entity<Network>, cx: &mut App) {
    let asked = cx.global::<AppCore>().request(calls::Network {});
    cx.spawn(async move |cx| {
        if let Some(state) = asked.await.warn_on_err() {
            cx.update(|cx| set(&network, state.online, cx));
        }
    })
    .detach();
}

fn followed(
    network: &Entity<Network>,
    step: impl FnOnce(&mut Follow<NetworkState>) -> Followed,
    cx: &mut App,
) {
    let (followed, online) = network.update(cx, |network, _| {
        let followed = step(&mut network.follow);
        (followed, network.follow.value().map(|state| state.online))
    });
    match (followed, online) {
        (Followed::Changed, Some(online)) => set(network, online, cx),
        (Followed::Resync, _) => subscribe(network.clone(), cx),
        _ => {}
    }
}

fn subscribe(network: Entity<Network>, cx: &mut App) {
    let attempt = network.update(cx, |network, _| network.follow.subscribing());
    cx.global::<AppCore>().clone().snapshot(
        network,
        || calls::WatchNetwork {},
        move |view| view.follow.waiting_for(attempt),
        move |view, snapshot, cx| followed(view, |follow| follow.snapshot(attempt, snapshot), cx),
        cx,
    );
}

fn revised(network: &Entity<Network>, revised: Revised<NetworkState>, cx: &mut App) {
    followed(network, |follow| follow.revised(revised), cx);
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
    init_with(kchess_host::env::var_os(LEGACY).is_some(), cx);
}

fn init_with(legacy: bool, cx: &mut App) {
    let network = cx.new(|_| Network {
        online: true,
        follow: Follow::new(),
    });
    cx.set_global(NetworkHandle(network.clone()));
    let events = cx.global::<AppCore>().events.clone();
    if legacy {
        ask(network.clone(), cx);
        cx.subscribe(&events, move |_, event: &ClientEvent, cx| match event {
            ClientEvent::Event(CoreEvent::Network(state)) => set(&network, state.online, cx),
            ClientEvent::Reconnected => ask(network.clone(), cx),
            _ => {}
        })
        .detach();
        return;
    }
    subscribe(network.clone(), cx);
    cx.subscribe(&events, move |_, event: &ClientEvent, cx| match event {
        ClientEvent::Event(CoreEvent::NetworkRevised(state)) => revised(&network, *state, cx),
        ClientEvent::Reconnected => {
            network.update(cx, |network, _| network.follow.reset());
            subscribe(network.clone(), cx);
        }
        _ => {}
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_app_is_online_as_the_core_says_without_looking_itself(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let script = started(cx);
        script.answer::<calls::Network>(NetworkState { online: false });
        cx.update(|cx| init_with(true, cx));
        cx.run_until_parked();
        assert!(!cx.update(|cx| online(cx)));
        cx.update(|cx| script.emit(cx, CoreEvent::Network(NetworkState { online: true })));
        cx.run_until_parked();
        assert!(cx.update(|cx| online(cx)));
        reconnect(cx);
        assert!(!cx.update(|cx| online(cx)));
        assert_eq!(script.count::<calls::Network>(), 2);
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(60));
        cx.run_until_parked();
        assert_eq!(script.count::<calls::Network>(), 2);
    }

    #[gpui_kit::test]
    fn a_change_while_the_snapshot_is_on_its_way_is_kept(cx: &mut gpui_kit::TestAppContext) {
        let script = started(cx);
        script.answer::<calls::WatchNetwork>(at(3, true));
        let held = script.hold::<calls::WatchNetwork>();
        cx.update(|cx| init_with(false, cx));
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
        cx.update(|cx| init_with(false, cx));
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
        cx.update(|cx| init_with(false, cx));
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
        cx.update(|cx| init_with(false, cx));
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
