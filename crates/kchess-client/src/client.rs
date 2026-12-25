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
use tokio::sync::{Notify, mpsc, oneshot};

use crate::discovery;
use crate::protocol::{
    self, CallBudget, Capability, ClientSummary, Frame, MOST_PENDING_CALLS, RefuseReason,
    StartReport, read_frame, write_frame,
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

type Queued = (Frame, Option<protocol::Charge>);

async fn write_frames(
    mut writer: WriteHalf<transport::Stream>,
    mut queue: mpsc::Receiver<Queued>,
    pending: Pending,
    writer_done: oneshot::Sender<()>,
) {
    let _writer_done = writer_done;
    while let Some((frame, _charge)) = queue.recv().await {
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
    let event_bytes = CallBudget::default();
    let result_bytes = CallBudget::default();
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
                if let Some(waiting) = waiting
                    && !waiting.deliver(answer, &result_bytes)
                {
                    break;
                }
            }
            Frame::Event { name, payload } => {
                let Some(charge) = event_bytes.reserve(&name, std::slice::from_ref(&payload))
                else {
                    break;
                };
                if let Some(event) = CoreEvent::from_wire(&name, payload) {
                    let host = matches!(event, CoreEvent::HostRequest(_));
                    if events
                        .charged(ClientEvent::Event(event), Some(charge))
                        .is_err()
                        && host
                    {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    close(&pending);
    let _ = events.send(ClientEvent::Closed);
}

const CONTROL_SLOTS: usize = 4;
const QUEUED_FRAMES: usize = MOST_PENDING_CALLS * 2 + CONTROL_SLOTS;

fn unanswered() -> CoreError {
    CoreError::new(STOPPED).with_kind(kchess_contracts::ErrorKind::Unavailable)
}

type Delivered = (Result<Value, CoreError>, Option<protocol::Charge>);

struct Waiting {
    answer: oneshot::Sender<Delivered>,
    cancel: mpsc::OwnedPermit<Queued>,
}

impl Waiting {
    fn deliver(self, answer: protocol::Answer, bytes: &CallBudget) -> bool {
        let Some(charge) = bytes.reserve_answer(&answer) else {
            let _ = self.answer.send((Err(unanswered()), None));
            return false;
        };
        let _ = self.answer.send((answer.into_result(), Some(charge)));
        true
    }
}

type Pending = Arc<Mutex<Option<HashMap<u64, Waiting>>>>;

fn close(pending: &Pending) {
    let waiting = pending.lock().ok().and_then(|mut pending| pending.take());
    for (_, waiting) in waiting.into_iter().flatten() {
        let _ = waiting.answer.send((Err(unanswered()), None));
    }
}

#[derive(Clone)]
pub struct Client {
    sender: mpsc::Sender<Queued>,
    budget: CallBudget,
    stalled: Arc<Notify>,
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
        let (sender, queue) = mpsc::channel::<Queued>(QUEUED_FRAMES);
        let (writer_done, written) = oneshot::channel::<()>();
        let stalled = Arc::new(Notify::new());
        let stop = Arc::clone(&stalled);
        let writing = write_frames(writer, queue, Arc::clone(&pending), writer_done);
        tokio::spawn(async move {
            tokio::select! {
                () = stop.notified() => {}
                () = writing => {}
            }
        });
        let (events, received) = crate::events::queue(QUEUED_EVENTS);
        let stop = Arc::clone(&stalled);
        let reading = read_frames(reader, written, Arc::clone(&pending), events);
        tokio::spawn(async move {
            reading.await;
            stop.notify_one();
        });
        Ok((
            Client {
                sender,
                stalled,
                budget: CallBudget::default(),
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
        let charge = self.budget.reserve(method, &args);
        let admitted = self.pending.lock().ok().and_then(|mut pending| {
            let pending = pending.as_mut()?;
            let reply = method == kchess_contracts::host::REPLY_METHOD;
            let reserved = if reply { 2 } else { CONTROL_SLOTS };
            if pending.len() >= MOST_PENDING_CALLS + usize::from(reply)
                || self.sender.capacity() < reserved + 2
            {
                return Some(false);
            }
            let Some(charge) = charge else {
                return Some(false);
            };
            let cancel = self.sender.clone().try_reserve_owned().ok()?;
            self.sender
                .try_send((
                    Frame::Call {
                        id,
                        method: method.to_string(),
                        args,
                    },
                    Some(charge),
                ))
                .ok()?;
            pending.insert(id, Waiting { answer, cancel });
            Some(true)
        });
        let overloaded = admitted == Some(false);
        if overloaded && method == kchess_contracts::host::REPLY_METHOD {
            self.disconnect();
        }
        let call = Unanswered {
            id,
            pending: Arc::clone(&self.pending),
            sent: admitted == Some(true),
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
            let (answer, _charge) = answered.await.map_err(|_| CoreError::new(STOPPED))?;
            drop(call);
            answer
        }
    }

    #[doc(hidden)]
    pub fn focus(&self, focused: bool) {
        self.control(Frame::Focus { focused });
    }

    #[doc(hidden)]
    pub fn suspend(&self) {
        self.control(Frame::Suspend);
    }

    pub(crate) fn disconnect(&self) {
        self.stalled.notify_one();
        close(&self.pending);
    }

    fn control(&self, frame: Frame) {
        let Ok(guard) = self.pending.lock() else {
            return;
        };
        if guard.is_some() && self.sender.try_send((frame, None)).is_err() {
            drop(guard);
            self.disconnect();
        }
    }
}

struct Unanswered {
    id: u64,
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
        if let Some(waiting) = waiting {
            waiting.cancel.send((Frame::Cancel { id: self.id }, None));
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
    #[cfg(feature = "test-support")]
    crate::launched::started(profile, child.id());
    std::thread::spawn(move || {
        let line = output.and_then(|output| {
            let mut line = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(output), &mut line)
                .ok()
                .filter(|read| *read > 0)
                .map(|_| line)
        });
        #[cfg(feature = "test-support")]
        crate::launched::reported(child.id());
        let mut reported = Some(reported);
        if let Some(line) = line
            && let Some(reported) = reported.take()
        {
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
        #[cfg(feature = "test-support")]
        crate::launched::ended(child.id());
        if let (Some(reported), Ok(status)) = (reported, ended) {
            let _ = reported.send(Launched::Ended(status));
        }
    });
    Ok(started)
}

#[cfg(test)]
pub(crate) mod tests {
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

    pub(crate) fn stalled_writer(capacity: usize) -> (Client, mpsc::Receiver<Queued>) {
        let (sender, queue) = mpsc::channel(capacity);
        let client = Client {
            sender,
            stalled: Arc::default(),
            budget: CallBudget::default(),
            pending: Arc::new(Mutex::new(Some(HashMap::new()))),
            next: Arc::new(AtomicU64::new(1)),
            connection: 1,
            release: String::new(),
        };
        (client, queue)
    }

    #[tokio::test]
    async fn a_full_control_queue_disconnects_and_settles_each_outstanding_call() {
        let (client, _queue) = stalled_writer(CONTROL_SLOTS + 2);
        let sent = client.call("saveSettings", Vec::new());
        client.focus(true);
        client.suspend();
        for _ in 2..=CONTROL_SLOTS {
            client.focus(false);
        }
        assert!(sent.await.unwrap_err().may_have_been_done());
        assert!(
            !client
                .call("usage", vec![])
                .await
                .unwrap_err()
                .may_have_been_done()
        );
        tokio::time::timeout(Duration::from_secs(1), client.stalled.notified())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn calls_reach_the_core_in_the_order_they_were_made() {
        let (client, mut queue) = stalled_writer(QUEUED_FRAMES);
        let stop = client.call("stopAnalysis", Vec::new());
        let start = client.call("startAnalysis", Vec::new());
        drop(stop);
        let mut sent = Vec::new();
        while let Ok((frame, _)) = queue.try_recv() {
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
        assert!(matches!(
            queue.try_recv().map(|item| item.0),
            Ok(Frame::Cancel { id: 2 })
        ));
    }

    #[tokio::test]
    async fn a_call_cut_off_by_a_lost_connection_may_have_been_done() {
        let (client, _queue) = stalled_writer(QUEUED_FRAMES);
        let pending = Arc::clone(&client.pending);
        let sent = client.call("saveSettings", Vec::new());
        close(&pending);
        let cut_off = sent.await.unwrap_err();
        assert!(cut_off.may_have_been_done());
        let never_sent = client.call("saveSettings", Vec::new()).await.unwrap_err();
        assert!(!never_sent.may_have_been_done());
    }

    #[tokio::test]
    async fn cancelling_calls_cannot_fill_a_stalled_writer_without_limit() {
        let (client, mut queue) = stalled_writer(QUEUED_FRAMES);
        for _ in 0..(MOST_PENDING_CALLS * 5) {
            drop(client.call("usage", Vec::new()));
        }
        assert_eq!(queue.len(), MOST_PENDING_CALLS * 2);
        let error = client.call("usage", Vec::new()).await.unwrap_err();
        assert!(!error.may_have_been_done());
        client.focus(true);
        client.suspend();
        for id in 1..=MOST_PENDING_CALLS as u64 {
            assert!(
                matches!(queue.try_recv().map(|item| item.0), Ok(Frame::Call { id: sent, .. }) if sent == id)
            );
            assert_eq!(queue.try_recv().unwrap().0, Frame::Cancel { id });
        }
        assert_eq!(queue.try_recv().unwrap().0, Frame::Focus { focused: true });
        assert_eq!(queue.try_recv().unwrap().0, Frame::Suspend);
        drop(client.call("usage", Vec::new()));
        assert_eq!(queue.len(), 2);
    }

    #[tokio::test]
    async fn an_unread_failure_keeps_its_byte_charge_until_the_caller_takes_it() {
        let (client, _queue) = stalled_writer(8);
        let call = client.call("usage", Vec::new());
        let waiting = client
            .pending
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .remove(&1)
            .unwrap();
        let bytes = CallBudget::default();
        let error = CoreError::new(STOPPED);
        let available = bytes.available();
        assert!(waiting.deliver(error.clone().into(), &bytes));
        assert!(bytes.available() < available);
        assert_eq!(call.await.unwrap_err(), error);
        assert_eq!(bytes.available(), available);
    }

    #[tokio::test]
    async fn a_host_reply_has_room_when_every_ordinary_call_is_waiting() {
        let (client, mut queue) = stalled_writer(QUEUED_FRAMES);
        let waiting: Vec<_> = (0..MOST_PENDING_CALLS)
            .map(|_| client.call("usage", vec![]))
            .collect();
        let reply = client.call(kchess_contracts::host::REPLY_METHOD, vec![]);
        client.focus(true);
        client.suspend();
        assert_eq!(queue.len(), MOST_PENDING_CALLS + 3);
        for _ in 0..MOST_PENDING_CALLS {
            queue.try_recv().unwrap();
        }
        assert!(
            matches!(queue.try_recv().unwrap().0, Frame::Call { method, .. } if method == kchess_contracts::host::REPLY_METHOD)
        );
        drop((reply, waiting));
    }

    #[tokio::test]
    async fn a_call_beyond_the_pending_limit_is_refused_before_it_is_queued() {
        let (client, mut queue) = stalled_writer(QUEUED_FRAMES);
        let waiting: Vec<_> = (0..MOST_PENDING_CALLS)
            .map(|_| client.call("usage", Vec::new()))
            .collect();
        let refused = client.call("usage", Vec::new()).await;
        assert_eq!(
            refused.unwrap_err(),
            CoreError::new(kchess_contracts::said::TOO_MANY_CALLS_WAIT_FOR_THE_CORE_RETRY)
        );
        let mut queued = 0;
        while let Ok((frame, _)) = queue.try_recv() {
            assert!(matches!(frame, Frame::Call { .. }));
            queued += 1;
        }
        assert_eq!(queued, MOST_PENDING_CALLS);
        drop(waiting);
        let cancels = std::iter::from_fn(|| queue.try_recv().ok()).count();
        assert_eq!(cancels, MOST_PENDING_CALLS);
        drop(client.call("usage", Vec::new()));
        assert!(matches!(
            queue.try_recv().map(|item| item.0),
            Ok(Frame::Call { .. })
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_core_that_ends_without_a_word_is_reported_with_its_exit_status() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().expect("folder");
        let binary = folder.path().join("kchess-service");
        std::fs::write(&binary, "#!/bin/sh\nexit 3\n").expect("a core that ends");
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).expect("runs");
        let profile = tempfile::tempdir().expect("profile");
        let hello = Hello {
            kind: "gpui".into(),
            capabilities: Vec::new(),
        };
        let start = Start {
            binary,
            config: Config::default(),
            runtime: None,
        };
        let Err(ConnectError::Failed(message)) =
            connect_or_start(profile.path(), &hello, &start).await
        else {
            panic!("the core cannot have started");
        };
        assert!(
            message.english().contains("exit status: 3"),
            "{}",
            message.english()
        );
    }
}
