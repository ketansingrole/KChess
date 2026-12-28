use reqwest::ResponseBuilderExt as _;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

pub type Answer = Pin<Box<dyn Future<Output = Result<reqwest::Response, NetError>> + Send>>;

pub trait Transport: Send + Sync + 'static {
    fn execute(&self, request: reqwest::Request) -> Answer;
}

#[derive(Debug)]
pub enum NetError {
    Http(reqwest::Error),
    Transport { timeout: bool, message: String },
}

impl NetError {
    pub fn is_timeout(&self) -> bool {
        match self {
            NetError::Http(cause) => cause.is_timeout(),
            NetError::Transport { timeout, .. } => *timeout,
        }
    }

    pub(crate) fn is_request(&self) -> bool {
        match self {
            NetError::Http(cause) => cause.is_request(),
            NetError::Transport { timeout, .. } => !timeout,
        }
    }

    pub fn never_answered(&self) -> bool {
        self.is_request() && (!self.is_timeout() || self.connection_died())
    }

    fn connection_died(&self) -> bool {
        let NetError::Http(cause) = self else {
            return false;
        };
        let mut source = std::error::Error::source(cause);
        while let Some(inner) = source {
            if inner
                .downcast_ref::<hyper::Error>()
                .is_some_and(hyper::Error::is_timeout)
            {
                return true;
            }
            source = inner.source();
        }
        false
    }

    pub fn without_url(self) -> NetError {
        match self {
            NetError::Http(cause) => NetError::Http(cause.without_url()),
            other => other,
        }
    }

    pub fn without_query(mut self) -> NetError {
        if let NetError::Http(cause) = &mut self
            && let Some(url) = cause.url_mut()
        {
            url.set_query(None);
        }
        self
    }
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetError::Http(cause) => cause.fmt(f),
            NetError::Transport { message, .. } => f.write_str(message),
        }
    }
}

impl std::error::Error for NetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            NetError::Http(cause) => Some(cause),
            NetError::Transport { .. } => None,
        }
    }
}

impl From<reqwest::Error> for NetError {
    fn from(cause: reqwest::Error) -> NetError {
        NetError::Http(cause)
    }
}

#[derive(Clone, Default)]
pub struct Route {
    pub transport: Option<Arc<dyn Transport>>,
    pub connectivity: Option<Arc<crate::connectivity::Connectivity>>,
}

impl From<&dyn crate::host::Host> for Route {
    fn from(host: &dyn crate::host::Host) -> Route {
        Route {
            transport: host.transport(),
            connectivity: host.connectivity(),
        }
    }
}

impl From<Option<Arc<dyn Transport>>> for Route {
    fn from(transport: Option<Arc<dyn Transport>>) -> Route {
        Route {
            transport,
            connectivity: None,
        }
    }
}

struct Renewed {
    make: fn() -> reqwest::ClientBuilder,
    held: std::sync::Mutex<(u64, reqwest::Client)>,
}

#[derive(Clone)]
pub struct Http {
    client: reqwest::Client,
    renewed: Option<Arc<Renewed>>,
    transport: Option<Arc<dyn Transport>>,
    connectivity: Option<Arc<crate::connectivity::Connectivity>>,
    timeout: Option<Duration>,
    silence: Option<Duration>,
}

impl fmt::Debug for Http {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Http")
            .field("transport", &self.transport.is_some())
            .field("timeout", &self.timeout)
            .field("silence", &self.silence)
            .finish()
    }
}

impl From<reqwest::Client> for Http {
    fn from(client: reqwest::Client) -> Http {
        Http::direct(client)
    }
}

impl Http {
    pub fn build(
        mut builder: reqwest::ClientBuilder,
        timeout: Option<Duration>,
        silence: Option<Duration>,
        route: impl Into<Route>,
    ) -> reqwest::Result<Http> {
        let Route {
            transport,
            connectivity,
        } = route.into();
        if let Some(timeout) = timeout {
            builder = builder.timeout(timeout);
        }
        if let Some(silence) = silence {
            builder = builder.read_timeout(silence);
        }
        Ok(Http {
            client: builder.build()?,
            renewed: None,
            transport,
            connectivity,
            timeout,
            silence,
        })
    }

    pub fn on_a_new_connection_after_a_move(
        make: fn() -> reqwest::ClientBuilder,
        route: impl Into<Route>,
    ) -> reqwest::Result<Http> {
        let mut http = Http::build(make(), None, None, route)?;
        let moves = http.connectivity.as_ref().map_or(0, |known| known.moves());
        http.renewed = Some(Arc::new(Renewed {
            make,
            held: std::sync::Mutex::new((moves, http.client.clone())),
        }));
        Ok(http)
    }

    fn newest_client(&self) -> reqwest::Client {
        let (Some(renewed), Some(connectivity)) = (&self.renewed, &self.connectivity) else {
            return self.client.clone();
        };
        connectivity.glance();
        let mut held = crate::tasks::lock(&renewed.held);
        let moves = connectivity.moves();
        if held.0 != moves
            && let Ok(client) = (renewed.make)().build()
        {
            *held = (moves, client);
        }
        held.1.clone()
    }

    pub fn direct(client: reqwest::Client) -> Http {
        Http {
            client,
            renewed: None,
            transport: None,
            connectivity: None,
            timeout: None,
            silence: None,
        }
    }

    pub fn request(&self, method: reqwest::Method, url: impl reqwest::IntoUrl) -> Builder {
        Builder {
            http: self.clone(),
            inner: self.client.request(method, url),
        }
    }

    pub fn get(&self, url: impl reqwest::IntoUrl) -> Builder {
        self.request(reqwest::Method::GET, url)
    }

    pub fn post(&self, url: impl reqwest::IntoUrl) -> Builder {
        self.request(reqwest::Method::POST, url)
    }

    pub fn head(&self, url: impl reqwest::IntoUrl) -> Builder {
        self.request(reqwest::Method::HEAD, url)
    }

    pub fn execute(&self, request: reqwest::Request) -> Answer {
        let answer = self.sent(request);
        let Some(connectivity) = self.connectivity.clone() else {
            return answer;
        };
        Box::pin(async move {
            let answer = answer.await;
            match &answer {
                Ok(_) => connectivity.answered(),
                Err(cause) if cause.is_request() && !cause.is_timeout() => {
                    connectivity.unreached();
                }
                Err(_) => {}
            }
            answer
        })
    }

    fn sent(&self, request: reqwest::Request) -> Answer {
        match &self.transport {
            None => {
                let sent = self.newest_client().execute(request);
                Box::pin(async move { sent.await.map_err(NetError::Http) })
            }
            Some(transport) => {
                let deadline = request.timeout().copied().or(self.timeout);
                let silence = self.silence;
                let answer = transport.execute(request);
                Box::pin(async move {
                    let answer = match deadline {
                        None => answer.await,
                        Some(deadline) => tokio::time::timeout(deadline, answer)
                            .await
                            .unwrap_or_else(|_| Err(timed_out())),
                    }?;
                    match silence {
                        None => Ok(answer),
                        Some(silence) => quiet_ends(answer, silence),
                    }
                })
            }
        }
    }
}

fn timed_out() -> NetError {
    NetError::Transport {
        timeout: true,
        message: "operation timed out".into(),
    }
}

fn quiet_ends(
    response: reqwest::Response,
    silence: Duration,
) -> Result<reqwest::Response, NetError> {
    use futures_util::StreamExt as _;
    let url = response.url().clone();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.bytes_stream();
    let chunks = futures_util::stream::unfold(Some(body), move |body| async move {
        let mut body = body?;
        match tokio::time::timeout(silence, body.next()).await {
            Err(_) => Some((
                Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "the server sent nothing",
                )),
                None,
            )),
            Ok(None) => None,
            Ok(Some(Err(cause))) => Some((Err(std::io::Error::other(cause)), None)),
            Ok(Some(Ok(chunk))) => Some((Ok(chunk), Some(body))),
        }
    });
    let mut rebuilt = http::Response::builder().status(status).url(url);
    if let Some(kept) = rebuilt.headers_mut() {
        *kept = headers;
    }
    built(rebuilt, chunks)
}

#[must_use]
pub struct Builder {
    http: Http,
    inner: reqwest::RequestBuilder,
}

impl Builder {
    fn with(self, change: impl FnOnce(reqwest::RequestBuilder) -> reqwest::RequestBuilder) -> Self {
        Builder {
            http: self.http,
            inner: change(self.inner),
        }
    }

    pub fn header<K, V>(self, key: K, value: V) -> Self
    where
        reqwest::header::HeaderName: TryFrom<K>,
        <reqwest::header::HeaderName as TryFrom<K>>::Error: Into<http::Error>,
        reqwest::header::HeaderValue: TryFrom<V>,
        <reqwest::header::HeaderValue as TryFrom<V>>::Error: Into<http::Error>,
    {
        self.with(|inner| inner.header(key, value))
    }

    pub fn bearer_auth<T: fmt::Display>(self, token: T) -> Self {
        self.with(|inner| inner.bearer_auth(token))
    }

    pub fn body<T: Into<reqwest::Body>>(self, body: T) -> Self {
        self.with(|inner| inner.body(body))
    }

    pub fn form<T: serde::Serialize + ?Sized>(self, form: &T) -> Self {
        self.with(|inner| inner.form(form))
    }

    pub fn json<T: serde::Serialize + ?Sized>(self, json: &T) -> Self {
        self.with(|inner| inner.json(json))
    }

    pub fn timeout(self, timeout: Duration) -> Self {
        self.with(|inner| inner.timeout(timeout))
    }

    pub fn build(self) -> reqwest::Result<reqwest::Request> {
        self.inner.build()
    }

    pub async fn send(self) -> Result<reqwest::Response, NetError> {
        let request = self.inner.build()?;
        self.http.execute(request).await
    }
}

pub fn answer(
    url: reqwest::Url,
    status: u16,
    headers: &[(&str, &str)],
    chunks: impl futures_util::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send + 'static,
) -> Result<reqwest::Response, NetError> {
    let mut response = http::Response::builder().status(status).url(url);
    for (name, value) in headers {
        response = response.header(*name, *value);
    }
    built(response, chunks)
}

fn built(
    response: http::response::Builder,
    chunks: impl futures_util::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send + 'static,
) -> Result<reqwest::Response, NetError> {
    let response = response
        .body(reqwest::Body::wrap_stream(chunks))
        .map_err(|cause| NetError::Transport {
            timeout: false,
            message: format!("a malformed answer: {cause}"),
        })?;
    Ok(reqwest::Response::from(response))
}

pub async fn read_bounded(
    response: &mut reqwest::Response,
    limit: usize,
) -> Result<Option<Vec<u8>>, NetError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > limit {
            return Ok(None);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Some(body))
}

pub fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    let seconds: f64 = headers
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()?;
    (seconds.is_finite() && seconds >= 0.0)
        .then(|| Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_core_sends_only_through_its_hosts_transport() {
        let found = crate::source_scan::lines_matching(&["net.rs"], |line| {
            line.replace("reqwest::ClientBuilder", "")
                .contains("reqwest::Client")
                || line.contains("Http::direct(")
                || line.contains("Http::from(")
        });
        assert!(found.is_empty(), "a client of its own: {found:#?}");
    }

    #[test]
    fn the_core_reads_a_body_only_within_a_limit() {
        let found = crate::source_scan::lines_matching(&["net.rs"], |line| {
            [
                ".text().await",
                ".bytes().await",
                ".json().await",
                ".json::<",
            ]
            .iter()
            .any(|read| line.contains(read))
        });
        assert!(found.is_empty(), "a body read without a limit: {found:#?}");
    }

    #[test]
    fn the_core_reads_retry_after_only_through_retry_after() {
        let found = crate::source_scan::lines_matching(&["net.rs"], |line| {
            let header = line
                .match_indices("RETRY_AFTER")
                .any(|(at, _)| !line[..at].ends_with('_'));
            header || line.to_ascii_lowercase().contains("\"retry-after\"")
        });
        assert!(found.is_empty(), "Retry-After read by hand: {found:#?}");
    }

    #[tokio::test]
    async fn a_body_is_read_up_to_its_limit() {
        let answered = |text: &'static str| {
            let chunks = futures_util::stream::iter(
                text.as_bytes()
                    .chunks(3)
                    .map(|chunk| Ok(bytes::Bytes::copy_from_slice(chunk)))
                    .collect::<Vec<_>>(),
            );
            let url = reqwest::Url::parse("http://127.0.0.1/body").expect("a url");
            answer(url, 200, &[], chunks).expect("an answer")
        };
        let mut response = answered("twelve bytes");
        assert_eq!(
            read_bounded(&mut response, 12).await.expect("read"),
            Some(b"twelve bytes".to_vec())
        );
        let mut response = answered("thirteen byte");
        assert_eq!(read_bounded(&mut response, 12).await.expect("read"), None);
    }

    #[tokio::test]
    async fn a_connection_its_ping_found_dead_never_answered() {
        let silent =
            kchess_testkit::loopback::serve(|_| kchess_testkit::loopback::Reply::Hang).await;
        let client = kchess_host::http::client()
            .no_proxy()
            .http2_prior_knowledge()
            .http2_keep_alive_interval(Duration::from_millis(100))
            .http2_keep_alive_timeout(Duration::from_millis(100))
            .build()
            .unwrap();
        let cause = NetError::from(
            client
                .get(format!("{}/api/account", silent.base))
                .send()
                .await
                .expect_err("nothing answers"),
        );
        assert!(cause.is_timeout());
        assert!(cause.never_answered());
    }

    #[tokio::test]
    async fn a_request_out_of_its_own_time_was_not_lost() {
        let silent =
            kchess_testkit::loopback::serve(|_| kchess_testkit::loopback::Reply::Hang).await;
        let client = kchess_host::http::client()
            .no_proxy()
            .timeout(Duration::from_millis(200))
            .build()
            .unwrap();
        let cause = NetError::from(
            client
                .get(format!("{}/api/account", silent.base))
                .send()
                .await
                .expect_err("nothing answers"),
        );
        assert!(cause.is_timeout());
        assert!(!cause.never_answered());
    }

    #[tokio::test]
    async fn after_a_move_requests_open_a_new_connection_and_a_healthy_stream_goes_on() {
        use crate::connectivity::{Connectivity, Surroundings};
        use std::sync::atomic::{AtomicU8, Ordering};
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        static ADDRESS: AtomicU8 = AtomicU8::new(1);
        let connectivity = Connectivity::looking_at(Surroundings {
            addresses: || {
                let last = ADDRESS.load(Ordering::SeqCst);
                [Some(std::net::IpAddr::from([10, 0, 0, last])), None]
            },
            still_ours: |_| false,
            ..Surroundings::unmoving(|| true)
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let opened = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (go_on, _) = tokio::sync::broadcast::channel::<()>(1);
        let (counted, told) = (Arc::clone(&opened), go_on.clone());
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                counted.fetch_add(1, Ordering::SeqCst);
                let mut told = told.subscribe();
                tokio::spawn(async move {
                    let mut asked = [0; 4096];
                    while let Ok(read) = socket.read(&mut asked).await {
                        if read == 0 {
                            return;
                        }
                        let head = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n";
                        socket.write_all(head.as_bytes()).await.unwrap();
                        if asked.starts_with(b"GET /stream") {
                            socket.write_all(b"a").await.unwrap();
                            told.recv().await.unwrap();
                            socket.write_all(b"b").await.unwrap();
                        } else {
                            socket.write_all(b"ok").await.unwrap();
                        }
                    }
                });
            }
        });
        let http = Http::on_a_new_connection_after_a_move(
            || kchess_host::http::client().no_proxy(),
            Route {
                transport: None,
                connectivity: Some(connectivity),
            },
        )
        .unwrap();
        let ask = || async {
            let mut answer = http.get(format!("{base}/once")).send().await.unwrap();
            read_bounded(&mut answer, 9).await.unwrap().unwrap()
        };
        ask().await;
        ask().await;
        assert_eq!(opened.load(Ordering::SeqCst), 1, "kept while nothing moves");
        let mut stream = http.get(format!("{base}/stream")).send().await.unwrap();
        assert_eq!(stream.chunk().await.unwrap().unwrap(), "a");
        for network in 2..4 {
            ADDRESS.store(network, Ordering::SeqCst);
            ask().await;
            ask().await;
            assert_eq!(opened.load(Ordering::SeqCst), usize::from(network));
        }
        go_on.send(()).unwrap();
        assert_eq!(stream.chunk().await.unwrap().unwrap(), "b");
    }
}
