use std::time::Duration;

use gpui_kit::{App, Context, Entity};
use kchess_contracts::CoreEvent;
use kchess_contracts::calls::CoreCall;
use kchess_contracts::subscription::{Follow, Followed};
use kchess_contracts::types::Revised;

use crate::core::{AppCore, ClientEvent};
use crate::log::ResultExt as _;

const READ_AGAIN_AFTER: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(10),
];

pub(crate) trait Follows: Sized + 'static {
    type Value: Clone + Send + 'static;
    type Call: CoreCall<Answer = Revised<Self::Value>> + Send + 'static;

    const CALL: Self::Call;

    fn follow(&mut self) -> &mut Follow<Self::Value>;

    fn revised(event: &CoreEvent) -> Option<Revised<Self::Value>>;

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }
}

pub(crate) fn start<V: Follows>(view: Entity<V>, cx: &mut App) {
    subscribe(view.clone(), cx);
    let events = cx.global::<AppCore>().events.clone();
    cx.subscribe(&events, move |_, event: &ClientEvent, cx| match event {
        ClientEvent::Event(event) => {
            if let Some(revised) = V::revised(event) {
                step(&view, |follow| follow.revised(revised), cx);
            }
        }
        ClientEvent::Reconnected => subscribe(view.clone(), cx),
        _ => {}
    })
    .detach();
}

fn step<V: Follows>(
    view: &Entity<V>,
    step: impl FnOnce(&mut Follow<V::Value>) -> Followed,
    cx: &mut App,
) {
    let followed = view.update(cx, |view, cx| {
        let followed = step(view.follow());
        if followed == Followed::Changed {
            view.changed(cx);
        }
        followed
    });
    if followed == Followed::Resync {
        subscribe(view.clone(), cx);
    }
}

fn subscribe<V: Follows>(view: Entity<V>, cx: &mut App) {
    let attempt = view.update(cx, |view, _| view.follow().subscribing());
    let core = cx.global::<AppCore>().clone();
    let first = core.request(V::CALL);
    cx.spawn(async move |cx| {
        let mut result = first.await.warn_on_err();
        for wait in READ_AGAIN_AFTER {
            if result.is_some() {
                break;
            }
            cx.background_executor().timer(wait).await;
            if !view.update(cx, |view, _| view.follow().waiting_for(attempt)) {
                return;
            }
            result = core.request(V::CALL).await.warn_on_err();
        }
        if let Some(snapshot) = result {
            cx.update(|cx| step(&view, |follow| follow.snapshot(attempt, snapshot), cx));
        }
    })
    .detach();
}
