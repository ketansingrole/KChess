use std::future::Future;
use std::pin::pin;
use std::sync::Arc;

use futures::FutureExt as _;
use futures::future::{Either, select};
use gpui_kit::*;
use kchess_contracts::calls::CoreCall;
use kchess_contracts::types::Reply;
use kchess_contracts::{CoreError, Level};
use kchess_ui::text;
use tokio::sync::{Semaphore, watch};

use crate::core::AppCore;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn(u64);

#[derive(Default)]
pub struct Epoch {
    turn: u64,
    work: Vec<Task<()>>,
}

impl Epoch {
    pub fn start(&mut self) -> Turn {
        self.invalidate();
        Turn(self.turn)
    }

    pub fn invalidate(&mut self) {
        self.turn += 1;
        self.work.clear();
    }

    pub fn current(&self) -> Turn {
        Turn(self.turn)
    }

    pub fn is_current(&self, turn: Turn) -> bool {
        turn == Turn(self.turn)
    }

    pub fn hold(&mut self, task: Task<()>) {
        self.work.retain(|held| !held.is_ready());
        self.work.push(task);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn held(&self) -> usize {
        self.work.iter().filter(|held| !held.is_ready()).count()
    }
}

const SENT_AND_NEXT: usize = 2;

pub struct PageReads {
    shown: watch::Sender<bool>,
    asked: Arc<Semaphore>,
    sent: Arc<Semaphore>,
}

impl Default for PageReads {
    fn default() -> PageReads {
        PageReads {
            shown: watch::Sender::new(true),
            asked: Arc::new(Semaphore::new(SENT_AND_NEXT)),
            sent: Arc::new(Semaphore::new(1)),
        }
    }
}

impl PageReads {
    pub fn shown(&self) {
        self.shown.send_replace(true);
    }

    pub fn hidden(&self) {
        self.shown.send_replace(false);
    }

    pub fn core(&self, cx: &App) -> PageCore {
        PageCore {
            core: cx.global::<AppCore>().clone(),
            shown: self.shown.subscribe(),
            asked: Arc::clone(&self.asked),
            sent: Arc::clone(&self.sent),
        }
    }
}

#[derive(Clone)]
pub struct PageCore {
    core: AppCore,
    shown: watch::Receiver<bool>,
    asked: Arc<Semaphore>,
    sent: Arc<Semaphore>,
}

impl PageCore {
    pub fn lookup<C: CoreCall + Clone>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + 'static + use<C> {
        let mut page = self.clone();
        let mut place = Box::pin(Arc::clone(&page.asked).acquire_owned());
        let queued_in_call_order = place.as_mut().now_or_never();
        async move {
            let _place = match queued_in_call_order {
                Some(place) => place,
                None => place.await,
            };
            let mut sent = pin!(page.sent.acquire_owned());
            loop {
                let page_is_gone = page.shown.wait_for(|shown| *shown).await.is_err();
                if page_is_gone {
                    return page.core.lookup(call).await;
                }
                let answer = pin!(page.core.lookup(call.clone()));
                let left_unsent = pin!(async {
                    let left = pin!(page.shown.wait_for(|shown| !*shown));
                    let sent_or_left = select(sent.as_mut(), left).await;
                    if !matches!(sent_or_left, Either::Right((Ok(_), _))) {
                        std::future::pending::<()>().await;
                    }
                });
                if let Either::Left((answer, _)) = select(answer, left_unsent).await {
                    return answer;
                }
            }
        }
    }
}

impl std::fmt::Display for Turn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Default)]
pub struct Loading {
    epoch: Epoch,
    busy: bool,
    error: Option<kchess_contracts::said::Said>,
    unanswered: bool,
    reconnect: bool,
}

impl Loading {
    pub fn start(&mut self) -> Turn {
        self.busy = true;
        self.clear_error();
        self.epoch.start()
    }

    pub fn load<V: 'static, T: 'static>(
        &mut self,
        cx: &mut Context<V>,
        area: &'static str,
        slot: fn(&mut V) -> &mut Loading,
        request: impl Future<Output = Result<T, CoreError>> + 'static,
        done: impl FnOnce(&mut V, Result<T, CoreError>, &mut Context<V>) + 'static,
    ) {
        self.spawn_load(cx, area, slot, Loading::settle, request, done);
    }

    pub fn load_reply<V: 'static, T: 'static>(
        &mut self,
        cx: &mut Context<V>,
        area: &'static str,
        slot: fn(&mut V) -> &mut Loading,
        request: impl Future<Output = Result<Reply<T>, CoreError>> + 'static,
        done: impl FnOnce(&mut V, Result<Reply<T>, CoreError>, &mut Context<V>) + 'static,
    ) {
        self.spawn_load(cx, area, slot, Loading::settle_reply, request, done);
    }

    fn spawn_load<V: 'static, T: 'static>(
        &mut self,
        cx: &mut Context<V>,
        area: &'static str,
        slot: fn(&mut V) -> &mut Loading,
        settle: fn(&mut Loading, Turn, &str, &Result<T, CoreError>) -> bool,
        request: impl Future<Output = Result<T, CoreError>> + 'static,
        done: impl FnOnce(&mut V, Result<T, CoreError>, &mut Context<V>) + 'static,
    ) {
        let turn = self.start();
        let task = cx.spawn(async move |this, cx| {
            let answer = request.await;
            this.update(cx, |view, cx| {
                if settle(slot(view), turn, area, &answer) {
                    done(view, answer, cx);
                    cx.notify();
                }
            })
            .ok();
        });
        self.hold(task);
    }

    pub fn settle<T>(&mut self, turn: Turn, area: &str, answer: &Result<T, CoreError>) -> bool {
        if !self.answered(turn) {
            return false;
        }
        if let Err(cause) = answer {
            self.failed(area, cause);
        }
        true
    }

    pub fn settle_reply<T>(
        &mut self,
        turn: Turn,
        area: &str,
        answer: &Result<Reply<T>, CoreError>,
    ) -> bool {
        if !self.settle(turn, area, answer) {
            return false;
        }
        self.reconnect = needs_reconnect(answer);
        true
    }

    pub fn stop(&mut self) {
        self.epoch.invalidate();
        self.busy = false;
        self.clear_error();
    }

    pub fn refuse(&mut self, message: impl Into<kchess_contracts::said::Said>) {
        self.stop();
        self.error = Some(message.into());
    }

    pub fn clear_error(&mut self) {
        self.error = None;
        self.unanswered = false;
        self.reconnect = false;
    }

    pub fn show_error(&mut self, message: impl Into<kchess_contracts::said::Said>) {
        self.unanswered = false;
        self.error = Some(message.into());
    }

    pub fn hold(&mut self, task: Task<()>) {
        self.epoch.hold(task);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn held(&self) -> usize {
        self.epoch.held()
    }

    pub fn current(&self) -> Turn {
        self.epoch.current()
    }

    pub fn is_current(&self, turn: Turn) -> bool {
        self.epoch.is_current(turn)
    }

    pub fn answered(&mut self, turn: Turn) -> bool {
        if !self.epoch.is_current(turn) {
            return false;
        }
        self.busy = false;
        true
    }

    pub fn failed(&mut self, area: &str, cause: &CoreError) {
        crate::log::write(Level::Warn, area, &format!("{cause:#}"));
        self.error = Some(cause.said.clone());
        self.unanswered = cause.is_unanswered();
    }

    pub fn show_reconnect(&mut self) {
        self.reconnect = true;
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    pub fn unanswered(&self) -> bool {
        self.unanswered && !self.busy
    }

    pub fn needs_reconnect(&self) -> bool {
        self.reconnect
    }

    pub fn error(&self) -> Option<SharedString> {
        self.error.as_ref().map(|said| text::said(said).into())
    }
}

pub fn failure(area: &str, cause: &CoreError) -> String {
    text::said(&failed(area, cause))
}

pub fn failed(area: &str, cause: &CoreError) -> kchess_contracts::said::Said {
    crate::log::write(Level::Warn, area, &format!("{cause:#}"));
    cause.said.clone()
}

pub fn needs_reconnect<T>(answer: &Result<Reply<T>, CoreError>) -> bool {
    matches!(answer, Ok(Reply::NeedsReconnect))
}

pub fn fetch<V: 'static, T: 'static>(
    cx: &mut Context<V>,
    area: &'static str,
    request: impl Future<Output = Result<T, CoreError>> + 'static,
    done: impl FnOnce(&mut V, T, &mut Context<V>) + 'static,
) {
    cx.spawn(async move |this, cx| match request.await {
        Ok(answer) => {
            this.update(cx, |this, cx| {
                done(this, answer, cx);
                cx.notify();
            })
            .ok();
        }
        Err(cause) => crate::log::write(Level::Warn, area, &format!("{cause:#}")),
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use kchess_contracts::calls::TopPlayers;

    use super::PageReads;

    #[gpui_kit::test]
    fn reads_that_outlive_their_page_end_without_spinning(cx: &mut gpui_kit::TestAppContext) {
        assert_eq!(asked_in_all_by_reads_that_outlive_their_page(cx, |_| {}), 3);
    }

    #[gpui_kit::test]
    fn reads_that_outlive_a_hidden_page_end_without_spinning(cx: &mut gpui_kit::TestAppContext) {
        let asked = asked_in_all_by_reads_that_outlive_their_page(cx, PageReads::hidden);
        assert_eq!(
            asked, 4,
            "the read that gave up its place is asked once more"
        );
    }

    fn asked_in_all_by_reads_that_outlive_their_page(
        cx: &mut gpui_kit::TestAppContext,
        leave: fn(&PageReads),
    ) -> usize {
        let script = cx.update(crate::scripted::start);
        script.fail::<TopPlayers>("no answer");
        let held = script.hold::<TopPlayers>();
        let reads = PageReads::default();
        let asked: Vec<_> = (0..3)
            .map(|_| {
                let read = cx.update(|cx| reads.core(cx).lookup(TopPlayers {}));
                cx.update(|cx| cx.spawn(async move |_| read.await.is_err()))
            })
            .collect();
        cx.run_until_parked();
        leave(&reads);
        cx.run_until_parked();
        drop(reads);
        cx.run_until_parked();
        held.release();
        cx.run_until_parked();
        for read in asked {
            assert_eq!(futures::FutureExt::now_or_never(read), Some(true));
        }
        script.count::<TopPlayers>()
    }
}
