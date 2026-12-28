use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};

pub use crate::Request;

pub type Answering = Pin<Box<dyn Future<Output = ()> + Send>>;

pub type Answer = Arc<dyn Fn(Request, TcpStream) -> Answering + Send + Sync>;

pub const REQUEST_WAIT: Duration = Duration::from_secs(30);

const ARRIVES_WITHIN: Duration = Duration::from_millis(20);

pub enum Reply {
    Json(u16, String),
    Text(u16, &'static str, String),
    WithHeaders(u16, Vec<(&'static str, String)>, String),
    Bytes(u16, Vec<(&'static str, String)>, Vec<u8>),
    Stream(mpsc::UnboundedReceiver<String>),
    StreamText(u16, &'static str, mpsc::UnboundedReceiver<String>),
    Gated(watch::Receiver<bool>, Box<Reply>),
    Script(Vec<Step>),
    Hang,
}

pub enum Step {
    Send(Vec<u8>),
    SkipAhead(Duration),
    Stall,
    Close,
}

type Handler = Box<dyn FnMut(&Request) -> Reply + Send>;

pub struct Fixture {
    pub base: String,
    seen: Arc<watch::Sender<Vec<Request>>>,
}

impl Fixture {
    pub fn requests(&self) -> Vec<Request> {
        self.seen.borrow().clone()
    }

    pub async fn wait_for(
        &self,
        what: &str,
        mut done: impl FnMut(&[Request]) -> bool,
    ) -> Vec<Request> {
        let mut seen = self.seen.subscribe();
        match tokio::time::timeout(REQUEST_WAIT, seen.wait_for(|requests| done(requests))).await {
            Ok(Ok(requests)) => requests.clone(),
            _ => {
                let paths: Vec<String> = self.requests().iter().map(|r| r.target.clone()).collect();
                panic!("timed out after {REQUEST_WAIT:?} waiting for {what}; requested: {paths:?}")
            }
        }
    }

    pub async fn requested(&self, path: &str, count: usize) -> Vec<Request> {
        let to = |requests: &[Request]| -> Vec<Request> {
            requests
                .iter()
                .filter(|seen| seen.path() == path)
                .cloned()
                .collect()
        };
        let what = format!("{count} request(s) to {path}");
        to(&self
            .wait_for(&what, |requests| to(requests).len() >= count)
            .await)
    }

    pub fn to(&self, path: &str) -> Vec<Request> {
        self.requests()
            .into_iter()
            .filter(|seen| seen.path() == path)
            .collect()
    }
}

pub async fn serve<F>(handler: F) -> Fixture
where
    F: FnMut(&Request) -> Reply + Send + 'static,
{
    serve_boxed(Box::new(handler)).await
}

#[allow(
    clippy::expect_used,
    reason = "a fixture that cannot listen fails the test that asked for it"
)]
async fn serve_boxed(handler: Handler) -> Fixture {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind fixture");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let seen = Arc::new(watch::Sender::new(Vec::new()));
    let handler: Arc<Mutex<Handler>> = Arc::new(Mutex::new(handler));
    let seen_for_task = Arc::clone(&seen);
    let answer: Answer = Arc::new(move |request, socket| {
        let (handler, seen) = (Arc::clone(&handler), Arc::clone(&seen_for_task));
        Box::pin(async move {
            let _ = handle(socket, request, handler, seen).await;
        })
    });
    tokio::spawn(accept(listener, answer));
    Fixture { base, seen }
}

async fn handle(
    mut socket: TcpStream,
    request: Request,
    handler: Arc<Mutex<Handler>>,
    seen: Arc<watch::Sender<Vec<Request>>>,
) -> std::io::Result<()> {
    let mut reply = {
        let mut handler = handler.lock().unwrap_or_else(PoisonError::into_inner);
        let reply = (handler)(&request);
        seen.send_modify(|requests| requests.push(request.clone()));
        reply
    };
    loop {
        match reply {
            Reply::Gated(mut gate, inner) => {
                while !*gate.borrow() {
                    if gate.changed().await.is_err() {
                        break;
                    }
                }
                reply = *inner;
            }
            Reply::Json(status, body) => {
                return write_sized(
                    &mut socket,
                    status,
                    &[("Content-Type", "application/json".into())],
                    body.as_bytes(),
                )
                .await;
            }
            Reply::Text(status, content_type, body) => {
                return write_sized(
                    &mut socket,
                    status,
                    &[("Content-Type", content_type.into())],
                    body.as_bytes(),
                )
                .await;
            }
            Reply::WithHeaders(status, extra, body) => {
                return write_sized(&mut socket, status, &extra, body.as_bytes()).await;
            }
            Reply::Bytes(status, extra, body) => {
                return write_sized(&mut socket, status, &extra, &body).await;
            }
            Reply::Stream(chunks) => {
                reply = Reply::StreamText(200, "application/x-ndjson", chunks);
            }
            Reply::StreamText(status, content_type, mut chunks) => {
                let head = crate::chunked_head(status, content_type);
                socket.write_all(head.as_bytes()).await?;
                while let Some(piece) = chunks.recv().await {
                    let frame = crate::chunk(&piece);
                    if socket.write_all(frame.as_bytes()).await.is_err() {
                        return Ok(());
                    }
                }
                socket.write_all(crate::chunk("").as_bytes()).await?;
                answered(&mut socket).await;
                return Ok(());
            }
            Reply::Script(steps) => return play(socket, steps).await,
            Reply::Hang => return play(socket, vec![Step::Stall]).await,
        }
    }
}

pub fn trickled(body: &[u8], pieces: usize, gap: Duration) -> Reply {
    let head = crate::sized_head(200, &[], body.len());
    let mut steps = vec![Step::Send(head.into_bytes())];
    let start = |piece: usize| piece * body.len() / pieces;
    for piece in 0..pieces {
        steps.push(Step::SkipAhead(gap));
        steps.push(Step::Send(body[start(piece)..start(piece + 1)].to_vec()));
    }
    Reply::Script(steps)
}

async fn play(mut socket: TcpStream, steps: Vec<Step>) -> std::io::Result<()> {
    for step in steps {
        match step {
            Step::Send(bytes) => socket.write_all(&bytes).await?,
            Step::SkipAhead(gap) => {
                let mut rest = [0u8; 1];
                let hung_up = socket.read(&mut rest);
                if tokio::time::timeout(ARRIVES_WITHIN, hung_up).await.is_ok() {
                    return Ok(());
                }
                tokio::time::pause();
                tokio::time::advance(gap).await;
                tokio::time::resume();
            }
            Step::Stall => std::future::pending::<()>().await,
            Step::Close => {
                socket.shutdown().await?;
                return Ok(());
            }
        }
    }
    answered(&mut socket).await;
    Ok(())
}

async fn write_sized(
    socket: &mut TcpStream,
    status: u16,
    extra: &[(&str, String)],
    body: &[u8],
) -> std::io::Result<()> {
    let extra: Vec<(&str, &str)> = extra
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let head = crate::sized_head(status, &extra, body.len());
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(body).await?;
    answered(socket).await;
    Ok(())
}

pub async fn answered(socket: &mut TcpStream) {
    let mut rest = [0u8; 1024];
    let _ = tokio::time::timeout(crate::HANG_UP_WAIT, async {
        while matches!(socket.read(&mut rest).await, Ok(read) if read > 0) {}
    })
    .await;
}

pub async fn accept(listener: TcpListener, answer: Answer) {
    while let Ok((mut socket, _)) = listener.accept().await {
        let answer = Arc::clone(&answer);
        let _ = socket.set_nodelay(true);
        tokio::spawn(async move {
            if let Ok(Some(request)) = read_request(&mut socket).await {
                answer(request, socket).await;
            }
        });
    }
}

pub async fn read_request(socket: &mut TcpStream) -> std::io::Result<Option<Request>> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    let head_end = loop {
        if let Some(at) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break at;
        }
        let read = socket.read(&mut chunk).await?;
        if read == 0 {
            return Ok(None);
        }
        buffer.extend_from_slice(&chunk[..read]);
    };
    let Some(mut request) = Request::from_head(&String::from_utf8_lossy(&buffer[..head_end]))
    else {
        return Ok(None);
    };
    let mut body = buffer[head_end + 4..].to_vec();
    if request
        .header("transfer-encoding")
        .is_some_and(|coding| coding.eq_ignore_ascii_case("chunked"))
    {
        request.body = read_chunked(socket, body).await?;
        return Ok(Some(request));
    }
    let length = request.content_length();
    while body.len() < length {
        let read = socket.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(length);
    request.body = String::from_utf8_lossy(&body).into_owned();
    Ok(Some(request))
}

async fn read_chunked(socket: &mut TcpStream, mut pending: Vec<u8>) -> std::io::Result<String> {
    let mut body = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        if let Some(line_end) = pending.windows(2).position(|window| window == b"\r\n") {
            let size =
                usize::from_str_radix(String::from_utf8_lossy(&pending[..line_end]).trim(), 16)
                    .unwrap_or(0);
            if size == 0 {
                return Ok(String::from_utf8_lossy(&body).into_owned());
            }
            let end = line_end + 2 + size + 2;
            if pending.len() >= end {
                body.extend_from_slice(&pending[line_end + 2..line_end + 2 + size]);
                pending.drain(..end);
                continue;
            }
        }
        let read = socket.read(&mut chunk).await?;
        if read == 0 {
            return Ok(String::from_utf8_lossy(&body).into_owned());
        }
        pending.extend_from_slice(&chunk[..read]);
    }
}
