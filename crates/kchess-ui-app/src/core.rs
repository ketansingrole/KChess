use crate::log::ResultExt as _;
use kchess_ui::text;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::{App, Entity, EventEmitter, Global, Subscription};
use kchess_client::CoreHandle;
use kchess_contracts::calls::CoreCall;
use kchess_contracts::types::ProfileArea;
use kchess_contracts::{CoreError, HostReply};

pub use kchess_client::ClientEvent;
pub use kchess_contracts::CoreEvent;

pub struct CoreEvents;

impl EventEmitter<ClientEvent> for CoreEvents {}

pub struct CoreBridge {
    runtime: tokio::runtime::Runtime,
    handle: CoreHandle,
    unanswered: Arc<AtomicUsize>,
    undelivered: Arc<AtomicUsize>,
    #[cfg(any(test, feature = "test-support"))]
    held: Held,
    #[cfg(any(test, feature = "test-support"))]
    jitter: Option<Arc<crate::jitter::Jitter>>,
    #[cfg(any(test, feature = "test-support"))]
    closing: tokio_util::sync::CancellationToken,
    #[cfg(any(test, feature = "test-support"))]
    abandoned: tokio_util::sync::CancellationToken,
    #[cfg(any(test, feature = "test-support"))]
    close_deadline: std::time::Duration,
    #[cfg(any(test, feature = "test-support"))]
    tasks: tokio_util::task::TaskTracker,
    #[cfg(any(test, feature = "test-support"))]
    order: Arc<std::sync::OnceLock<Order<kchess_client::events::QueuedEvent>>>,
    #[cfg(any(test, feature = "test-support"))]
    script: Option<crate::scripted::Script>,
}

#[cfg(any(test, feature = "test-support"))]
type Held = Arc<std::sync::Mutex<Option<(&'static str, tokio::sync::watch::Receiver<bool>)>>>;

#[cfg(any(test, feature = "test-support"))]
fn held_method(
    held: &Held,
) -> std::sync::MutexGuard<'_, Option<(&'static str, tokio::sync::watch::Receiver<bool>)>> {
    kchess_host::lock(held)
}

#[cfg(any(test, feature = "test-support"))]
pub struct HeldAnswers {
    held: Held,
    release: tokio::sync::watch::Sender<bool>,
}

#[cfg(any(test, feature = "test-support"))]
impl HeldAnswers {
    #[cfg(any(test, feature = "test-support"))]
    pub fn stop_holding(&self) {
        held_method(&self.held).take();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn held(&self) -> usize {
        let holding = usize::from(held_method(&self.held).is_some());
        self.release.receiver_count() - holding
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn release(self) {}
}

#[cfg(any(test, feature = "test-support"))]
impl Drop for HeldAnswers {
    fn drop(&mut self) {
        self.stop_holding();
        self.release.send_replace(true);
    }
}

struct Waiting(Arc<AtomicUsize>);

impl Waiting {
    fn start(count: &Arc<AtomicUsize>) -> Waiting {
        count.fetch_add(1, Ordering::SeqCst);
        Waiting(Arc::clone(count))
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl CoreBridge {
    pub fn new(runtime: tokio::runtime::Runtime, handle: CoreHandle) -> CoreBridge {
        CoreBridge {
            runtime,
            handle,
            unanswered: Arc::default(),
            undelivered: Arc::default(),
            #[cfg(any(test, feature = "test-support"))]
            held: Arc::default(),
            #[cfg(any(test, feature = "test-support"))]
            jitter: crate::jitter::Jitter::from_switches(),
            #[cfg(any(test, feature = "test-support"))]
            closing: tokio_util::sync::CancellationToken::new(),
            #[cfg(any(test, feature = "test-support"))]
            abandoned: tokio_util::sync::CancellationToken::new(),
            #[cfg(any(test, feature = "test-support"))]
            close_deadline: CLOSE_DEADLINE,
            #[cfg(any(test, feature = "test-support"))]
            tasks: tokio_util::task::TaskTracker::new(),
            #[cfg(any(test, feature = "test-support"))]
            order: Arc::default(),
            #[cfg(any(test, feature = "test-support"))]
            script: None,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn scripted(script: crate::scripted::Script) -> CoreBridge {
        #[allow(clippy::expect_used, reason = "tests only: a runtime with no thread")]
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("a runtime with no thread");
        CoreBridge {
            script: Some(script),
            jitter: None,
            ..CoreBridge::new(runtime, CoreHandle::detached())
        }
    }

    pub fn deliver(&self, events: kchess_client::Events) -> kchess_client::Events {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(jitter) = self.jitter.clone() {
            let (delivered, order) = delayed(
                self.runtime.handle(),
                events.0,
                jitter,
                &self.undelivered,
                (&self.closing, &self.tasks),
            );
            self.order.set(order).ok();
            return kchess_client::Events(delivered);
        }
        events
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hold(&self, method: &'static str) -> HeldAnswers {
        let (release, released) = tokio::sync::watch::channel(false);
        *held_method(&self.held) = Some((method, released));
        HeldAnswers {
            held: Arc::clone(&self.held),
            release,
        }
    }

    #[doc(hidden)]
    pub fn connection(&self) -> u64 {
        #[cfg(any(test, feature = "test-support"))]
        if self.script.is_some() {
            return crate::scripted::CONNECTION;
        }
        self.handle.connection()
    }

    pub fn focus(&self, focused: bool) {
        self.handle.focus(focused);
    }

    pub fn suspend(&self) {
        self.handle.suspend();
    }

    fn spawn<T: Send + 'static, W: Future<Output = Result<T, CoreError>> + Send + 'static>(
        &self,
        work: W,
    ) -> impl Future<Output = Result<T, CoreError>> + 'static + use<T, W> {
        let waiting = Waiting::start(&self.unanswered);
        #[cfg(any(test, feature = "test-support"))]
        let closed = self.closing.is_cancelled();
        #[cfg(not(any(test, feature = "test-support")))]
        let closed = false;
        let answer = (!closed).then(|| self.run(work, false));
        async move {
            let _waiting = waiting;
            match answer {
                Some(answer) => answer.await,
                None => Err(stopped()),
            }
        }
    }

    #[cfg(not(any(test, feature = "test-support")))]
    fn run<T: Send + 'static, W: Future<Output = Result<T, CoreError>> + Send + 'static>(
        &self,
        work: W,
        abort: bool,
    ) -> impl Future<Output = Result<T, CoreError>> + 'static + use<T, W> {
        run_on(self.runtime.handle(), work, abort)
    }

    #[cfg(any(test, feature = "test-support"))]
    fn run<T: Send + 'static, W: Future<Output = Result<T, CoreError>> + Send + 'static>(
        &self,
        work: W,
        abort: bool,
    ) -> impl Future<Output = Result<T, CoreError>> + 'static + use<T, W> {
        let (handed, answer) = tokio::sync::oneshot::channel();
        let delayed = self.jittered(work, handed);
        let task = self.runtime.spawn(delayed);
        let abort = abort.then(|| AbortOnDrop(task.abort_handle()));
        async move {
            let _abort = abort;
            answer.await.unwrap_or_else(|_| Err(stopped()))
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    fn jittered<T: Send + 'static, F: Future<Output = Result<T, CoreError>> + Send + 'static>(
        &self,
        answer: F,
        handed: tokio::sync::oneshot::Sender<Result<T, CoreError>>,
    ) -> impl Future<Output = ()> + Send + 'static + use<T, F> {
        let delay = self.jitter.as_ref().map(|jitter| jitter.answer());
        let (closing, abandoned) = (self.closing.clone(), self.abandoned.clone());
        let order = Arc::clone(&self.order);
        self.tasks.track_future(async move {
            let answer = abandoned
                .run_until_cancelled(answer)
                .await
                .unwrap_or_else(|| Err(stopped()));
            let sent = order.get().map(Order::sent);
            if let Some(delay) = delay {
                closing.run_until_cancelled(tokio::time::sleep(delay)).await;
            }
            if let (Some(order), Some(sent)) = (order.get(), sent) {
                closing.run_until_cancelled(order.delivered(sent)).await;
            }
            handed.send(answer).ok();
        })
    }

    pub(crate) fn lookup<C: CoreCall + Send + 'static>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + 'static + use<C>
    where
        C::Answer: Send,
    {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(script) = &self.script {
            return futures::future::Either::Left(self.scripted_answer(script, call));
        }
        let waiting = Waiting::start(&self.unanswered);
        let answer = self.handle.request(call);
        #[cfg(any(test, feature = "test-support"))]
        let answer = self.held_back(C::METHOD, answer);
        let answer = self.run(answer, true);
        let answer = async move {
            let _waiting = waiting;
            answer.await
        };
        #[cfg(any(test, feature = "test-support"))]
        let answer = futures::future::Either::Right(answer);
        answer
    }

    #[doc(hidden)]
    pub fn waiting(&self) -> usize {
        self.unanswered_calls() + self.undelivered.load(Ordering::SeqCst)
    }

    fn unanswered_calls(&self) -> usize {
        self.unanswered.load(Ordering::SeqCst)
    }

    pub fn request<C: CoreCall + Send + 'static>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + 'static + use<C>
    where
        C::Answer: Send,
    {
        let answer = self.answer(call);
        async move { answer.await.map_err(in_words_shown) }
    }

    fn answer<C: CoreCall + Send + 'static>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + 'static + use<C>
    where
        C::Answer: Send,
    {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(script) = &self.script {
            return futures::future::Either::Left(self.scripted_answer(script, call));
        }
        let answer = self.handle.request(call);
        #[cfg(any(test, feature = "test-support"))]
        let answer = self.held_back(C::METHOD, answer);
        let answer = self.spawn(answer);
        #[cfg(any(test, feature = "test-support"))]
        let answer = futures::future::Either::Right(answer);
        answer
    }

    #[cfg(any(test, feature = "test-support"))]
    fn scripted_answer<C: CoreCall + Send + 'static>(
        &self,
        script: &crate::scripted::Script,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + Send + 'static + use<C>
    where
        C::Answer: Send,
    {
        let waiting = Waiting::start(&self.unanswered);
        let answer = script.request(call);
        async move {
            let _waiting = waiting;
            answer.await
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    fn held_back<F: Future<Output: Send> + Send + 'static>(
        &self,
        method: &'static str,
        answer: F,
    ) -> impl Future<Output = F::Output> + Send + 'static + use<F> {
        let release = held_method(&self.held)
            .as_ref()
            .filter(|(holding, _)| *holding == method)
            .map(|(_, released)| released.clone());
        let closing = self.closing.clone();
        async move {
            let answer = answer.await;
            if let Some(mut release) = release {
                closing
                    .run_until_cancelled(release.wait_for(|released| *released))
                    .await;
            }
            answer
        }
    }

    #[track_caller]
    pub fn request_now<C: CoreCall + Send + 'static>(&self, call: C) -> Result<C::Answer, CoreError>
    where
        C::Answer: Send,
    {
        crate::slow_calls::call("a core call waited for (AppCore::request_now)");
        let answer = self.request(call);
        #[cfg(any(test, feature = "test-support"))]
        if self.script.is_some() {
            return futures::executor::block_on(answer);
        }
        self.runtime.block_on(answer)
    }

    pub fn reply(
        &self,
        id: u64,
        reply: HostReply,
    ) -> impl Future<Output = Result<(), CoreError>> + use<> {
        #[cfg(any(test, feature = "test-support"))]
        if self.script.is_some() {
            drop((id, reply));
            return futures::future::Either::Left(std::future::ready(Ok(())));
        }
        let answer = self.spawn(self.handle.reply(id, reply));
        #[cfg(any(test, feature = "test-support"))]
        let answer = futures::future::Either::Right(answer);
        answer
    }

    #[track_caller]
    pub(crate) fn close(&self) {
        crate::slow_calls::call("the core closing (AppCore::close)");
        #[cfg(any(test, feature = "test-support"))]
        if self.script.is_some() {
            self.closing.cancel();
            return;
        }
        #[cfg(any(test, feature = "test-support"))]
        let deadline = self.close_deadline;
        #[cfg(not(any(test, feature = "test-support")))]
        let deadline = CLOSE_DEADLINE;
        let handle = self.handle.clone();
        let closing = self.runtime.spawn(async move { handle.close().await });
        let closed = self
            .runtime
            .block_on(async { tokio::time::timeout(deadline, closing).await })
            .map_err(|_| text::services::the_core_did_not_close_within(deadline.as_secs()))
            .warn_on_err()
            .is_some();
        self.end_own_work(closed, deadline);
    }

    #[cfg(not(any(test, feature = "test-support")))]
    fn end_own_work(&self, _closed: bool, _deadline: std::time::Duration) {}

    #[cfg(any(test, feature = "test-support"))]
    fn end_own_work(&self, closed: bool, deadline: std::time::Duration) {
        self.closing.cancel();
        self.tasks.close();
        let ended = closed
            && self
                .runtime
                .block_on(async { tokio::time::timeout(deadline, self.tasks.wait()).await })
                .is_ok();
        if !ended {
            self.abandoned.cancel();
            self.runtime.block_on(self.tasks.wait());
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
struct Order<E> {
    source: Arc<std::sync::Mutex<tokio::sync::mpsc::Receiver<E>>>,
    taken: Arc<std::sync::atomic::AtomicU64>,
    delivered: tokio::sync::watch::Receiver<u64>,
}

#[cfg(any(test, feature = "test-support"))]
impl<E> Order<E> {
    fn sent(&self) -> u64 {
        let source = kchess_host::lock(&self.source);
        self.taken.load(Ordering::SeqCst) + source.len() as u64
    }

    async fn delivered(&self, count: u64) {
        let mut delivered = self.delivered.clone();
        delivered
            .wait_for(|delivered| *delivered >= count)
            .await
            .ok();
    }
}

#[cfg(any(test, feature = "test-support"))]
fn delayed<E: Send + 'static>(
    runtime: &tokio::runtime::Handle,
    events: tokio::sync::mpsc::Receiver<E>,
    jitter: Arc<crate::jitter::Jitter>,
    waiting: &Arc<AtomicUsize>,
    (closing, tasks): (
        &tokio_util::sync::CancellationToken,
        &tokio_util::task::TaskTracker,
    ),
) -> (tokio::sync::mpsc::Receiver<E>, Order<E>) {
    let (timed, mut due) = tokio::sync::mpsc::unbounded_channel();
    let (send, delivered) = tokio::sync::mpsc::channel(kchess_client::QUEUED_EVENTS);
    let (handed, handed_count) = tokio::sync::watch::channel(0u64);
    let order = Order {
        source: Arc::new(std::sync::Mutex::new(events)),
        taken: Arc::default(),
        delivered: handed_count,
    };
    let (source, taken) = (Arc::clone(&order.source), Arc::clone(&order.taken));
    let waiting = Arc::clone(waiting);
    let ended = closing.clone();
    let closing = closing.clone();
    tasks.spawn_on(
        async move {
            let next = || {
                std::future::poll_fn(|cx| {
                    let mut source = kchess_host::lock(&source);
                    source.poll_recv(cx).map(|event| {
                        event.map(|event| (event, taken.fetch_add(1, Ordering::SeqCst) + 1))
                    })
                })
            };
            let mut last = tokio::time::Instant::now();
            while let Some(Some((event, number))) = closing.run_until_cancelled(next()).await {
                last = last.max(tokio::time::Instant::now() + jitter.event());
                let counted = Waiting::start(&waiting);
                if timed.send((event, number, last, counted)).is_err() {
                    break;
                }
            }
        },
        runtime,
    );
    let closing = ended;
    tasks.spawn_on(
        async move {
            while let Some(Some((event, number, at, _waiting))) =
                closing.run_until_cancelled(due.recv()).await
            {
                let slept = closing.run_until_cancelled(tokio::time::sleep_until(at));
                if slept.await.is_none() || send.send(event).await.is_err() {
                    break;
                }
                handed.send_replace(number);
            }
        },
        runtime,
    );
    (delivered, order)
}

const CLOSE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(5);

fn stopped() -> CoreError {
    CoreError::new(text::services::THE_KCHESS_CORE_STOPPED)
}

struct AbortOnDrop(tokio::task::AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg_attr(any(test, feature = "test-support"), allow(dead_code))]
fn run_on<T: Send + 'static, W: Future<Output = Result<T, CoreError>> + Send + 'static>(
    runtime: &tokio::runtime::Handle,
    work: W,
    abort: bool,
) -> impl Future<Output = Result<T, CoreError>> + 'static + use<T, W> {
    let task = runtime.spawn(work);
    let abort = abort.then(|| AbortOnDrop(task.abort_handle()));
    async move {
        let _abort = abort;
        task.await.unwrap_or_else(|_| Err(stopped()))
    }
}

#[derive(Default)]
pub(crate) struct Reads {
    latest: u64,
    edits: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Read {
    id: u64,
    edits: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Edits(u64);

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Show,
    Superseded,
    Again,
}

impl Reads {
    pub(crate) fn start(&mut self) -> Read {
        self.latest += 1;
        Read {
            id: self.latest,
            edits: self.edits,
        }
    }

    pub(crate) fn edited(&mut self) {
        self.edits += 1;
    }

    pub(crate) fn edits(&self) -> Edits {
        Edits(self.edits)
    }

    pub(crate) fn edited_since(&self, before: Edits) -> bool {
        self.edits != before.0
    }

    pub(crate) fn answer(&self, read: Read) -> Answer {
        if read.id != self.latest {
            Answer::Superseded
        } else if read.edits != self.edits {
            Answer::Again
        } else {
            Answer::Show
        }
    }
}

pub(crate) fn on_profile_change(
    cx: &mut App,
    areas: &'static [ProfileArea],
    reload: impl Fn(&mut App) + 'static,
) {
    profile_changes(cx, areas, reload).detach();
}

pub fn profile_changes(
    cx: &mut App,
    areas: &'static [ProfileArea],
    reload: impl Fn(&mut App) + 'static,
) -> Subscription {
    let events = cx.global::<AppCore>().events.clone();
    cx.subscribe(&events, move |_, event: &ClientEvent, cx| {
        let change = match event {
            ClientEvent::Reconnected => return reload(cx),
            ClientEvent::Event(CoreEvent::ProfileChanged(change)) => change,
            _ => return,
        };
        if change.origin == cx.global::<AppCore>().bridge.connection() {
            return;
        }
        if change.areas.iter().any(|area| areas.contains(area)) {
            reload(cx);
        }
    })
}

#[derive(Default)]
pub struct AlertsOwnerGlobal(pub Option<u64>);

impl Global for AlertsOwnerGlobal {}

pub fn alerts_here(cx: &App) -> bool {
    let own = cx.global::<AppCore>().bridge.connection();
    cx.try_global::<AlertsOwnerGlobal>()
        .and_then(|owner| owner.0)
        .is_none_or(|owner| owner == own)
}

#[derive(Clone)]
pub struct AppCore {
    pub bridge: Arc<CoreBridge>,
    pub events: Entity<CoreEvents>,
}

impl Global for AppCore {}

impl AppCore {
    pub(crate) fn snapshot<T, C, V>(
        &self,
        entity: Entity<V>,
        call: impl Fn() -> C + 'static,
        current: impl Fn(&V) -> bool + 'static,
        apply: impl FnOnce(&Entity<V>, kchess_contracts::types::Revised<T>, &mut App) + 'static,
        cx: &mut App,
    ) where
        T: Send + 'static,
        V: 'static,
        C: CoreCall<Answer = kchess_contracts::types::Revised<T>> + Send + 'static,
    {
        let core = self.clone();
        let first = self.request(call());
        cx.spawn(async move |cx| {
            let mut result = first.await.warn_on_err();
            for seconds in [1, 3, 10] {
                if result.is_some() {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(seconds))
                    .await;
                if !cx.update(|cx| current(entity.read(cx))) {
                    return;
                }
                result = core.request(call()).await.warn_on_err();
            }
            if let Some(snapshot) = result {
                cx.update(|cx| apply(&entity, snapshot, cx));
            }
        })
        .detach();
    }

    pub fn request<C: CoreCall + Send + 'static>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + 'static + use<C>
    where
        C::Answer: Send,
    {
        self.bridge.request(call)
    }

    pub fn lookup<C: CoreCall + Send + 'static>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + 'static + use<C>
    where
        C::Answer: Send,
    {
        self.bridge.lookup(call)
    }
}

pub fn service_folder() -> Option<std::path::PathBuf> {
    kchess_client::discovery::runtime_dir()
}

fn in_words_shown(mut error: CoreError) -> CoreError {
    error.message = kchess_ui::text::said(&error.said);
    error
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_dropped_lookup_stops_its_work() {
        struct Dropped(std::sync::mpsc::Sender<()>);
        impl Drop for Dropped {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (sender, dropped) = std::sync::mpsc::channel();
        let (started, running) = std::sync::mpsc::channel();
        let lookup = super::run_on(
            runtime.handle(),
            async move {
                let _work = Dropped(sender);
                let _ = started.send(());
                std::future::pending::<Result<(), kchess_contracts::CoreError>>().await
            },
            true,
        );
        running.recv().unwrap();
        drop(lookup);
        assert!(
            dropped
                .recv_timeout(std::time::Duration::from_secs(5))
                .is_ok(),
            "the work went on after its lookup was dropped"
        );
    }
}
