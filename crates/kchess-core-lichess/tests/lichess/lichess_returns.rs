use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_contracts::types::UsageKind;
use kchess_core_base::connectivity::Connectivity;
use kchess_core_base::net::{Answer, Http, NetError, Transport, answer};
use kchess_core_lichess::lichess::client::LichessClient;
use kchess_core_lichess::lichess::policy::Policy;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::fixtures::Recording;

const UNREACHABLE: u16 = 0;
const HANGING: u16 = 1;

struct Lichess {
    status: AtomicU16,
    asked: Mutex<Vec<(u64, String)>>,
    began: Instant,
}

impl Lichess {
    fn answering(status: u16) -> Arc<Lichess> {
        Arc::new(Lichess {
            status: AtomicU16::new(status),
            asked: Mutex::default(),
            began: Instant::now(),
        })
    }

    fn becomes(&self, status: u16) {
        self.status.store(status, Ordering::SeqCst);
    }

    fn asked_at(&self) -> Vec<u64> {
        let asked = self.asked.lock().unwrap();
        asked.iter().map(|(at, _)| *at).collect()
    }
}

impl Transport for Lichess {
    fn execute(&self, request: reqwest::Request) -> Answer {
        let asked = format!("{} {}", request.method(), request.url().path());
        self.asked
            .lock()
            .unwrap()
            .push((self.began.elapsed().as_secs(), asked));
        let status = self.status.load(Ordering::SeqCst);
        Box::pin(async move {
            if status == HANGING {
                return std::future::pending().await;
            }
            if status == UNREACHABLE {
                return Err(NetError::Transport {
                    timeout: false,
                    message: "no route to host".into(),
                });
            }
            answer(
                request.url().clone(),
                status,
                &[],
                futures_util::stream::empty(),
            )
        })
    }
}

fn client(lichess: &Arc<Lichess>, host: &Arc<Recording>) -> LichessClient {
    let transport: Arc<dyn Transport> = Arc::clone(lichess) as Arc<dyn Transport>;
    let http = Http::build(kchess_host::http::client(), None, None, Some(transport)).unwrap();
    let policy = Policy::new(host.clone(), host.clone(), http, CancellationToken::new());
    LichessClient::with_base("https://lichess.test", policy)
}

fn waiting(client: &LichessClient) -> tokio::task::JoinHandle<()> {
    let client = client.clone();
    tokio::spawn(async move { client.until_it_answers().await.unwrap() })
}

async fn read(client: &LichessClient) {
    let nobody = client.anonymous(UsageKind::Other);
    client
        .get("/api/tv/channels", &nobody)
        .read_text(None)
        .await
        .ok();
}

#[tokio::test(start_paused = true)]
async fn a_silent_lichess_is_asked_ever_less_often_until_it_answers() {
    let lichess = Lichess::answering(UNREACHABLE);
    let host = Arc::new(Recording::default());
    let answers = waiting(&client(&lichess, &host));
    tokio::time::sleep(Duration::from_secs(600)).await;
    let asked = lichess.asked_at();
    assert_eq!(asked[..6], [2, 6, 14, 30, 60, 90]);
    assert_eq!(asked.len(), 22, "ten minutes: {asked:?}");
    assert!(!answers.is_finished());
    lichess.becomes(200);
    tokio::time::timeout(Duration::from_secs(31), answers)
        .await
        .unwrap()
        .unwrap();
    assert!(
        host.usage_events().is_empty(),
        "asking is not counted as a player's request"
    );
    assert_eq!(lichess.asked.lock().unwrap()[0].1, "HEAD /robots.txt");
}

#[tokio::test(start_paused = true)]
async fn any_answer_ends_the_wait_without_asking() {
    let lichess = Lichess::answering(200);
    let client = client(&lichess, &Arc::new(Recording::default()));
    let answers = waiting(&client);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(
        !answers.is_finished(),
        "an earlier answer is not an answer again"
    );
    read(&client).await;
    answers.await.unwrap();
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(lichess.asked_at().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_lichess_that_is_down_or_busy_has_not_answered() {
    for status in [500, 502, 503, 429] {
        let lichess = Lichess::answering(status);
        let client = client(&lichess, &Arc::new(Recording::default()));
        let answers = waiting(&client);
        tokio::time::sleep(Duration::from_secs(1)).await;
        read(&client).await;
        tokio::time::sleep(Duration::from_secs(120)).await;
        assert!(!answers.is_finished(), "{status}");
        lichess.becomes(404);
        tokio::time::timeout(Duration::from_secs(61), answers)
            .await
            .unwrap()
            .unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_is_asked_once_nobody_waits() {
    let lichess = Lichess::answering(UNREACHABLE);
    let client = client(&lichess, &Arc::new(Recording::default()));
    let answers = waiting(&client);
    tokio::time::sleep(Duration::from_secs(20)).await;
    answers.abort();
    let asked = lichess.asked_at().len();
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(lichess.asked_at().len(), asked);
    lichess.becomes(200);
    read(&client).await;
    assert_eq!(lichess.asked_at().len(), asked + 1, "its place is free");
}

#[tokio::test(start_paused = true)]
async fn a_network_that_returns_is_asked_over_soon() {
    static ROUTE: AtomicBool = AtomicBool::new(true);
    let connectivity = Connectivity::looking_with(|| ROUTE.load(Ordering::SeqCst));
    let lichess = Lichess::answering(UNREACHABLE);
    let host = Arc::new(Recording::default());
    *host.connectivity.lock().unwrap() = Some(Arc::clone(&connectivity));
    ROUTE.store(false, Ordering::SeqCst);
    connectivity.watch(host.clone());
    connectivity.unreached();
    let answers = waiting(&client(&lichess, &host));
    tokio::time::sleep(Duration::from_secs(605)).await;
    assert!(!connectivity.state().online);
    lichess.becomes(200);
    ROUTE.store(true, Ordering::SeqCst);
    tokio::time::timeout(Duration::from_secs(8), answers)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_request_does_not_wait_for_an_unanswered_question() {
    let lichess = Lichess::answering(HANGING);
    let client = client(&lichess, &Arc::new(Recording::default()));
    let answers = waiting(&client);
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(lichess.asked_at(), [2]);
    lichess.becomes(200);
    let asked = Instant::now();
    read(&client).await;
    assert_eq!(asked.elapsed(), Duration::ZERO);
    answers.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_hangs_is_asked_again_until_it_answers() {
    let lichess = Lichess::answering(HANGING);
    let answers = waiting(&client(&lichess, &Arc::new(Recording::default())));
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(lichess.asked_at()[..5], [2, 16, 34, 60, 100]);
    lichess.becomes(200);
    tokio::time::timeout(Duration::from_secs(41), answers)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_lichess_that_stays_down_is_asked_so_often_and_no_more() {
    let lichess = Lichess::answering(503);
    let client = client(&lichess, &Arc::new(Recording::default()));
    let answers = waiting(&client);
    tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
    assert_eq!(lichess.asked_at().len(), 60);
    assert!(!answers.is_finished());
    lichess.becomes(200);
    read(&client).await;
    answers.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_question_told_to_slow_down_waits_as_long_as_it_is_told() {
    let lichess = Lichess::answering(429);
    let _answers = waiting(&client(&lichess, &Arc::new(Recording::default())));
    tokio::time::sleep(Duration::from_secs(200)).await;
    assert_eq!(lichess.asked_at(), [2, 66, 134]);
}
