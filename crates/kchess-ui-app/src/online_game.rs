use gpui_kit::{App, AppContext as _, Entity, Global};
use kchess_contracts::CoreEvent;
use kchess_contracts::calls;
use kchess_contracts::subscription::Follow;
use kchess_contracts::types::{GameFacts, Revised};

use crate::follow::Follows;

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

pub fn handle(cx: &App) -> Option<Entity<OnlineGame>> {
    cx.try_global::<OnlineGameHandle>()
        .map(|game| game.0.clone())
}

pub fn revised(cx: &App) -> Option<&Revised<GameFacts>> {
    cx.try_global::<OnlineGameHandle>()
        .and_then(|game| game.0.read(cx).follow.latest())
}

pub fn facts(cx: &App) -> Option<&GameFacts> {
    cx.try_global::<OnlineGameHandle>()
        .and_then(|game| game.0.read(cx).facts())
}

impl Follows for OnlineGame {
    type Value = GameFacts;
    type Call = calls::WatchOnlineGame;

    const CALL: calls::WatchOnlineGame = calls::WatchOnlineGame {};

    fn follow(&mut self) -> &mut Follow<GameFacts> {
        &mut self.follow
    }

    fn revised(event: &CoreEvent) -> Option<Revised<GameFacts>> {
        match event {
            CoreEvent::OnlineGameRevised(revised) => Some(Revised::clone(revised)),
            _ => None,
        }
    }
}

pub fn init(cx: &mut App) {
    let game = cx.new(|_| OnlineGame {
        follow: Follow::new(),
    });
    cx.set_global(OnlineGameHandle(game.clone()));
    crate::follow::start(game, cx);
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use kchess_contracts::CoreEvent;
    use kchess_contracts::calls;
    use kchess_contracts::types::{GameFacts, Revised};

    use super::{facts, init};

    fn facts_at(revision: u64, played: usize) -> Revised<GameFacts> {
        let moves = ["e2e4", "e7e5", "g1f3"].into_iter().take(played);
        Revised {
            revision,
            value: GameFacts {
                id: "AbCd1234".into(),
                moves: moves.map(str::to_string).collect(),
                ..GameFacts::starting()
            },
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
        cx.update(|cx| script.emit(cx, CoreEvent::OnlineGameRevised(Box::new(facts_at(3, 3)))));
        cx.run_until_parked();
        held.release_one(0);
        cx.run_until_parked();
        assert_eq!(moves(cx), Some(3));
        cx.update(|cx| script.emit(cx, CoreEvent::OnlineGameRevised(Box::new(facts_at(2, 2)))));
        cx.run_until_parked();
        assert_eq!(moves(cx), Some(3), "an older revision changes nothing");
        assert_eq!(script.count::<calls::WatchOnlineGame>(), 1);
    }
}
