use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_contracts::CoreError;
use kchess_contracts::CoreEvent;

use crate::events::{EventQueue, Events, QUEUED_EVENTS};
use kchess_host::config::Config;
use serde_json::Value;
use tokio::io::{ReadHalf, WriteHalf};
use tokio::sync::{mpsc, oneshot};

use crate::discovery;
use crate::protocol::{
    self, Capability, ClientSummary, Frame, RefuseReason, StartReport, read_frame, write_frame,
};
use crate::transport;

const START_DEADLINE: Duration = Duration::from_secs(30);
const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(5);
const STOPPED: kchess_contracts::said::Said = kchess_contracts::said::THE_KCHESS_CORE_STOPPED;

#[derive(Clone, Debug)]
pub struct Hello {
    pub kind: String,
    pub capabilities: Vec<Capability>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClientEvent {
    Event(CoreEvent),
    Closed,
    Reconnected,
}

impl ClientEvent {
    pub fn core(&self) -> Option<&CoreEvent> {
        match self {
            ClientEvent::Event(event) => Some(event),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConnectError {
    NotRunning,
    Refused {
        reason: RefuseReason,
        message: kchess_contracts::said::Said,
        sole: bool,
        clients: Vec<ClientSummary>,
    },
    Failed(kchess_contracts::said::Said),
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectError::NotRunning => {
                write!(
                    f,
                    "{}",
                    kchess_contracts::said::NO_KCHESS_CORE_RUNS_FOR_THIS_PROFILE
                )
            }
            ConnectError::Refused { message, .. } => write!(f, "{message}"),
            ConnectError::Failed(message) => write!(f, "{message}"),
        }
    }
}

async fn write_frames(
    mut writer: WriteHalf<transport::Stream>,
    mut queue: mpsc::UnboundedReceiver<Frame>,
    pending: Pending,
    writer_done: oneshot::Sender<()>,
) {
    let _writer_done = writer_done;
    while let Some(frame) = queue.recv().await {
        if write_frame(&mut writer, &frame).await.is_err() {
            close(&pending);
            return;
        }
    }
    let _ = tokio::io::AsyncWriteExt::shutdown(&mut writer).await;
}

async fn read_frames(
    mut reader: ReadHalf<transport::Stream>,
    mut written: oneshot::Receiver<()>,
    pending: Pending,
    mut events: EventQueue,
) {
    loop {
        let frame = tokio::select! {
            read = read_frame(&mut reader) => match read {
                Ok(Some(frame)) => frame,
                _ => break,
            },
            _ = &mut written => break,
        };
        match frame {
            Frame::Result { id, answer } => {
                let waiting = pending
                    .lock()
                    .ok()
                    .and_then(|mut p| p.as_mut().and_then(|p| p.remove(&id)));
                if let Some(waiting) = waiting {
                    let _ = waiting.send(answer.into_result());
                }
            }
            Frame::Event { name, payload } => {
                if let Some(event) = CoreEvent::from_wire(&name, payload) {
                    let _ = events.send(ClientEvent::Event(event));
                }
            }
            _ => {}
        }
    }
    close(&pending);
    let _ = events.send(ClientEvent::Closed);
}

pub(crate) const MOST_PENDING_CALLS: usize = 4096;

fn unanswered() -> CoreError {
    CoreError::new(STOPPED).with_kind(kchess_contracts::ErrorKind::Unavailable)
}

type Pending = Arc<Mutex<Option<HashMap<u64, oneshot::Sender<Result<Value, CoreError>>>>>>;

fn close(pending: &Pending) {
    let waiting = pending.lock().ok().and_then(|mut pending| pending.take());
    for (_, waiting) in waiting.into_iter().flatten() {
        let _ = waiting.send(Err(unanswered()));
    }
}

#[derive(Clone)]
pub struct Client {
    sender: mpsc::UnboundedSender<Frame>,
    pending: Pending,
    next: Arc<AtomicU64>,
    connection: u64,
    release: String,
}

impl Client {
    #[doc(hidden)]
    pub async fn connect(profile: &Path, hello: &Hello) -> Result<(Client, Events), ConnectError> {
        tokio::time::timeout(HANDSHAKE_DEADLINE, Self::handshake(profile, hello))
            .await
            .unwrap_or_else(|_| {
                Err(ConnectError::Failed(
                    kchess_contracts::said::THE_KCHESS_CORE_DID_NOT_ANSWER,
                ))
            })
    }

    async fn handshake(profile: &Path, hello: &Hello) -> Result<(Client, Events), ConnectError> {
        let profile = discovery::canonical(profile).map_err(|error| {
            ConnectError::Failed(kchess_contracts::said::the_profile_is_unavailable(
                error.to_string(),
            ))
        })?;
        let Some(info) = discovery::read_info(&profile) else {
            return Err(ConnectError::NotRunning);
        };
        let token = discovery::read_token(&profile).map_err(|_| ConnectError::NotRunning)?;
        let stream = transport::connect(Path::new(&info.socket))
            .await
            .map_err(|_| ConnectError::NotRunning)?;
        Self::over(stream, token, hello).await
    }

    pub(crate) async fn over(
        stream: transport::Stream,
        token: String,
        hello: &Hello,
    ) -> Result<(Client, Events), ConnectError> {
        let (mut reader, mut writer) = tokio::io::split(stream);
        write_frame(
            &mut writer,
            &Frame::Hello {
                token,
                kind: hello.kind.clone(),
                release: protocol::release(),
                protocol: protocol::protocol(),
                capabilities: hello.capabilities.clone(),
            },
        )
        .await
        .map_err(|_| ConnectError::NotRunning)?;
        let (connection, release) = match read_frame(&mut reader).await {
            Ok(Some(Frame::Welcome {
                connection,
                release,
                ..
            })) => (connection, release),
            Ok(Some(Frame::Refuse {
                reason,
                message,
                said,
                sole,
                clients,
            })) => {
                return Err(ConnectError::Refused {
                    reason,
                    message: said.unwrap_or_else(|| kchess_contracts::said::Said::data(message)),
                    sole,
                    clients,
                });
            }
            _ => return Err(ConnectError::NotRunning),
        };

        let pending: Pending = Arc::new(Mutex::new(Some(HashMap::new())));
        let (sender, queue) = mpsc::unbounded_channel::<Frame>();
        let (writer_done, written) = oneshot::channel::<()>();
        tokio::spawn(write_frames(
            writer,
            queue,
            Arc::clone(&pending),
            writer_done,
        ));
        let (events, received) = crate::events::queue(QUEUED_EVENTS);
        tokio::spawn(read_frames(reader, written, Arc::clone(&pending), events));
        Ok((
            Client {
                sender,
                pending,
                next: Arc::new(AtomicU64::new(1)),
                connection,
                release,
            },
            received,
        ))
    }

    #[doc(hidden)]
    pub fn connection(&self) -> u64 {
        self.connection
    }

    #[doc(hidden)]
    pub fn release(&self) -> &str {
        &self.release
    }

    #[doc(hidden)]
    pub fn call(
        &self,
        method: &str,
        args: Vec<Value>,
    ) -> impl std::future::Future<Output = Result<Value, CoreError>> + Send + 'static + use<> {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        let admitted = self.pending.lock().ok().and_then(|mut pending| {
            let pending = pending.as_mut()?;
            if pending.len() >= MOST_PENDING_CALLS {
                return Some(false);
            }
            pending.insert(id, answer);
            Some(true)
        });
        let overloaded = admitted == Some(false);
        let admitted = admitted == Some(true);
        let frame = Frame::Call {
            id,
            method: method.to_string(),
            args,
        };
        let sent = admitted && self.sender.send(frame).is_ok();
        let call = Unanswered {
            id,
            sender: self.sender.clone(),
            pending: Arc::clone(&self.pending),
            sent,
        };
        async move {
            if overloaded {
                return Err(CoreError::new(
                    kchess_contracts::said::TOO_MANY_CALLS_WAIT_FOR_THE_CORE_RETRY,
                ));
            }
            if !call.sent {
                return Err(CoreError::new(STOPPED));
            }
            let answer = answered
                .await
                .unwrap_or_else(|_| Err(CoreError::new(STOPPED)));
            drop(call);
            answer
        }
    }

    #[doc(hidden)]
    pub fn focus(&self, focused: bool) {
        let _ = self.sender.send(Frame::Focus { focused });
    }

    #[doc(hidden)]
    pub fn suspend(&self) {
        let _ = self.sender.send(Frame::Suspend);
    }
}

struct Unanswered {
    id: u64,
    sender: mpsc::UnboundedSender<Frame>,
    pending: Pending,
    sent: bool,
}

impl Drop for Unanswered {
    fn drop(&mut self) {
        let waiting = self
            .pending
            .lock()
            .ok()
            .and_then(|mut pending| pending.as_mut().and_then(|p| p.remove(&self.id)));
        if self.sent && waiting.is_some() {
            let _ = self.sender.send(Frame::Cancel { id: self.id });
        }
    }
}

#[derive(Clone, Debug)]
pub struct Start {
    pub binary: PathBuf,
    pub config: Config,
    pub runtime: Option<PathBuf>,
}

pub async fn connect_or_start(
    profile: &Path,
    hello: &Hello,
    start: &Start,
) -> Result<(Client, Events), ConnectError> {
    connect_or_start_within(profile, hello, start, START_DEADLINE).await
}

pub async fn connect_or_start_within(
    profile: &Path,
    hello: &Hello,
    start: &Start,
    wait: Duration,
) -> Result<(Client, Events), ConnectError> {
    let deadline = tokio::time::Instant::now() + wait;
    let mut closing = match Client::connect(profile, hello).await {
        Err(ConnectError::NotRunning) => false,
        Err(ConnectError::Refused {
            reason: RefuseReason::Version,
            sole: true,
            ..
        }) => true,
        other => return other,
    };
    loop {
        if closing {
            released(profile, deadline).await?;
        }
        let started = launch(profile, start)?;
        let report = match tokio::time::timeout_at(deadline, started).await {
            Ok(report) => report.map_err(|_| ConnectError::Failed(STOPPED_STARTING))?,
            Err(_) => return Err(ConnectError::Failed(late_start(profile))),
        };
        match report {
            Launched::Reported(StartReport::Ready) => {
                return Client::connect(profile, hello).await;
            }
            Launched::Reported(StartReport::AlreadyRunning) => {
                match Client::connect(profile, hello).await {
                    Err(ConnectError::NotRunning)
                    | Err(ConnectError::Refused {
                        reason: RefuseReason::Version,
                        sole: true,
                        ..
                    }) => closing = true,
                    other => return other,
                }
            }
            Launched::Reported(report @ StartReport::Failed { .. }) => {
                return Err(ConnectError::Failed(
                    report.said().unwrap_or(STOPPED_STARTING),
                ));
            }
            Launched::Unreadable(line) => {
                return Err(ConnectError::Failed(
                    kchess_contracts::said::the_kchess_core_did_not_say_whether_it_started(line),
                ));
            }
            Launched::Ended(status) => {
                return Err(ConnectError::Failed(
                    kchess_contracts::said::the_kchess_core_stopped_as_it_started_with(
                        status.to_string(),
                    ),
                ));
            }
        }
    }
}

const NOT_STARTED_IN_TIME: kchess_contracts::said::Said =
    kchess_contracts::said::THE_KCHESS_CORE_DID_NOT_START_IN_TIME;
const STOPPED_STARTING: kchess_contracts::said::Said =
    kchess_contracts::said::THE_KCHESS_CORE_STOPPED_AS_IT_STARTED;
const STILL_RUNNING: kchess_contracts::said::Said =
    kchess_contracts::said::ANOTHER_KCHESS_CORE_STILL_HOLDS_THIS_PROFILE;

fn late_start(profile: &Path) -> kchess_contracts::said::Said {
    let held = std::fs::OpenOptions::new()
        .read(true)
        .open(profile.join(kchess_host::config::PROFILE_LOCK))
        .is_ok_and(|file| {
            matches!(
                file.try_lock_shared(),
                Err(std::fs::TryLockError::WouldBlock)
            )
        });
    if held {
        STILL_RUNNING
    } else {
        NOT_STARTED_IN_TIME
    }
}

async fn released(profile: &Path, deadline: tokio::time::Instant) -> Result<(), ConnectError> {
    let profile = profile.to_path_buf();
    let waited =
        tokio::task::spawn_blocking(move || kchess_host::config::wait_until_profile_free(&profile));
    match tokio::time::timeout_at(deadline, waited).await {
        Ok(Ok(Ok(()))) => Ok(()),
        Ok(Ok(Err(error))) => Err(ConnectError::Failed(
            kchess_contracts::said::the_profiles_lock_could_not_be_read(error.to_string()),
        )),
        Ok(Err(_)) | Err(_) => Err(ConnectError::Failed(STILL_RUNNING)),
    }
}

#[derive(Debug)]
enum Launched {
    Reported(StartReport),
    Unreadable(String),
    Ended(std::process::ExitStatus),
}

fn service_binary(bundled: &Path, runtime: Option<&Path>, sandboxed: bool) -> PathBuf {
    match runtime {
        Some(runtime) if !sandboxed => {
            crate::runtime::install(bundled, runtime).unwrap_or_else(|_| bundled.to_path_buf())
        }
        _ => bundled.to_path_buf(),
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn keep_own_output() {
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    for own in [
        std::io::stdin().as_raw_handle(),
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ] {
        if !own.is_null() {
            // SAFETY: the process's own standard handle, open while it runs.
            unsafe { SetHandleInformation(own, HANDLE_FLAG_INHERIT, 0) };
        }
    }
}

fn launch(profile: &Path, start: &Start) -> Result<oneshot::Receiver<Launched>, ConnectError> {
    let binary = service_binary(
        &start.binary,
        start.runtime.as_deref(),
        kchess_host::app_store(),
    );
    let config = serde_json::to_string(&start.config).map_err(|error| {
        ConnectError::Failed(kchess_contracts::said::Said::data(error.to_string()))
    })?;
    let mut command = std::process::Command::new(binary);
    command
        .arg("serve")
        .arg("--profile")
        .arg(profile)
        .arg("--config")
        .arg(config)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    if let Some(runtime) = &start.runtime {
        command.arg("--runtime").arg(runtime);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
        keep_own_output();
    }
    let mut child = kchess_host::executables::spawn_child(|| command.spawn()).map_err(|error| {
        ConnectError::Failed(kchess_contracts::said::the_kchess_core_could_not_start(
            error.to_string(),
        ))
    })?;
    let (reported, started) = oneshot::channel();
    let output = child.stdout.take();
    std::thread::spawn(move || {
        let line = output.and_then(|output| {
            let mut line = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(output), &mut line)
                .ok()
                .filter(|read| *read > 0)
                .map(|_| line)
        });
        let mut reported = Some(reported);
        if let (Some(line), Some(reported)) = (line, reported.take()) {
            let _ = reported.send(StartReport::read(&line).map_or_else(
                || Launched::Unreadable(line.trim().to_string()),
                Launched::Reported,
            ));
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "on a thread of its own, for the core's life"
        )]
        let ended = child.wait();
        if let (Some(reported), Ok(status)) = (reported, ended) {
            let _ = reported.send(Launched::Ended(status));
        }
    });
    Ok(started)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sandbox_starts_the_service_from_the_bundle() {
        let bundled = Path::new("/Applications/KChess.app/Contents/MacOS/kchess-service");
        let runtime = tempfile::tempdir().expect("runtime");
        assert_eq!(service_binary(bundled, Some(runtime.path()), true), bundled);
    }

    #[test]
    fn the_service_runs_from_its_copy_in_the_runtime_folder_it_is_given() {
        let source = tempfile::tempdir().expect("source");
        let runtime = tempfile::tempdir().expect("runtime");
        let bundled = source.path().join("kchess-service");
        std::fs::write(&bundled, b"the service").expect("bundled");
        let copy = service_binary(&bundled, Some(runtime.path()), false);
        assert_eq!(
            copy,
            runtime
                .path()
                .join(crate::protocol::release())
                .join("kchess-service")
        );
        assert_eq!(service_binary(&bundled, None, false), bundled);
    }

    #[tokio::test]
    async fn calls_reach_the_core_in_the_order_they_were_made() {
        let (sender, mut queue) = mpsc::unbounded_channel();
        let client = Client {
            sender,
            pending: Arc::new(Mutex::new(Some(HashMap::new()))),
            next: Arc::new(AtomicU64::new(1)),
            connection: 1,
            release: String::new(),
        };
        let stop = client.call("stopAnalysis", Vec::new());
        let start = client.call("startAnalysis", Vec::new());
        drop(stop);
        let mut sent = Vec::new();
        while let Ok(frame) = queue.try_recv() {
            sent.push(match frame {
                Frame::Call { id, method, .. } => format!("call {id} {method}"),
                Frame::Cancel { id } => format!("cancel {id}"),
                _ => "other".to_string(),
            });
        }
        assert_eq!(
            sent,
            ["call 1 stopAnalysis", "call 2 startAnalysis", "cancel 1"]
        );
        drop(start);
        assert!(matches!(queue.try_recv(), Ok(Frame::Cancel { id: 2 })));
    }

    #[tokio::test]
    async fn a_call_cut_off_by_a_lost_connection_may_have_been_done() {
        let (sender, _queue) = mpsc::unbounded_channel();
        let pending: Pending = Arc::new(Mutex::new(Some(HashMap::new())));
        let client = Client {
            sender,
            pending: Arc::clone(&pending),
            next: Arc::new(AtomicU64::new(1)),
            connection: 1,
            release: String::new(),
        };
        let sent = client.call("saveSettings", Vec::new());
        close(&pending);
        let cut_off = sent.await.unwrap_err();
        assert!(cut_off.may_have_been_done());
        let never_sent = client.call("saveSettings", Vec::new()).await.unwrap_err();
        assert!(!never_sent.may_have_been_done());
    }

    #[tokio::test]
    async fn a_call_beyond_the_pending_limit_is_refused_before_it_is_queued() {
        let (sender, mut queue) = mpsc::unbounded_channel();
        let client = Client {
            sender,
            pending: Arc::new(Mutex::new(Some(HashMap::new()))),
            next: Arc::new(AtomicU64::new(1)),
            connection: 1,
            release: String::new(),
        };
        let waiting: Vec<_> = (0..MOST_PENDING_CALLS)
            .map(|_| client.call("usage", Vec::new()))
            .collect();
        let refused = client.call("usage", Vec::new()).await;
        assert_eq!(
            refused.unwrap_err(),
            CoreError::new(kchess_contracts::said::TOO_MANY_CALLS_WAIT_FOR_THE_CORE_RETRY)
        );
        let mut queued = 0;
        while let Ok(frame) = queue.try_recv() {
            assert!(matches!(frame, Frame::Call { .. }));
            queued += 1;
        }
        assert_eq!(queued, MOST_PENDING_CALLS);
        drop(waiting);
        let cancels = std::iter::from_fn(|| queue.try_recv().ok()).count();
        assert_eq!(cancels, MOST_PENDING_CALLS);
        drop(client.call("usage", Vec::new()));
        assert!(matches!(queue.try_recv(), Ok(Frame::Call { .. })));
    }
}
