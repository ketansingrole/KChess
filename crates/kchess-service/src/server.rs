use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_contracts::{CoreError, CoreEvent};
use kchess_core::connection::ClientInfo;
use kchess_core::profile_lock::is_profile_in_use;
use kchess_core::{Config, Core, Host, Level};
use tokio::io::{ReadHalf, WriteHalf};
use tokio::sync::{Notify, Semaphore, mpsc};
use tokio::task::JoinHandle;

use crate::discovery::{self, CoreInfo};
use crate::protocol::{
    self, ClientSummary, Frame, MAX_HELLO, RefuseReason, StartReport, read_frame,
    read_frame_within, write_frame,
};
use crate::transport::{self, Listener, Stream};

const HELLO_DEADLINE: Duration = Duration::from_secs(5);
const AFTER_A_FAILED_ACCEPT: Duration = Duration::from_millis(100);
const MAX_HANDSHAKES: usize = 32;
const QUEUED_FRAMES_PER_CLIENT: usize = 1024;
const FLUSH_DEADLINE: Duration = Duration::from_secs(2);
const LOG_LIMIT: u64 = 5 * 1024 * 1024;

pub struct ServeOptions {
    pub config: Config,
    pub idle: Duration,
}

#[derive(Clone)]
struct Outbox {
    frames: mpsc::Sender<(Frame, protocol::Charge)>,
    budget: protocol::CallBudget,
}

fn outbox(capacity: usize) -> (Outbox, mpsc::Receiver<(Frame, protocol::Charge)>) {
    let (frames, receiver) = mpsc::channel(capacity);
    (
        Outbox {
            frames,
            budget: protocol::CallBudget::default(),
        },
        receiver,
    )
}

impl Outbox {
    fn try_send(&self, frame: Frame) -> Result<(), ()> {
        let charge = self.budget.reserve_frame(&frame).ok_or(())?;
        self.frames.try_send((frame, charge)).map_err(|_| ())
    }
}

type Outlet = (Outbox, Arc<Notify>);

enum Sink {
    File(Mutex<Option<std::fs::File>>),
    Frontend(kchess_client::Log),
}

pub(crate) struct ServiceHost {
    clients: Mutex<HashMap<u64, Outlet>>,
    log: Sink,
}

impl ServiceHost {
    pub(crate) fn logging_to(log: kchess_client::Log) -> ServiceHost {
        ServiceHost {
            clients: Mutex::new(HashMap::new()),
            log: Sink::Frontend(log),
        }
    }

    fn new(profile: &std::path::Path) -> ServiceHost {
        let path = profile.join("logs").join("service.log");
        let log = std::fs::create_dir_all(profile.join("logs"))
            .ok()
            .and_then(|()| {
                let fresh = std::fs::metadata(&path).is_ok_and(|meta| meta.len() > LOG_LIMIT);
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(!fresh)
                    .write(true)
                    .truncate(fresh)
                    .open(&path)
                    .ok()
            });
        ServiceHost {
            clients: Mutex::new(HashMap::new()),
            log: Sink::File(Mutex::new(log)),
        }
    }

    fn add(&self, connection: u64, sender: Outbox, cut: Arc<Notify>) {
        if let Ok(mut clients) = self.clients.lock() {
            clients.insert(connection, (sender, cut));
        }
    }

    fn remove(&self, connection: u64) {
        if let Ok(mut clients) = self.clients.lock() {
            clients.remove(&connection);
        }
    }

    fn cut_off(&self, connection: u64) {
        let removed = self
            .clients
            .lock()
            .ok()
            .and_then(|mut clients| clients.remove(&connection));
        if let Some((_, cut)) = removed {
            cut.notify_one();
        }
    }

    fn send(&self, connection: u64, sender: &Outbox, event: CoreEvent) {
        let droppable = event.coalesced();
        let name = event.name();
        let frame = match frame(event) {
            Ok(frame) => frame,
            Err(cause) => {
                self.log(
                    Level::Error,
                    "service",
                    &format!("Could not send {name}: {cause}"),
                );
                return;
            }
        };
        if sender.try_send(frame).is_err() && !droppable {
            self.log(
                Level::Warn,
                "service",
                &format!("Client {connection} fell behind on {name}; disconnecting it."),
            );
            self.cut_off(connection);
        }
    }
}

fn frame(event: CoreEvent) -> serde_json::Result<Frame> {
    Ok(Frame::Event {
        name: event.name().to_string(),
        payload: event.into_payload()?,
    })
}

impl Host for ServiceHost {
    fn log(&self, level: Level, scope: &str, message: &str) {
        let file = match &self.log {
            Sink::File(file) => file,
            Sink::Frontend(log) => return log(level, scope, message),
        };
        if let Ok(mut log) = file.lock()
            && let Some(file) = log.as_mut()
        {
            let at = kchess_core::time::now_ms();
            let message = kchess_host::redact(message);
            let line = format!("{at} {} [{scope}] {message}\n", level.name());
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn emit(&self, event: CoreEvent) {
        let clients: Vec<(u64, Outbox)> = self
            .clients
            .lock()
            .map(|clients| {
                clients
                    .iter()
                    .map(|(id, (tx, _))| (*id, tx.clone()))
                    .collect()
            })
            .unwrap_or_default();
        for (connection, sender) in clients {
            self.send(connection, &sender, event.clone());
        }
    }

    fn emit_to(&self, connection: u64, event: CoreEvent) {
        let sender = self
            .clients
            .lock()
            .ok()
            .and_then(|clients| clients.get(&connection).map(|(tx, _)| tx.clone()));
        if let Some(sender) = sender {
            self.send(connection, &sender, event);
        }
    }
}

pub(crate) struct State {
    core: Arc<Core>,
    host: Arc<ServiceHost>,
    token: String,
    release: String,
    protocol: String,
    active: AtomicUsize,
    handshakes: Semaphore,
    clients_changed: Notify,
    shutdown: Notify,
    closing: Mutex<bool>,
}

impl State {
    pub(crate) fn new(core: Arc<Core>, host: Arc<ServiceHost>, token: String) -> Arc<State> {
        Arc::new(State {
            core,
            host,
            token,
            release: protocol::release(),
            protocol: protocol::protocol(),
            active: AtomicUsize::new(0),
            handshakes: Semaphore::new(MAX_HANDSHAKES),
            clients_changed: Notify::new(),
            shutdown: Notify::new(),
            closing: Mutex::new(false),
        })
    }

    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    pub(crate) fn core(&self) -> &Arc<Core> {
        &self.core
    }
}

pub struct Serving {
    core: Arc<Core>,
    host: Arc<ServiceHost>,
    state: Arc<State>,
    listener: Listener,
    idle: Duration,
}

async fn hold_start_lock(profile: &Path) -> Result<std::fs::File, StartReport> {
    let path = profile.join(discovery::START_LOCK);
    let held = tokio::task::spawn_blocking(move || {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
        file.lock()?;
        Ok::<_, std::io::Error>(file)
    })
    .await
    .map_err(std::io::Error::other)
    .and_then(|held| held);
    held.map_err(|cause| {
        failed(&CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_LOCK_THE_PROFILE,
            cause,
        ))
    })
}

fn failed(error: &CoreError) -> StartReport {
    StartReport::failed(error.said.clone())
}

fn failed_with(said: kchess_contracts::said::Said) -> StartReport {
    StartReport::failed(said)
}

pub async fn start(options: ServeOptions) -> Result<Serving, StartReport> {
    let profile: PathBuf = discovery::canonical(&options.config.data_dir).map_err(|error| {
        failed_with(kchess_contracts::said::the_profile_is_unavailable(
            error.to_string(),
        ))
    })?;
    let starting = hold_start_lock(&profile).await?;
    let host = Arc::new(ServiceHost::new(&profile));
    let mut config = options.config;
    config.data_dir = profile.clone();
    let core = Core::open(config, Arc::clone(&host) as Arc<dyn Host>).map_err(|error| {
        if is_profile_in_use(&error) {
            StartReport::AlreadyRunning
        } else {
            failed(&error)
        }
    })?;
    core.serve_connections();
    let core = Arc::new(core);

    let _ = std::fs::remove_file(profile.join(discovery::INFO_FILE));
    let _ = std::fs::remove_file(profile.join(discovery::TOKEN_FILE));
    let socket = discovery::socket_path(&profile).map_err(|error| {
        failed_with(kchess_contracts::said::the_socket_folder_is_unavailable(
            error.to_string(),
        ))
    })?;
    let listener = Listener::bind(&socket).map_err(|error| {
        failed_with(kchess_contracts::said::the_socket_could_not_open(
            error.to_string(),
        ))
    })?;
    {
        let profile = profile.clone();
        let socket = socket.clone();
        core.before_release(move || {
            transport::remove(&socket);
            let _ = std::fs::remove_file(profile.join(discovery::INFO_FILE));
            let _ = std::fs::remove_file(profile.join(discovery::TOKEN_FILE));
        });
    }
    let token = discovery::new_token()
        .map_err(|error| failed_with(kchess_contracts::said::no_token(error.to_string())))?;
    discovery::write_private(&profile.join(discovery::TOKEN_FILE), token.as_bytes()).map_err(
        |error| {
            failed_with(kchess_contracts::said::the_token_could_not_be_written(
                error.to_string(),
            ))
        },
    )?;
    let info = CoreInfo {
        pid: std::process::id(),
        socket: socket.to_string_lossy().to_string(),
        release: protocol::release(),
        protocol: protocol::protocol(),
        started_at: u64::try_from(kchess_core::time::now_ms()).unwrap_or(0),
    };
    let text = serde_json::to_vec_pretty(&info)
        .map_err(|error| failed_with(kchess_contracts::said::Said::data(error.to_string())))?;
    discovery::write_private(&profile.join(discovery::INFO_FILE), &text).map_err(|error| {
        failed_with(kchess_contracts::said::file_could_not_be_written(
            "core.json",
            error.to_string(),
        ))
    })?;
    drop(starting);
    host.log(
        Level::Info,
        "service",
        &format!(
            "Serving {} ({} {})",
            profile.display(),
            info.release,
            info.protocol
        ),
    );

    let state = State::new(Arc::clone(&core), Arc::clone(&host), token);
    Ok(Serving {
        core,
        host,
        state,
        listener,
        idle: options.idle,
    })
}

impl Serving {
    pub async fn run(self) {
        let Serving {
            core,
            host,
            state,
            listener,
            idle,
        } = self;
        tokio::spawn(idle_watch(Arc::clone(&state), idle));

        loop {
            tokio::select! {
                (stream, same_user) = accepted(|| listener.accept(), &*host) => {
                    let state = Arc::clone(&state);
                    tokio::spawn(async move { handle(state, stream, same_user).await });
                }
                () = state.shutdown.notified() => break,
                () = terminated() => break,
            }
        }

        host.log(Level::Info, "service", "Closing.");
        core.close().await;
    }
}

async fn accepted<T, F: Future<Output = std::io::Result<T>>>(
    accept: impl Fn() -> F,
    host: &dyn Host,
) -> T {
    let mut told = None;
    loop {
        match accept().await {
            Ok(accepted) => return accepted,
            Err(error) => {
                let failure = error.to_string();
                if told.as_ref() != Some(&failure) {
                    host.log(Level::Warn, "service", &format!("Accept failed: {failure}"));
                    told = Some(failure);
                }
                tokio::time::sleep(AFTER_A_FAILED_ACCEPT).await;
            }
        }
    }
}

async fn terminated() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = term.recv() => {}
                    _ = tokio::signal::ctrl_c() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

async fn idle_watch(state: Arc<State>, idle: Duration) {
    loop {
        if state.active.load(Ordering::SeqCst) == 0 {
            tokio::select! {
                () = tokio::time::sleep(idle) => {
                    let mut closing =
                        state.closing.lock().unwrap_or_else(|poison| poison.into_inner());
                    if state.active.load(Ordering::SeqCst) == 0 {
                        *closing = true;
                        drop(closing);
                        state.shutdown.notify_one();
                        return;
                    }
                }
                () = state.clients_changed.notified() => {}
            }
        } else {
            state.clients_changed.notified().await;
        }
    }
}

fn version_refusal(core: &str, client: &str) -> kchess_contracts::said::Said {
    if core == client {
        kchess_contracts::said::another_build_runs_this_profiles_core(core)
    } else {
        kchess_contracts::said::another_release_runs_this_profiles_core(core, client)
    }
}

pub(crate) async fn handle(state: Arc<State>, stream: Stream, same_user: bool) {
    let Ok(handshake) = state.handshakes.try_acquire() else {
        return;
    };
    let (mut reader, mut writer) = tokio::io::split(stream);
    let Ok(Ok(Some(hello))) =
        tokio::time::timeout(HELLO_DEADLINE, read_frame_within(&mut reader, MAX_HELLO)).await
    else {
        return;
    };
    drop(handshake);
    let Frame::Hello {
        token,
        kind,
        release,
        protocol,
        capabilities,
    } = hello
    else {
        return;
    };
    if !same_user || !discovery::same_token(&token, &state.token) {
        let _ = write_frame(
            &mut writer,
            &Frame::Refuse {
                reason: RefuseReason::Unauthorized,
                message: kchess_contracts::said::THIS_CLIENT_MAY_NOT_USE_THE_CORE.english(),
                said: Some(kchess_contracts::said::THIS_CLIENT_MAY_NOT_USE_THE_CORE),
                sole: false,
                clients: Vec::new(),
            },
        )
        .await;
        return;
    }
    if protocol != state.protocol || release != state.release {
        refuse_version(&state, &mut writer, &release).await;
        return;
    }

    let connection = {
        let closing = state
            .closing
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if *closing {
            return;
        }
        let connection = state.core.connect(ClientInfo {
            kind,
            release,
            capabilities,
        });
        state.active.fetch_add(1, Ordering::SeqCst);
        connection
    };
    serve_client(&state, connection, reader, writer).await;
}

async fn serve_client(
    state: &State,
    connection: u64,
    mut reader: ReadHalf<Stream>,
    mut writer: WriteHalf<Stream>,
) {
    let (sender, mut queue) = outbox(QUEUED_FRAMES_PER_CLIENT);
    let cut = Arc::new(Notify::new());
    welcome(state, connection, &sender, &cut);
    let mut writing = tokio::spawn(async move {
        while let Some((frame, _charge)) = queue.recv().await {
            if send(&mut writer, &frame).await.is_err() {
                break;
            }
        }
    });

    let mut calls = Calls::new(Arc::clone(&cut));
    let (mut fell_behind, mut writer_ended) = (false, false);
    loop {
        let frame = tokio::select! {
            read = read_frame(&mut reader) => match read {
                Ok(Some(frame)) => frame,
                _ => break,
            },
            () = cut.notified() => {
                fell_behind = true;
                break;
            }
            _ = &mut writing => {
                writer_ended = true;
                break;
            }
        };
        match frame {
            Frame::Call { id, method, args } => {
                if !calls.start(&state.core, connection, &sender, id, method, args) {
                    fell_behind = true;
                    break;
                }
            }
            Frame::Cancel { id } => {
                if calls.cancel(id) {
                    let cancelled = sender.try_send(Frame::Result {
                        id,
                        answer: CoreError::aborted(kchess_contracts::said::THE_CALL_WAS_CANCELLED)
                            .into(),
                    });
                    if cancelled.is_err() {
                        fell_behind = true;
                        break;
                    }
                }
            }
            Frame::Focus { focused } => state.core.focus(connection, focused),
            Frame::Suspend => state.core.suspend_connection(connection),
            _ => {}
        }
    }

    calls.stop_all().await;
    state.host.remove(connection);
    drop(sender);
    if !writer_ended
        && (fell_behind
            || tokio::time::timeout(FLUSH_DEADLINE, &mut writing)
                .await
                .is_err())
    {
        writing.abort();
    }
    state.core.disconnect(connection);
    state.active.fetch_sub(1, Ordering::SeqCst);
    state.clients_changed.notify_one();
}

fn welcome(state: &State, connection: u64, sender: &Outbox, cut: &Arc<Notify>) {
    let _ = sender.try_send(Frame::Welcome {
        connection,
        release: state.release.clone(),
        protocol: state.protocol.clone(),
    });
    state.core.with_alert_owner(|owner| {
        match frame(owner) {
            Ok(frame) => {
                let _ = sender.try_send(frame);
            }
            Err(cause) => state.host.log(
                Level::Error,
                "service",
                &format!("Could not send the alert owner: {cause}"),
            ),
        }
        state.host.add(connection, sender.clone(), Arc::clone(cut));
    });
    state.clients_changed.notify_one();
}

async fn refuse_version<W: tokio::io::AsyncWrite + Unpin>(
    state: &State,
    writer: &mut W,
    release: &str,
) {
    let (clients, sole) = {
        let mut closing = state
            .closing
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let clients: Vec<ClientSummary> = state
            .core
            .connections()
            .ids()
            .into_iter()
            .filter_map(|id| state.core.connections().info(id))
            .map(|info| ClientSummary {
                kind: info.kind,
                release: info.release,
            })
            .collect();
        let sole = clients.is_empty();
        *closing |= sole;
        (clients, sole)
    };
    let refusal = version_refusal(&state.release, release);
    let _ = write_frame(
        writer,
        &Frame::Refuse {
            reason: RefuseReason::Version,
            message: refusal.english(),
            said: Some(refusal),
            sole,
            clients,
        },
    )
    .await;
    if sole {
        state.shutdown.notify_one();
    }
}

struct Calls {
    running: Arc<Mutex<HashMap<u64, JoinHandle<()>>>>,
    stopped: Vec<JoinHandle<()>>,
    slots: Arc<Semaphore>,
    replies: Arc<Semaphore>,
    budget: protocol::CallBudget,
    cut: Arc<Notify>,
}

impl Calls {
    fn new(cut: Arc<Notify>) -> Self {
        Self {
            running: Arc::default(),
            stopped: Vec::new(),
            slots: Arc::new(Semaphore::new(protocol::MOST_PENDING_CALLS)),
            replies: Arc::new(Semaphore::new(1)),
            budget: protocol::CallBudget::default(),
            cut,
        }
    }

    fn deliver(sender: &Outbox, cut: &Notify, result: Frame) {
        if sender.try_send(result).is_err() {
            cut.notify_one();
        }
    }

    #[expect(
        clippy::disallowed_types,
        reason = "a call's arguments go to the core as the client sent them, by its method's name"
    )]
    fn start(
        &mut self,
        core: &Arc<Core>,
        connection: u64,
        sender: &Outbox,
        id: u64,
        method: String,
        args: Vec<serde_json::Value>,
    ) -> bool {
        let reply = method == kchess_contracts::host::REPLY_METHOD;
        let slot = Arc::clone(&self.slots)
            .try_acquire_owned()
            .or_else(|error| {
                if reply {
                    Arc::clone(&self.replies).try_acquire_owned()
                } else {
                    Err(error)
                }
            });
        let (Ok(slot), Some(charge)) = (slot, self.budget.reserve(&method, &args)) else {
            if reply {
                return false;
            }
            let busy =
                CoreError::new(kchess_contracts::said::TOO_MANY_CALLS_WAIT_FOR_THE_CORE_RETRY);
            Self::deliver(
                sender,
                &self.cut,
                Frame::Result {
                    id,
                    answer: busy.into(),
                },
            );
            return true;
        };
        let cut = Arc::clone(&self.cut);
        let (core, sender, running) = (Arc::clone(core), sender.clone(), Arc::clone(&self.running));
        let call =
            kchess_core::tasks::started(
                async move { core.call_as(connection, &method, args).await },
            );
        let Ok(mut registered) = self.running.lock() else {
            return false;
        };
        let task = tokio::spawn(async move {
            let _resources = (slot, charge);
            let answer = call.await;
            let still_ours = running
                .lock()
                .is_ok_and(|mut running| running.remove(&id).is_some());
            if !still_ours {
                return;
            }
            let frame = Frame::Result {
                id,
                answer: answer.into(),
            };
            Self::deliver(&sender, &cut, frame);
        });
        let earlier = registered.insert(id, task);
        drop(registered);
        if let Some(earlier) = earlier {
            stop(earlier, &mut self.stopped);
        }
        true
    }

    fn cancel(&mut self, id: u64) -> bool {
        let task = self
            .running
            .lock()
            .ok()
            .and_then(|mut running| running.remove(&id));
        let Some(task) = task else {
            return false;
        };
        stop(task, &mut self.stopped);
        true
    }

    async fn stop_all(self) {
        stop_calls(&self.running, self.stopped).await;
    }
}

fn stop(task: JoinHandle<()>, stopped: &mut Vec<JoinHandle<()>>) {
    task.abort();
    stopped.retain(|task| !task.is_finished());
    stopped.push(task);
}

async fn stop_calls(calls: &Mutex<HashMap<u64, JoinHandle<()>>>, stopped: Vec<JoinHandle<()>>) {
    let mut stopping: Vec<JoinHandle<()>> = calls
        .lock()
        .map(|mut running| running.drain().map(|(_, task)| task).collect())
        .unwrap_or_default();
    stopping.extend(stopped);
    for task in &stopping {
        task.abort();
    }
    for task in stopping {
        let _ = task.await;
    }
}

async fn send<W: tokio::io::AsyncWrite + Unpin>(
    writer: &mut W,
    frame: &Frame,
) -> std::io::Result<()> {
    match (write_frame(writer, frame).await, frame) {
        (Err(error), Frame::Result { id, .. })
            if error.kind() == std::io::ErrorKind::InvalidData =>
        {
            let refused = Frame::Result {
                id: *id,
                answer: CoreError::new(kchess_contracts::said::THE_ANSWER_WAS_TOO_LARGE_TO_SEND)
                    .into(),
            };
            write_frame(writer, &refused).await
        }
        (written, _) => written,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn an_answer_too_large_for_a_frame_is_sent_as_an_error() {
        let mut written = Vec::new();
        let large = Frame::Result {
            id: 7,
            answer: Ok(json!("x".repeat(protocol::MAX_FRAME + 1))).into(),
        };
        send(&mut written, &large).await.expect("sent");
        let mut reader = written.as_slice();
        let answer = read_frame(&mut reader)
            .await
            .expect("read")
            .expect("a frame");
        assert_eq!(
            serde_json::to_value(&answer).expect("json"),
            json!({
                "type": "result",
                "id": 7,
                "error": "The answer was too large to send.",
                "said": { "id": "core-the-answer-was-too-large-to-send" }
            })
        );
    }

    #[tokio::test]
    async fn a_failing_accept_waits_between_tries_and_is_logged_once() {
        let logged = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&logged);
        let host = ServiceHost::logging_to(Arc::new(move |_, _, message: &str| {
            kept.lock().unwrap().push(message.to_string());
        }));
        let tries = AtomicUsize::new(0);
        let begun = tokio::time::Instant::now();
        let accept = || async {
            match tries.fetch_add(1, Ordering::SeqCst) {
                0..3 => Err(std::io::Error::other("Too many open files")),
                tried => Ok(tried),
            }
        };
        assert_eq!(accepted(accept, &host).await, 3);
        assert!(begun.elapsed() >= 3 * AFTER_A_FAILED_ACCEPT);
        assert_eq!(
            *logged.lock().unwrap(),
            ["Accept failed: Too many open files"]
        );
    }

    fn progress() -> CoreEvent {
        CoreEvent::VoiceModelProgress(kchess_contracts::voice::Progress {
            phase: kchess_contracts::voice::Phase::Checking,
            received: 0,
            total: None,
        })
    }

    #[tokio::test]
    async fn a_full_result_queue_cuts_off_the_client_without_leaving_a_waiting_sender() {
        let (sender, mut receiver) = outbox(1);
        let cut = Notify::new();
        let result = |id| Frame::Result {
            id,
            answer: Ok(json!(id)).into(),
        };
        Calls::deliver(&sender, &cut, result(1));
        Calls::deliver(&sender, &cut, result(2));
        tokio::time::timeout(Duration::from_secs(1), cut.notified())
            .await
            .unwrap();
        assert_eq!(receiver.try_recv().unwrap().0, result(1));
        assert!(receiver.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_client_that_stops_reading_is_bounded_and_cut_off_without_holding_up_another() {
        let host = ServiceHost::logging_to(Arc::new(|_, _, _| {}));
        let (stalled, mut stalled_queue) = outbox(2);
        let (healthy, mut healthy_queue) = outbox(QUEUED_FRAMES_PER_CLIENT);
        let stalled_cut = Arc::new(Notify::new());
        host.add(1, stalled.clone(), Arc::clone(&stalled_cut));
        host.add(2, healthy.clone(), Arc::new(Notify::new()));

        for _ in 0..10 {
            host.send(1, &stalled, progress());
            host.send(2, &healthy, progress());
        }
        assert_eq!(stalled.frames.capacity(), 0);
        assert!(
            host.clients.lock().expect("clients").contains_key(&1),
            "dropping progress cut it off"
        );

        host.send(1, &stalled, CoreEvent::OngoingChanged(()));
        host.send(2, &healthy, CoreEvent::OngoingChanged(()));

        tokio::time::timeout(Duration::from_secs(1), stalled_cut.notified())
            .await
            .expect("the stalled client is cut off");
        assert!(!host.clients.lock().expect("clients").contains_key(&1));
        assert!(host.clients.lock().expect("clients").contains_key(&2));
        let mut queued = 0;
        while stalled_queue.try_recv().is_ok() {
            queued += 1;
        }
        assert_eq!(queued, 2);
        let mut delivered = 0;
        while healthy_queue.try_recv().is_ok() {
            delivered += 1;
        }
        assert_eq!(delivered, 11);
    }
}
