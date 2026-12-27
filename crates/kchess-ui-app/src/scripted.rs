use kchess_ui::text;
use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};

use futures::channel::oneshot;
use gpui_kit::{App, AppContext as _};
use kchess_contracts::calls::{CoreCall, WatchOnlineGame};
use kchess_contracts::types::{GameFacts, ProfileArea, ProfileChange, Revised};
use kchess_contracts::{CoreError, CoreEvent, ErrorKind};
use kchess_domain::online_game::shared::Shared;
use serde_json::Value;

use crate::core::{AppCore, ClientEvent, CoreBridge, CoreEvents};

pub(crate) const CONNECTION: u64 = 1;

type Handler<C> = Box<dyn FnMut(C) -> Result<<C as CoreCall>::Answer, CoreError> + Send>;

#[derive(Clone, Default)]
pub struct Script(Arc<Mutex<Inner>>);

#[derive(Default)]
struct Inner {
    handlers: HashMap<&'static str, Box<dyn Any + Send>>,
    calls: Vec<(&'static str, Vec<Value>)>,
    holding: HashMap<&'static str, Vec<oneshot::Sender<()>>>,
    unscripted: Vec<&'static str>,
    online: Arc<Mutex<Shared>>,
}

impl Script {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        kchess_host::lock(&self.0)
    }

    pub fn on<C: CoreCall>(
        &self,
        handler: impl FnMut(C) -> Result<C::Answer, CoreError> + Send + 'static,
    ) -> &Script {
        let handler: Handler<C> = Box::new(handler);
        self.inner().handlers.insert(C::METHOD, Box::new(handler));
        self
    }

    pub fn answer<C: CoreCall>(&self, answer: C::Answer) -> &Script
    where
        C::Answer: Clone + Send,
    {
        self.on::<C>(move |_| Ok(answer.clone()))
    }

    pub fn fail<C: CoreCall>(&self, message: &str) -> &Script {
        let message = message.to_string();
        self.on::<C>(move |_| {
            Err(CoreError::new(kchess_contracts::said::Said::data(
                message.clone(),
            )))
        })
    }

    pub fn fail_as<C: CoreCall>(&self, kind: ErrorKind) -> &Script {
        self.on::<C>(move |_| {
            Err(
                CoreError::new(kchess_contracts::said::Said::data("Lichess failed"))
                    .with_kind(kind),
            )
        })
    }

    pub fn calls<C: CoreCall>(&self) -> Vec<Vec<Value>> {
        self.inner()
            .calls
            .iter()
            .filter(|(method, _)| *method == C::METHOD)
            .map(|(_, args)| args.clone())
            .collect()
    }

    pub fn count<C: CoreCall>(&self) -> usize {
        self.inner()
            .calls
            .iter()
            .filter(|(method, _)| *method == C::METHOD)
            .count()
    }

    pub fn unscripted(&self) -> Vec<&'static str> {
        self.inner().unscripted.clone()
    }

    pub fn hold<C: CoreCall>(&self) -> Hold {
        self.inner().holding.entry(C::METHOD).or_default();
        Hold {
            script: self.clone(),
            method: C::METHOD,
        }
    }

    pub fn emit(&self, cx: &mut App, event: CoreEvent) {
        let events = cx.global::<AppCore>().events.clone();
        events.update(cx, |_, cx| cx.emit(ClientEvent::Event(event)));
    }

    pub fn emit_online(&self, cx: &mut App, event: CoreEvent) {
        self.share_online(cx, |game| match &event {
            CoreEvent::OnlineEvent(event) => game.event(event, 0.),
            CoreEvent::OnlineState(report) => game.report(report, 0.),
            _ => None,
        });
        self.emit(cx, event);
    }

    pub fn share_online(
        &self,
        cx: &mut App,
        step: impl FnOnce(&mut Shared) -> Option<(u64, GameFacts)>,
    ) {
        let online = self.inner().online.clone();
        let told = step(&mut kchess_host::lock(&online));
        if let Some((revision, value)) = told {
            self.emit(
                cx,
                CoreEvent::OnlineGameRevised(Box::new(Revised { revision, value })),
            );
        }
    }

    pub fn answer_online_game(&self) -> &Script {
        let online = self.inner().online.clone();
        self.on::<WatchOnlineGame>(move |_| {
            let (revision, value) = kchess_host::lock(&online).at(0.);
            Ok(Revised { revision, value })
        })
    }

    pub fn restart_online_game(&self) {
        let online = self.inner().online.clone();
        *kchess_host::lock(&online) = Shared::new();
    }

    pub fn changed_elsewhere(&self, cx: &mut App, areas: Vec<ProfileArea>) {
        self.emit(
            cx,
            CoreEvent::ProfileChanged(ProfileChange {
                origin: CONNECTION + 1,
                areas,
            }),
        );
    }

    pub(crate) fn request<C: CoreCall>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + Send + 'static + use<C>
    where
        C::Answer: Send,
    {
        let answer = call.made().map(|call| self.answer_made(call));
        async move { answer?.await }
    }

    fn answer_made<C: CoreCall>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + Send + 'static + use<C>
    where
        C::Answer: Send,
    {
        let args = call.checked().unwrap_or_default();
        let (answer, held) = {
            let mut inner = self.inner();
            inner.calls.push((C::METHOD, args));
            let answer = match inner
                .handlers
                .get_mut(C::METHOD)
                .and_then(|handler| handler.downcast_mut::<Handler<C>>())
            {
                Some(handler) => handler(call),
                None => {
                    inner.unscripted.push(C::METHOD);
                    Err(CoreError::new(kchess_contracts::said::Said::data(
                        text::services::is_not_scripted(C::METHOD),
                    )))
                }
            };
            let held = inner.holding.get_mut(C::METHOD).map(|held| {
                let (release, released) = oneshot::channel();
                held.push(release);
                released
            });
            (answer, held)
        };
        async move {
            if let Some(released) = held {
                released.await.ok();
            }
            answer
        }
    }
}

pub struct Hold {
    script: Script,
    method: &'static str,
}

impl Hold {
    pub fn held(&self) -> usize {
        self.script
            .inner()
            .holding
            .get(self.method)
            .map_or(0, Vec::len)
    }

    pub fn waiting(&self) -> usize {
        self.script
            .inner()
            .holding
            .get(self.method)
            .map_or(0, |held| {
                held.iter().filter(|release| !release.is_canceled()).count()
            })
    }

    pub fn release_one(&self, index: usize) {
        let release = {
            let mut inner = self.script.inner();
            let held = inner.holding.get_mut(self.method);
            held.filter(|held| index < held.len())
                .map(|held| held.remove(index))
        };
        let release = release.expect("an answer held at that place");
        release.send(()).ok();
    }

    pub fn release(self) {}
}

impl Drop for Hold {
    fn drop(&mut self) {
        let held = self.script.inner().holding.remove(self.method);
        for release in held.into_iter().flatten() {
            release.send(()).ok();
        }
    }
}

pub fn start(cx: &mut App) -> Script {
    let script = Script::default();
    let core = AppCore {
        bridge: Arc::new(CoreBridge::scripted(script.clone())),
        events: cx.new(|_| CoreEvents),
    };
    cx.set_global(core);
    script
}

#[cfg(test)]
mod tests {
    use kchess_contracts::calls;
    use kchess_contracts::check::TeamId;

    use super::*;

    fn team_tournaments(id: &str) -> Result<calls::TeamTournaments, CoreError> {
        calls::build(|| {
            Ok(calls::TeamTournaments {
                id: TeamId::new(id)?,
            })
        })
    }

    #[gpui_kit::test]
    fn a_built_call_is_answered_by_its_script_and_a_refused_one_by_its_refusal(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            start(cx)
        });
        script.answer::<calls::TeamTournaments>(Vec::new());
        let core = cx.update(|cx| cx.global::<AppCore>().clone());
        let made = core.request(team_tournaments("open-rooks"));
        let refused = core.request(team_tournaments("open rooks"));
        cx.run_until_parked();
        assert_eq!(futures::executor::block_on(made), Ok(Vec::new()));
        assert_eq!(
            futures::executor::block_on(refused).map_err(|refusal| refusal.to_string()),
            Err("Invalid team.".to_string())
        );
        assert_eq!(script.count::<calls::TeamTournaments>(), 1);
        assert!(script.unscripted().is_empty());
    }
}
