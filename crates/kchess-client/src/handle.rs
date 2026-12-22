use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use crate::events::{EventQueue, Events, QUEUED_EVENTS};
use kchess_contracts::calls::CoreCall;
use kchess_contracts::{CoreError, CoreEvent, HostReply, HostRequest, Level};
use kchess_host::config::Config;
use kchess_host::lock;
use serde_json::{Value, json};

use crate::client::{Client, ClientEvent, ConnectError, Hello, Start, connect_or_start};
use crate::transport::Stream;

const STOPPED: kchess_contracts::said::Said = kchess_contracts::said::THE_KCHESS_CORE_STOPPED;
const FOCUS_UNKNOWN: u8 = 0;
const FOCUS_BLURRED: u8 = 1;
const FOCUS_FOCUSED: u8 = 2;

pub use kchess_contracts::core_api::BoxFuture;

pub trait InProcessCore: Send + Sync + 'static {
    fn connect(&self) -> Result<(Stream, String), String>;
    fn close(&self) -> BoxFuture<()>;
}

pub struct Embedding {
    pub config: Config,
    pub log: Log,
}

pub type Embed =
    Arc<dyn Fn(Embedding) -> Result<Arc<dyn InProcessCore>, String> + Send + Sync + 'static>;

const RESTART_FIRST: Duration = Duration::from_millis(200);
const RESTART_LIMIT: Duration = Duration::from_secs(5);

pub const CORE_STACK: usize = 8 * 1024 * 1024;

pub fn core_runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("kchess-core")
        .thread_stack_size(CORE_STACK)
        .build()
}

pub type Log = Arc<dyn Fn(Level, &str, &str) + Send + Sync>;
pub type Answer = Arc<dyn Fn(HostRequest) -> HostReply + Send + Sync>;

pub enum Mode {
    Embedded,
    Service { binary: PathBuf },
}

pub struct Options {
    pub config: Config,
    pub hello: Hello,
    pub mode: Mode,
    pub embed: Embed,
    pub reconnect: bool,
    pub log: Log,
    pub answer: Option<Answer>,
}

type Slot = Arc<Mutex<Option<Client>>>;

#[derive(Clone)]
pub struct CoreHandle {
    slot: Slot,
    owned: Option<Arc<dyn InProcessCore>>,
    focused: Arc<AtomicU8>,
}

impl CoreHandle {
    pub async fn open(options: Options) -> Result<(CoreHandle, Events), ConnectError> {
        let Options {
            config,
            hello,
            mode,
            embed,
            reconnect,
            log,
            answer,
        } = options;
        let (events, received) = crate::events::queue(QUEUED_EVENTS);
        let focused: Arc<AtomicU8> = Arc::default();
        let (client, incoming, owned, restart) = match mode {
            Mode::Embedded => {
                let core = embed(Embedding { config, log }).map_err(|error| {
                    ConnectError::Failed(kchess_contracts::said::Said::data(error))
                })?;
                let (stream, token) = core.connect().map_err(|error| {
                    ConnectError::Failed(kchess_contracts::said::Said::data(error))
                })?;
                let (client, incoming) = match Client::over(stream, token, &hello).await {
                    Ok(connected) => connected,
                    Err(error) => {
                        core.close().await;
                        return Err(error);
                    }
                };
                (client, incoming, Some(core), None)
            }
            Mode::Service { binary } => {
                let profile = config.data_dir.clone();
                let start = Start {
                    binary,
                    config,
                    runtime: crate::discovery::runtime_dir(),
                };
                let (client, incoming) = connect_or_start(&profile, &hello, &start).await?;
                let restart = reconnect.then(|| Restart {
                    profile,
                    hello,
                    start,
                    log,
                    focused: Arc::clone(&focused),
                });
                (client, incoming, None, restart)
            }
        };
        let slot = Arc::new(Mutex::new(Some(client)));
        tokio::spawn(pump(
            Arc::downgrade(&slot),
            incoming,
            events,
            answer,
            restart,
        ));
        let handle = CoreHandle {
            slot,
            owned,
            focused,
        };
        Ok((handle, received))
    }

    #[doc(hidden)]
    pub fn detached() -> CoreHandle {
        CoreHandle {
            slot: Arc::new(Mutex::new(None)),
            owned: None,
            focused: Arc::default(),
        }
    }

    fn client(&self) -> Option<Client> {
        lock(&self.slot).clone()
    }

    pub fn connection(&self) -> u64 {
        self.client().map_or(0, |client| client.connection())
    }

    pub fn call(
        &self,
        method: &str,
        args: Vec<Value>,
    ) -> impl Future<Output = Result<Value, CoreError>> + Send + 'static + use<> {
        let call: BoxFuture<Result<Value, CoreError>> = match self.client() {
            Some(client) => Box::pin(client.call(method, args)),
            None => Box::pin(std::future::ready(Err(CoreError::new(STOPPED)))),
        };
        call
    }

    pub fn request<C: CoreCall>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + Send + 'static + use<C> {
        let answer = call.args().map(|args| self.call(C::METHOD, args));
        async move { kchess_contracts::calls::decode::<C>(answer?.await?) }
    }

    pub fn reply(
        &self,
        id: u64,
        reply: HostReply,
    ) -> impl Future<Output = Result<(), CoreError>> + Send + 'static + use<> {
        let client = self.client();
        async move { reply_to(client, id, reply).await }
    }

    pub fn focus(&self, focused: bool) {
        self.focused.store(
            if focused {
                FOCUS_FOCUSED
            } else {
                FOCUS_BLURRED
            },
            Ordering::SeqCst,
        );
        if let Some(client) = self.client() {
            client.focus(focused);
        }
    }

    pub fn suspend(&self) {
        if let Some(client) = self.client() {
            client.suspend();
        }
    }

    pub async fn close(&self) {
        drop(lock(&self.slot).take());
        if let Some(core) = &self.owned {
            core.close().await;
        }
    }
}

async fn reply_to(client: Option<Client>, id: u64, reply: HostReply) -> Result<(), CoreError> {
    let client = client.ok_or_else(|| CoreError::new(STOPPED))?;
    let reply = serde_json::to_value(reply).map_err(|cause| {
        CoreError::wrap(kchess_contracts::said::COULD_NOT_ANSWER_THE_CORE, cause)
    })?;
    client
        .call(kchess_contracts::host::REPLY_METHOD, vec![json!(id), reply])
        .await
        .map(|_| ())
}

async fn deliver(
    slot: &Weak<Mutex<Option<Client>>>,
    crate::events::QueuedEvent(event, charge): crate::events::QueuedEvent,
    events: &mut EventQueue,
    answer: Option<&Answer>,
) {
    if let (Some(answer), ClientEvent::Event(CoreEvent::HostRequest(ask))) = (answer, &event) {
        let reply = answer(ask.request.clone());
        if let Some(slot) = slot.upgrade() {
            let client = lock(&slot).clone();
            let _ = reply_to(client, ask.id, reply).await;
        }
        return;
    }
    let host = matches!(event, ClientEvent::Event(CoreEvent::HostRequest(_)));
    if events.charged(event, charge).is_err()
        && host
        && let Some(slot) = slot.upgrade()
        && let Some(client) = lock(&slot).as_ref()
    {
        client.disconnect();
    }
}

struct Restart {
    profile: PathBuf,
    hello: Hello,
    start: Start,
    log: Log,
    focused: Arc<AtomicU8>,
}

impl Restart {
    async fn reconnect(&self, slot: &Weak<Mutex<Option<Client>>>) -> Option<Events> {
        (self.log)(Level::Warn, "core", "The core stopped; reconnecting.");
        let mut delay = RESTART_FIRST;
        loop {
            if closed(slot) {
                return None;
            }
            match connect_or_start(&self.profile, &self.hello, &self.start).await {
                Ok((client, incoming)) => {
                    match self.focused.load(Ordering::SeqCst) {
                        FOCUS_UNKNOWN => {}
                        known => client.focus(known == FOCUS_FOCUSED),
                    }
                    let slot = slot.upgrade()?;
                    let mut current = lock(&slot);
                    current.as_ref()?;
                    *current = Some(client);
                    return Some(incoming);
                }
                Err(error) => {
                    (self.log)(
                        Level::Warn,
                        "core",
                        &format!("The core could not restart: {error}"),
                    );
                    tokio::time::sleep(delay).await;
                    delay = (delay * 2).min(RESTART_LIMIT);
                }
            }
        }
    }
}

fn closed(slot: &Weak<Mutex<Option<Client>>>) -> bool {
    slot.upgrade().is_none_or(|slot| lock(&slot).is_none())
}

async fn pump(
    slot: Weak<Mutex<Option<Client>>>,
    mut incoming: Events,
    mut events: EventQueue,
    answer: Option<Answer>,
    restart: Option<Restart>,
) {
    loop {
        while let Some(event) = incoming.0.recv().await {
            if event.0 == ClientEvent::Closed {
                break;
            }
            deliver(&slot, event, &mut events, answer.as_ref()).await;
        }
        let Some(restart) = restart.as_ref().filter(|_| !closed(&slot)) else {
            let _ = events.send(ClientEvent::Closed);
            return;
        };
        match restart.reconnect(&slot).await {
            Some(again) => {
                incoming = again;
                let _ = events.send(ClientEvent::Reconnected);
            }
            None => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_core_runtime_holds_a_deep_call() {
        #[inline(never)]
        fn deep(depth: usize) -> u8 {
            let frame = std::hint::black_box([depth as u8; 64 * 1024]);
            if depth == 0 {
                frame[0]
            } else {
                deep(depth - 1).wrapping_add(frame[frame.len() - 1])
            }
        }
        let runtime = core_runtime().expect("runtime");
        let answer = runtime.block_on(async { tokio::spawn(async { deep(48) }).await });
        assert!(answer.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn a_closed_handle_stops_restarting_the_core_even_while_a_clone_is_held() {
        let profile = tempfile::tempdir().expect("profile");
        let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&attempts);
        let restart = Restart {
            profile: profile.path().to_path_buf(),
            hello: Hello {
                kind: "test".into(),
                capabilities: Vec::new(),
            },
            start: Start {
                binary: profile.path().join("no-such-core"),
                config: Config::new(profile.path().to_path_buf()),
                runtime: Some(profile.path().join("run")),
            },
            log: Arc::new(move |_, _, message: &str| {
                if message.starts_with("The core could not restart") {
                    counted.fetch_add(1, Ordering::SeqCst);
                }
            }),
            focused: Arc::default(),
        };
        let closed_but_held: Slot = Arc::new(Mutex::new(None));

        let reconnected = tokio::time::timeout(
            Duration::from_secs(3),
            restart.reconnect(&Arc::downgrade(&closed_but_held)),
        )
        .await;

        assert!(
            matches!(reconnected, Ok(None)),
            "kept restarting after close"
        );
        assert_eq!(attempts.load(Ordering::SeqCst), 0);

        let (client, _queue) = crate::client::tests::stalled_writer(8);
        let handle = CoreHandle::detached();
        *lock(&handle.slot) = Some(client);
        let held = handle.clone();
        let slot = Arc::downgrade(&handle.slot);
        let retry = tokio::spawn(async move { restart.reconnect(&slot).await });
        tokio::time::timeout(Duration::from_secs(10), async {
            while attempts.load(Ordering::SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .unwrap();
        handle.close().await;
        tokio::time::advance(Duration::from_secs(60)).await;
        assert!(
            tokio::time::timeout(RESTART_LIMIT, retry)
                .await
                .unwrap()
                .unwrap()
                .is_none()
        );
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
        assert!(held.client().is_none());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_stopped_core_is_reconnected_and_told_the_focus_again() {
        use crate::discovery;
        use crate::protocol::{self, Frame, read_frame, write_frame};
        use tokio::net::{UnixListener, UnixStream};

        async fn welcome(listener: &UnixListener, connection: u64) -> UnixStream {
            let (mut stream, _) = listener.accept().await.expect("a client");
            let hello = read_frame(&mut stream).await.expect("hello");
            assert!(matches!(hello, Some(Frame::Hello { .. })), "{hello:?}");
            let welcome = Frame::Welcome {
                connection,
                release: protocol::release(),
                protocol: protocol::protocol(),
            };
            write_frame(&mut stream, &welcome).await.expect("welcome");
            stream
        }

        let folder = tempfile::tempdir().expect("profile");
        let profile = folder.path().to_path_buf();
        let socket = profile.join("core.sock");
        let listener = UnixListener::bind(&socket).expect("bind");
        let advertise = || {
            let info = discovery::CoreInfo {
                pid: std::process::id(),
                socket: socket.to_string_lossy().into(),
                release: protocol::release(),
                protocol: protocol::protocol(),
                started_at: 0,
            };
            let info = serde_json::to_vec(&info).expect("info");
            discovery::write_private(&profile.join(discovery::INFO_FILE), &info).expect("listed");
            discovery::write_private(&profile.join(discovery::TOKEN_FILE), b"token")
                .expect("its token");
        };
        advertise();
        let hello = Hello {
            kind: "test".into(),
            capabilities: Vec::new(),
        };
        let (connected, first) =
            tokio::join!(Client::connect(&profile, &hello), welcome(&listener, 1));
        let (client, incoming) = connected.expect("connected");
        let (failed, mut failures) = tokio::sync::mpsc::unbounded_channel();
        let restart = Restart {
            profile: profile.clone(),
            hello,
            start: Start {
                binary: profile.join("no-such-core"),
                config: Config::new(profile.clone()),
                runtime: Some(profile.join("run")),
            },
            log: Arc::new(move |_, _, message: &str| {
                if message.starts_with("The core could not restart") {
                    let _ = failed.send(());
                }
            }),
            focused: Arc::new(AtomicU8::new(FOCUS_FOCUSED)),
        };
        let slot: Slot = Arc::new(Mutex::new(Some(client)));
        let (events, mut received) = crate::events::queue(QUEUED_EVENTS);
        let pumping = tokio::spawn(pump(
            Arc::downgrade(&slot),
            incoming,
            events,
            None,
            Some(restart),
        ));

        std::fs::remove_file(profile.join(discovery::INFO_FILE)).expect("unlisted");
        drop(first);
        failures.recv().await.expect("a restart that failed");
        advertise();
        let mut again = welcome(&listener, 2).await;

        assert_eq!(
            read_frame(&mut again).await.expect("read"),
            Some(Frame::Focus { focused: true })
        );
        assert_eq!(received.recv().await, Some(ClientEvent::Reconnected));
        let connection = lock(&slot).as_ref().map(Client::connection);
        assert_eq!(connection, Some(2));
        pumping.abort();
    }
}
