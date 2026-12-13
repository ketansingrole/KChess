use gpui_kit::{App, AppContext as _, Entity, Global};
use kchess_contracts::CoreEvent;
use kchess_contracts::calls;
use kchess_contracts::subscription::{Follow, Followed};
use kchess_contracts::types::{GameFacts, Revised};

use crate::core::{AppCore, ClientEvent};
use crate::log::ResultExt as _;

pub const LEGACY: &str = "KCHESS_ONLINE_GAME_LEGACY";

pub struct OnlineGame {
    follow: Follow<GameFacts>,
}

impl OnlineGame {
    pub fn facts(&self) -> Option<&GameFacts> {
        self.follow.value()
    }
}

#[derive(Clone)]
pub struct OnlineGameHandle(pub Entity<OnlineGame>);

impl Global for OnlineGameHandle {}

pub fn facts(cx: &App) -> Option<&GameFacts> {
    cx.try_global::<OnlineGameHandle>()
        .and_then(|game| game.0.read(cx).facts())
}

fn followed(
    game: &Entity<OnlineGame>,
    step: impl FnOnce(&mut Follow<GameFacts>) -> Followed,
    cx: &mut App,
) {
    let followed = game.update(cx, |game, cx| {
        let followed = step(&mut game.follow);
        if followed == Followed::Changed {
            cx.notify();
        }
        followed
    });
    if followed == Followed::Resync {
        subscribe(game.clone(), cx);
    }
}

fn subscribe(game: Entity<OnlineGame>, cx: &mut App) {
    game.update(cx, |game, _| game.follow.subscribing());
    let asked = cx.global::<AppCore>().request(calls::WatchOnlineGame {});
    cx.spawn(async move |cx| {
        if let Some(snapshot) = asked.await.warn_on_err() {
            cx.update(|cx| followed(&game, |follow| follow.snapshot(snapshot), cx));
        }
    })
    .detach();
}

pub fn init(cx: &mut App) {
    if kchess_host::env::var_os(LEGACY).is_some() {
        return;
    }
    let game = cx.new(|_| OnlineGame {
        follow: Follow::new(),
    });
    cx.set_global(OnlineGameHandle(game.clone()));
    subscribe(game.clone(), cx);
    let events = cx.global::<AppCore>().events.clone();
    cx.subscribe(&events, move |_, event: &ClientEvent, cx| match event {
        ClientEvent::Event(CoreEvent::OnlineGameRevised(revised)) => {
            let revised: Revised<GameFacts> = revised.clone();
            followed(&game, |follow| follow.revised(revised), cx);
        }
        ClientEvent::Reconnected => {
            game.update(cx, |game, _| game.follow.reset());
            subscribe(game.clone(), cx);
        }
        _ => {}
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use kchess_contracts::CoreEvent;
    use kchess_contracts::calls;
    use kchess_contracts::types::{GameFacts, Revised};
    use serde_json::json;

    use super::{facts, init};

    fn facts_at(revision: u64, played: usize) -> Revised<GameFacts> {
        let moves: Vec<&str> = ["e2e4", "e7e5", "g1f3"].into_iter().take(played).collect();
        Revised {
            revision,
            value: serde_json::from_value(json!({
                "phase": "playing", "id": "AbCd1234", "account": "Alice",
                "setup": { "variant": "standard", "fen": kchess_domain::rules::INITIAL_FEN },
                "moves": moves, "color": "white", "opponent": "Bob", "result": "",
                "rated": true, "opponentGone": false, "drawOffer": "none", "takebackOffer": "none", "correspondence": false,
            }))
            .expect("facts the contract reads"),
        }
    }

    fn moves(cx: &mut TestAppContext) -> Option<usize> {
        cx.update(|cx| facts(cx).map(|facts| facts.moves.len()))
    }

    #[gpui_kit::test]
    fn the_game_follows_the_newest_revision_whatever_order_they_arrive_in(cx: &mut TestAppContext) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::scripted::start(cx)
        });
        script.answer::<calls::WatchOnlineGame>(facts_at(2, 2));
        let held = script.hold::<calls::WatchOnlineGame>();
        cx.update(init);
        cx.run_until_parked();
        cx.update(|cx| script.emit(cx, CoreEvent::OnlineGameRevised(facts_at(3, 3))));
        cx.run_until_parked();
        held.release_one(0);
        cx.run_until_parked();
        assert_eq!(moves(cx), Some(3));
        cx.update(|cx| script.emit(cx, CoreEvent::OnlineGameRevised(facts_at(2, 2))));
        cx.run_until_parked();
        assert_eq!(moves(cx), Some(3), "an older revision changes nothing");
        assert_eq!(script.count::<calls::WatchOnlineGame>(), 1);
    }
}
