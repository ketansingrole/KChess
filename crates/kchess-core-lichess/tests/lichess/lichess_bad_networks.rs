use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_contracts::types::UsageKind;
use kchess_core_lichess::lichess::client::LichessClient;
use kchess_core_lichess::lichess::policy::Policy;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::fixtures::{Recording, http_client};

#[derive(Clone, Copy)]
struct Link {
    one_way: Duration,
    down_bytes_per_second: Option<u64>,
    up_bytes_per_second: Option<u64>,
}

const CLEAN: Link = Link {
    one_way: Duration::from_millis(5),
    down_bytes_per_second: None,
    up_bytes_per_second: None,
};

const THREE_G: Link = Link {
    one_way: Duration::from_millis(150),
    down_bytes_per_second: Some(50_000),
    up_bytes_per_second: Some(16_000),
};

struct Connection {
    dead: AtomicBool,
    reset: CancellationToken,
}

#[derive(Default)]
struct Wire {
    connections: Mutex<Vec<Arc<Connection>>>,
    down: AtomicBool,
}

impl Wire {
    fn reset_all(&self) {
        for connection in self.connections.lock().unwrap().drain(..) {
            connection.reset.cancel();
        }
    }

    fn drop_existing_silently(&self) {
        for connection in self.connections.lock().unwrap().iter() {
            connection.dead.store(true, Ordering::SeqCst);
        }
    }
}

async fn proxy(upstream: SocketAddr, link: Link) -> (String, Arc<Wire>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let wire = Arc::new(Wire::default());
    let accepting = Arc::clone(&wire);
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let connection = Arc::new(Connection {
                dead: AtomicBool::new(accepting.down.load(Ordering::SeqCst)),
                reset: CancellationToken::new(),
            });
            accepting
                .connections
                .lock()
                .unwrap()
                .push(Arc::clone(&connection));
            tokio::spawn(carry(client, upstream, link, connection));
        }
    });
    (origin, wire)
}

async fn carry(client: TcpStream, upstream: SocketAddr, link: Link, connection: Arc<Connection>) {
    let Ok(server) = TcpStream::connect(upstream).await else {
        return;
    };
    for socket in [&client, &server] {
        socket.set_nodelay(true).ok();
        socket.set_zero_linger().ok();
    }
    let (client_read, client_write) = client.into_split();
    let (server_read, server_write) = server.into_split();
    let up = tokio::spawn(pipe(
        client_read,
        server_write,
        link.one_way,
        link.up_bytes_per_second,
        Arc::clone(&connection),
    ));
    let down = tokio::spawn(pipe(
        server_read,
        client_write,
        link.one_way,
        link.down_bytes_per_second,
        Arc::clone(&connection),
    ));
    connection.reset.cancelled().await;
    up.abort();
    down.abort();
}

async fn pipe(
    mut from: tokio::net::tcp::OwnedReadHalf,
    mut to: tokio::net::tcp::OwnedWriteHalf,
    delay: Duration,
    bytes_per_second: Option<u64>,
    connection: Arc<Connection>,
) {
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
    let reading = Arc::clone(&connection);
    let reader = tokio::spawn(async move {
        let mut buffer = vec![0u8; 16 * 1024];
        loop {
            match from.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    if reading.dead.load(Ordering::SeqCst) {
                        continue;
                    }
                    let _ = sender.send((Instant::now() + delay, buffer[..read].to_vec()));
                }
            }
        }
        from
    });
    let mut free_at = Instant::now();
    while let Some((due, bytes)) = receiver.recv().await {
        tokio::time::sleep_until(due.max(free_at)).await;
        if connection.dead.load(Ordering::SeqCst) {
            continue;
        }
        for piece in bytes.chunks(1460) {
            if let Some(rate) = bytes_per_second {
                free_at = free_at.max(Instant::now())
                    + Duration::from_secs_f64(piece.len() as f64 / rate as f64);
                tokio::time::sleep_until(free_at).await;
            }
            if connection.dead.load(Ordering::SeqCst) || to.write_all(piece).await.is_err() {
                break;
            }
        }
    }
    if connection.dead.load(Ordering::SeqCst) {
        std::future::pending::<()>().await;
    }
    let _ = to.shutdown().await;
    let _ = reader.await;
}

const GIVEN_UP_AFTER: Duration = Duration::from_secs(90);

static RECEIVED: AtomicUsize = AtomicUsize::new(0);

async fn lichess() -> SocketAddr {
    RECEIVED.store(0, Ordering::SeqCst);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(answer_each(socket));
        }
    });
    address
}

async fn answer_each(mut socket: TcpStream) {
    let mut pending = Vec::new();
    let mut buffer = vec![0u8; 8192];
    loop {
        let head_end = loop {
            if let Some(at) = pending.windows(4).position(|w| w == b"\r\n\r\n") {
                break at + 4;
            }
            match socket.read(&mut buffer).await {
                Ok(0) | Err(_) => return,
                Ok(read) => pending.extend_from_slice(&buffer[..read]),
            }
        };
        RECEIVED.fetch_add(1, Ordering::SeqCst);
        let head = String::from_utf8_lossy(&pending[..head_end]).to_string();
        pending.drain(..head_end);
        let target = head.split_whitespace().nth(1).unwrap_or("/").to_string();
        if target.starts_with("/api/stream/event") {
            let start = "HTTP/1.1 200 OK\r\ncontent-type: application/x-ndjson\r\ntransfer-encoding: chunked\r\n\r\n";
            if socket.write_all(start.as_bytes()).await.is_err() {
                return;
            }
            loop {
                tokio::time::sleep(Duration::from_secs(6)).await;
                if socket.write_all(b"1\r\n\n\r\n").await.is_err() {
                    return;
                }
            }
        }
        let size = target
            .split("kb=")
            .nth(1)
            .and_then(|kb| kb.parse::<usize>().ok())
            .map_or(1_500, |kb| kb * 1024);
        let body = format!(
            "{{\"username\":\"alice\",\"padding\":\"{}\"}}",
            "x".repeat(size.saturating_sub(40))
        );
        let reply = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        if socket.write_all(reply.as_bytes()).await.is_err() {
            return;
        }
    }
}

async fn lichess_over_http2() -> SocketAddr {
    RECEIVED.store(0, Ordering::SeqCst);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let Ok(mut connection) = h2::server::handshake(socket).await else {
                    return;
                };
                while let Some(Ok((request, respond))) = connection.accept().await {
                    tokio::spawn(answer_over_http2(request, respond));
                }
            });
        }
    });
    address
}

async fn answer_over_http2(
    request: http::Request<h2::RecvStream>,
    mut respond: h2::server::SendResponse<bytes::Bytes>,
) {
    RECEIVED.fetch_add(1, Ordering::SeqCst);
    let target = request.uri().to_string();
    let head = |kind: &str| {
        http::Response::builder()
            .status(200)
            .header("content-type", kind)
            .body(())
            .unwrap()
    };
    if target.contains("/api/stream/event") {
        let Ok(mut stream) = respond.send_response(head("application/x-ndjson"), false) else {
            return;
        };
        loop {
            tokio::time::sleep(Duration::from_secs(6)).await;
            if stream
                .send_data(bytes::Bytes::from_static(b"\n"), false)
                .is_err()
            {
                return;
            }
        }
    }
    let size = target
        .split("kb=")
        .nth(1)
        .and_then(|kb| kb.parse::<usize>().ok())
        .map_or(1_500, |kb| kb * 1024);
    let body = format!(
        "{{\"username\":\"alice\",\"padding\":\"{}\"}}",
        "x".repeat(size.saturating_sub(40))
    );
    if let Ok(mut stream) = respond.send_response(head("application/json"), false) {
        let _ = stream.send_data(body.into(), true);
    }
}

fn app_client(origin: &str) -> LichessClient {
    let host = Arc::new(Recording::default());
    let policy = Policy::new(host.clone(), host, http_client(), CancellationToken::new());
    LichessClient::with_base(origin, policy)
}

fn app_client_over_http2(origin: &str) -> LichessClient {
    let host = Arc::new(Recording::default());
    let http = kchess_core_lichess::lichess::client::http_client_builder()
        .no_proxy()
        .http2_prior_knowledge()
        .build()
        .unwrap();
    let policy = Policy::new(host.clone(), host, http, CancellationToken::new());
    LichessClient::with_base(origin, policy)
}

#[derive(Clone, Debug)]
struct Outcome {
    started: Duration,
    took: Duration,
    ok: bool,
}

async fn read_account(client: &LichessClient, path: &str) -> bool {
    let auth = client.anonymous(UsageKind::Other);
    client.get(path, &auth).read_json::<Value>().await.is_ok()
}

async fn poll(
    client: Arc<LichessClient>,
    every: Duration,
    run: Duration,
    script: impl std::future::Future<Output = ()> + Send + 'static,
) -> Vec<Outcome> {
    let begun = Instant::now();
    let impairing = tokio::spawn(script);
    let outcomes = Arc::new(Mutex::new(Vec::new()));
    let mut asks = Vec::new();
    while begun.elapsed() < run {
        let client = Arc::clone(&client);
        let outcomes = Arc::clone(&outcomes);
        asks.push(tokio::spawn(async move {
            let started = begun.elapsed();
            let ok = tokio::time::timeout(GIVEN_UP_AFTER, read_account(&client, "/api/account"))
                .await
                .unwrap_or(false);
            outcomes.lock().unwrap().push(Outcome {
                started,
                took: begun.elapsed() - started,
                ok,
            });
        }));
        tokio::time::sleep(every).await;
    }
    for ask in asks {
        let _ = ask.await;
    }
    impairing.abort();
    let mut outcomes = outcomes.lock().unwrap().clone();
    outcomes.sort_by_key(|outcome| outcome.started);
    outcomes
}

struct Measured {
    failed: usize,
    frozen: Duration,
}

fn report(scenario: &str, outcomes: &[Outcome]) -> Measured {
    let mut took: Vec<Duration> = outcomes.iter().filter(|o| o.ok).map(|o| o.took).collect();
    took.sort();
    let at = |q: f64| {
        took.get(((took.len() as f64 - 1.0) * q) as usize)
            .copied()
            .unwrap_or_default()
    };
    let failed = outcomes.iter().filter(|o| !o.ok).count();
    let mut answered: Vec<Duration> = outcomes
        .iter()
        .filter(|o| o.ok)
        .map(|o| o.started + o.took)
        .collect();
    answered.sort();
    let frozen = answered
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .max()
        .unwrap_or_default();
    eprintln!(
        "{scenario:<28} asked {:>3}  reached Lichess {:>3}  failed {failed:>3}  p50 {:>6.2}s  p95 {:>6.2}s  longest without an answer {:>6.2}s",
        outcomes.len(),
        RECEIVED.load(Ordering::SeqCst),
        at(0.5).as_secs_f64(),
        at(0.95).as_secs_f64(),
        frozen.as_secs_f64(),
    );
    Measured { failed, frozen }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a benchmark in real time"]
async fn bad_networks_3g_polling() {
    let (origin, _wire) = proxy(lichess().await, THREE_G).await;
    let client = Arc::new(app_client(&origin));
    let outcomes = poll(
        client,
        Duration::from_millis(500),
        Duration::from_secs(20),
        async {},
    )
    .await;
    assert_eq!(report("3g: polling", &outcomes).failed, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a benchmark in real time"]
async fn bad_networks_3g_large_answers() {
    let (origin, _wire) = proxy(lichess().await, THREE_G).await;
    let client = app_client(&origin);
    for kb in [256, 1024, 1536, 2048] {
        let begun = Instant::now();
        let ok = read_account(&client, &format!("/api/big?kb={kb}")).await;
        assert!(ok, "a {kb} KB answer was not read on 3G");
        eprintln!(
            "3g: one {kb:>4} KB answer          read    in {:>6.2}s",
            begun.elapsed().as_secs_f64()
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a benchmark in real time"]
async fn bad_networks_hotel_flapping() {
    let (origin, wire) = proxy(lichess().await, THREE_G).await;
    let client = Arc::new(app_client(&origin));
    let outcomes = poll(
        client,
        Duration::from_millis(250),
        Duration::from_secs(30),
        async move {
            loop {
                tokio::time::sleep(Duration::from_millis(2_500)).await;
                wire.reset_all();
            }
        },
    )
    .await;
    assert_eq!(report("hotel: 3g, resets every 2.5 s", &outcomes).failed, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a benchmark in real time"]
async fn bad_networks_hotel_roaming() {
    let (origin, wire) = proxy(lichess().await, CLEAN).await;
    let client = Arc::new(app_client(&origin));
    let outcomes = poll(
        client,
        Duration::from_millis(500),
        Duration::from_secs(60),
        async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            wire.down.store(true, Ordering::SeqCst);
            wire.drop_existing_silently();
            tokio::time::sleep(Duration::from_secs(5)).await;
            wire.down.store(false, Ordering::SeqCst);
        },
    )
    .await;
    let measured = report("hotel: roam, 5 s outage", &outcomes);
    assert!(measured.failed <= 1, "{} failed", measured.failed);
    assert!(
        measured.frozen < Duration::from_secs(35),
        "{:?}",
        measured.frozen
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a benchmark in real time"]
async fn bad_networks_stalled_event_stream() {
    let (origin, wire) = proxy(lichess().await, CLEAN).await;
    let client = app_client(&origin);
    let auth = client.anonymous(UsageKind::Other);
    let begun = Instant::now();
    let dropping = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(10)).await;
        wire.drop_existing_silently();
    });
    let ended = client
        .get("/api/stream/event", &auth)
        .lane(kchess_core_lichess::lichess::client::Lane::Live)
        .kept_alive(kchess_core_lichess::lichess::stream::EVENTS_KEEP_ALIVE)
        .lines(|| {}, |_| Ok(()))
        .await;
    dropping.abort();
    let noticed = begun.elapsed() - Duration::from_secs(10);
    eprintln!(
        "stream: dead after 10 s          noticed after {:>6.2}s ({})",
        noticed.as_secs_f64(),
        ended.err().map(|e| e.message).unwrap_or_default()
    );
    assert!(noticed < Duration::from_secs(25), "{noticed:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a benchmark in real time"]
async fn bad_networks_http2_hotel_roaming() {
    let (origin, wire) = proxy(lichess_over_http2().await, CLEAN).await;
    let client = Arc::new(app_client_over_http2(&origin));
    let outcomes = poll(
        client,
        Duration::from_millis(500),
        Duration::from_secs(60),
        async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            wire.down.store(true, Ordering::SeqCst);
            wire.drop_existing_silently();
            tokio::time::sleep(Duration::from_secs(5)).await;
            wire.down.store(false, Ordering::SeqCst);
        },
    )
    .await;
    let measured = report("http/2 hotel: roam, 5 s", &outcomes);
    assert_eq!(measured.failed, 0);
    assert!(
        measured.frozen < Duration::from_secs(25),
        "{:?}",
        measured.frozen
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a benchmark in real time"]
async fn bad_networks_http2_3g_polling() {
    let (origin, _wire) = proxy(lichess_over_http2().await, THREE_G).await;
    let client = Arc::new(app_client_over_http2(&origin));
    let outcomes = poll(
        client,
        Duration::from_millis(500),
        Duration::from_secs(20),
        async {},
    )
    .await;
    assert_eq!(report("http/2 3g: polling", &outcomes).failed, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a benchmark in real time"]
async fn bad_networks_http2_stalled_event_stream() {
    let (origin, wire) = proxy(lichess_over_http2().await, CLEAN).await;
    let client = app_client_over_http2(&origin);
    let auth = client.anonymous(UsageKind::Other);
    let begun = Instant::now();
    let dropping = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(10)).await;
        wire.drop_existing_silently();
    });
    let ended = client
        .get("/api/stream/event", &auth)
        .lane(kchess_core_lichess::lichess::client::Lane::Live)
        .kept_alive(kchess_core_lichess::lichess::stream::EVENTS_KEEP_ALIVE)
        .lines(|| {}, |_| Ok(()))
        .await;
    dropping.abort();
    let noticed = begun.elapsed() - Duration::from_secs(10);
    let again = Instant::now();
    let reconnected = read_account(&client, "/api/account").await;
    let next_read = again.elapsed();
    eprintln!(
        "http/2 stream: dead after 10 s   noticed after {:>6.2}s ({}), next read {} after {:>6.2}s",
        noticed.as_secs_f64(),
        ended.err().map(|e| e.message).unwrap_or_default(),
        if reconnected { "answered" } else { "FAILED" },
        next_read.as_secs_f64()
    );
    assert!(noticed < Duration::from_secs(25), "{noticed:?}");
    assert!(
        reconnected && next_read < Duration::from_secs(5),
        "{next_read:?}"
    );
}
