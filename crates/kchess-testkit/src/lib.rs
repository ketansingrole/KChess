#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]

use kchess_hack as _;

pub mod build;
pub mod loopback;
pub mod migrations;
pub mod random;
pub mod rules_corpus;

use std::io::Write;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::Value;

pub const HANG_UP_WAIT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Request {
    pub fn from_head(head: &str) -> Option<Request> {
        let mut lines = head.lines();
        let mut parts = lines.next()?.split_whitespace();
        let method = parts.next()?.to_string();
        let target = parts.next()?.to_string();
        let headers = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
            .collect();
        Some(Request {
            method,
            target,
            headers,
            body: String::new(),
        })
    }

    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or_default()
    }

    pub fn query_string(&self) -> &str {
        self.target.split_once('?').map_or("", |(_, query)| query)
    }

    pub fn query(&self, name: &str) -> Option<String> {
        self.query_string().split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (key == name).then(|| value.to_string())
        })
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn content_length(&self) -> usize {
        self.header("content-length")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0)
    }
}

pub(crate) fn status_text(status: u16) -> &'static str {
    match status {
        200 => "OK",
        206 => "Partial Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

pub fn sized_head(status: u16, headers: &[(&str, &str)], length: usize) -> String {
    let mut head = format!("HTTP/1.1 {status} {}\r\n", status_text(status));
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(&format!(
        "Content-Length: {length}\r\nConnection: close\r\n\r\n"
    ));
    head
}

pub fn chunked_head(status: u16, content_type: &str) -> String {
    format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
        status_text(status)
    )
}

pub fn chunk(text: &str) -> String {
    format!("{:x}\r\n{text}\r\n", text.len())
}

pub fn respond(
    out: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    out.write_all(sized_head(status, &[("Content-Type", content_type)], body.len()).as_bytes())?;
    out.write_all(body)?;
    answered(out)
}

pub fn json(out: &mut TcpStream, status: u16, body: &Value) -> std::io::Result<()> {
    respond(out, status, "application/json", body.to_string().as_bytes())
}

pub fn ndjson(out: &mut TcpStream, lines: &[Value]) -> std::io::Result<()> {
    let body: String = lines.iter().map(|line| format!("{line}\n")).collect();
    respond(out, 200, "application/x-ndjson", body.as_bytes())
}

pub fn answered(out: &mut TcpStream) -> std::io::Result<()> {
    out.flush()?;
    out.set_read_timeout(Some(HANG_UP_WAIT))?;
    std::io::copy(out, &mut std::io::sink()).map(|_| ())
}

pub fn ndjson_stream(
    out: &mut TcpStream,
    first: Vec<Value>,
    keep_alive: Duration,
    open: impl Fn() -> bool,
    mut next: impl FnMut(usize) -> Option<Value>,
) -> std::io::Result<()> {
    out.write_all(chunked_head(200, "application/x-ndjson").as_bytes())?;
    let mut sent = 0;
    for line in first {
        out.write_all(chunk(&format!("{line}\n")).as_bytes())?;
        sent += 1;
    }
    out.flush()?;
    let mut quiet = Instant::now();
    out.set_read_timeout(Some(Duration::from_millis(1)))?;
    while open() {
        match out.peek(&mut [0u8; 1]) {
            Ok(0) => return Ok(()),
            Err(error)
                if !matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                return Ok(());
            }
            _ => {}
        }
        if let Some(line) = next(sent) {
            out.write_all(chunk(&format!("{line}\n")).as_bytes())?;
            out.flush()?;
            sent += 1;
            quiet = Instant::now();
        } else if quiet.elapsed() >= keep_alive {
            out.write_all(chunk("\n").as_bytes())?;
            out.flush()?;
            quiet = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    out.write_all(chunk("").as_bytes())?;
    answered(out)
}

pub(crate) type Handler = dyn Fn(Request, &mut TcpStream) -> std::io::Result<()> + Send + Sync;

pub struct Server {
    base: String,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    accept: Option<JoinHandle<()>>,
}

impl Server {
    pub fn start(
        handler: impl Fn(Request, &mut TcpStream) -> std::io::Result<()> + Send + Sync + 'static,
    ) -> std::io::Result<Server> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let base = format!("http://{}", listener.local_addr()?);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()?;
        let handler: Arc<Handler> = Arc::new(handler);
        let answer: loopback::Answer = Arc::new(move |request, socket| {
            let handler = Arc::clone(&handler);
            if let Ok(socket) = socket.into_std() {
                std::thread::spawn(move || {
                    let _ = serve(request, socket, &*handler);
                });
            }
            Box::pin(async {})
        });
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let accept = std::thread::spawn(move || {
            runtime.block_on(async move {
                let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
                    return;
                };
                tokio::select! {
                    _ = stopped => {}
                    () = loopback::accept(listener, answer) => {}
                }
            });
        });
        Ok(Server {
            base,
            stop: Some(stop),
            accept: Some(accept),
        })
    }

    pub fn base(&self) -> &str {
        &self.base
    }
}

fn serve(request: Request, socket: TcpStream, handler: &Handler) -> std::io::Result<()> {
    socket.set_nonblocking(false)?;
    let mut out = socket;
    let answer = handler(request, &mut out);
    let _ = out.shutdown(Shutdown::Write);
    answer
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

#[cfg(test)]
mod tests;
