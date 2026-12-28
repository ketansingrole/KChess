use crate::fixtures;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fixtures::{MemoryStore, MemoryTokens, Recording, capabilities_for};
use kchess_contracts::error::Result as CoreResult;
use kchess_core_base::host::Host;
use kchess_core_base::net::{Answer, Http, Transport, answer};
use kchess_core_lichess::lichess::accounts::{Lichess, LichessStore};
use kchess_core_lichess::lichess::client::{LichessClient, TokenSource, http_client_builder};
use kchess_core_lichess::lichess::policy::Policy;
use kchess_core_lichess::lichess::{teams, tournaments, watch};
use tokio::sync::watch as signal;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

const ROUND_TRIP: Duration = Duration::from_millis(100);
const A_GAME_EVERY: Duration = Duration::from_millis(50);
const DOWNLOADS_LICHESS_ALLOWS_AT_ONCE: usize = 2;
const COUNTED_AFTER_ITS_CONNECTION_BROKE: Duration = Duration::from_secs(59);
const EXPORTED: &str = "/api/games/user/Someone";

struct Counted {
    at_once: Arc<AtomicUsize>,
    lichess_saw_it_end: AtomicBool,
}

impl Drop for Counted {
    fn drop(&mut self) {
        let at_once = Arc::clone(&self.at_once);
        if self.lichess_saw_it_end.load(Ordering::SeqCst) {
            at_once.fetch_sub(1, Ordering::SeqCst);
        } else {
            tokio::spawn(async move {
                tokio::time::sleep(COUNTED_AFTER_ITS_CONNECTION_BROKE).await;
                at_once.fetch_sub(1, Ordering::SeqCst);
            });
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Export {
    Runs,
    Ends,
    Breaks,
}

struct LichessLimitingDownloads {
    at_once: Arc<AtomicUsize>,
    most_at_once: AtomicUsize,
    refused: AtomicUsize,
    asked: Mutex<Vec<String>>,
    export: signal::Sender<Export>,
}

impl LichessLimitingDownloads {
    fn new() -> Arc<LichessLimitingDownloads> {
        Arc::new(LichessLimitingDownloads {
            at_once: Arc::default(),
            most_at_once: AtomicUsize::new(0),
            refused: AtomicUsize::new(0),
            asked: Mutex::default(),
            export: signal::Sender::new(Export::Runs),
        })
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    async fn until_asked(&self, requests: usize) {
        while self.asked().len() < requests {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }

    fn never_refused(&self) {
        assert_eq!(self.refused.load(Ordering::SeqCst), 0, "{:?}", self.asked());
        assert!(self.most_at_once.load(Ordering::SeqCst) <= DOWNLOADS_LICHESS_ALLOWS_AT_ONCE);
    }
}

struct Wire(Arc<LichessLimitingDownloads>);

impl Transport for Wire {
    fn execute(&self, request: reqwest::Request) -> Answer {
        let lichess = Arc::clone(&self.0);
        let url = request.url().clone();
        lichess.asked.lock().unwrap().push(url.path().to_string());
        Box::pin(async move {
            if lichess.at_once.load(Ordering::SeqCst) >= DOWNLOADS_LICHESS_ALLOWS_AT_ONCE {
                lichess.refused.fetch_add(1, Ordering::SeqCst);
                return answer(url, 429, &[], futures_util::stream::empty());
            }
            let now = lichess.at_once.fetch_add(1, Ordering::SeqCst) + 1;
            lichess.most_at_once.fetch_max(now, Ordering::SeqCst);
            let counted = Counted {
                at_once: Arc::clone(&lichess.at_once),
                lichess_saw_it_end: AtomicBool::new(true),
            };
            tokio::time::sleep(ROUND_TRIP).await;
            let export = lichess.export.subscribe();
            let runs_on = url.path() == EXPORTED;
            let sending = Some((counted, export));
            let body = futures_util::stream::unfold(sending, move |sending| async move {
                let (counted, export) = sending?;
                if !runs_on {
                    return Some((Ok("\n".into()), None));
                }
                tokio::time::sleep(A_GAME_EVERY).await;
                let told = *export.borrow();
                match told {
                    Export::Runs => Some((Ok("\n".into()), Some((counted, export)))),
                    Export::Ends => None,
                    Export::Breaks => {
                        counted.lichess_saw_it_end.store(false, Ordering::SeqCst);
                        Some((Err(std::io::Error::other("connection reset by peer")), None))
                    }
                }
            });
            answer(url, 200, &[], body)
        })
    }
}

fn lichess_over(transport: &Arc<LichessLimitingDownloads>) -> Arc<Lichess> {
    let host = Arc::new(Recording::default());
    let http = Http::build(
        http_client_builder(),
        None,
        None,
        Some(Arc::new(Wire(Arc::clone(transport))) as Arc<dyn Transport>),
    )
    .unwrap();
    let policy = Policy::new(
        Arc::clone(&host) as Arc<dyn Host>,
        Arc::clone(&host) as Arc<dyn kchess_core_store::usage::Meter>,
        http,
        CancellationToken::new(),
    );
    Arc::new(Lichess::new(
        LichessClient::with_base("http://lichess.test", policy),
        capabilities_for(&host),
        MemoryStore::with_accounts(&[("Alice", true)]) as Arc<dyn LichessStore>,
        MemoryTokens::with(&[("Alice", "Alice-token")]) as Arc<dyn TokenSource>,
        host as Arc<dyn Host>,
    ))
}

fn export(lichess: &Arc<Lichess>) -> tokio::task::JoinHandle<CoreResult<()>> {
    let lichess = Arc::clone(lichess);
    tokio::spawn(async move {
        lichess
            .export_pgn("Someone", &[], &CancellationToken::new(), &mut |_| Ok(()))
            .await
    })
}

async fn every_small_list(lichess: &Lichess) -> CoreResult<()> {
    tokio::try_join!(
        async { lichess.recent_games("Bob", false).await.map(drop) },
        async { lichess.bookmarked_games("Alice").await.map(drop) },
        async { watch::tv_channel_games(lichess, "blitz").await.map(drop) },
        async { watch::official_broadcasts(lichess).await.map(drop) },
        async { watch::my_broadcast_rounds(lichess, "Alice").await.map(drop) },
        async {
            tournaments::played_tournaments(lichess, "Bob")
                .await
                .map(drop)
        },
        async {
            tournaments::created_tournaments(lichess, "Bob")
                .await
                .map(drop)
        },
        async {
            tournaments::tournament_results(lichess, "AbCd1234", 100)
                .await
                .map(drop)
        },
    )
    .map(drop)
}

#[tokio::test(start_paused = true)]
async fn small_lists_run_one_at_a_time_beside_an_export() {
    let transport = LichessLimitingDownloads::new();
    let lichess = lichess_over(&transport);
    let exporting = export(&lichess);
    transport.until_asked(1).await;
    let began = Instant::now();
    every_small_list(&lichess).await.unwrap();
    let took = began.elapsed();
    assert!(took >= ROUND_TRIP * 8, "one at a time: {took:?}");
    assert!(took < ROUND_TRIP * 10, "without the export: {took:?}");
    assert!(!exporting.is_finished());
    assert_eq!(transport.asked().len(), 9);
    transport.never_refused();
    transport.export.send_replace(Export::Ends);
    exporting.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn long_lists_and_exports_still_take_turns() {
    let transport = LichessLimitingDownloads::new();
    let lichess = lichess_over(&transport);
    let first = export(&lichess);
    transport.until_asked(1).await;
    let second = export(&lichess);
    let long = {
        let lichess = Arc::clone(&lichess);
        tokio::spawn(async move {
            teams::team_members(&lichess, "club", "").await?;
            tournaments::tournament_results(&lichess, "AbCd1234", 101).await?;
            lichess.recent_games("Bob", true).await.map(drop)
        })
    };
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(transport.asked(), [EXPORTED]);
    transport.export.send_replace(Export::Ends);
    first.await.unwrap().unwrap();
    second.await.unwrap().unwrap();
    long.await.unwrap().unwrap();
    assert_eq!(
        transport.asked(),
        [
            EXPORTED,
            EXPORTED,
            "/api/team/club/users",
            "/api/tournament/AbCd1234/results",
            "/api/games/user/Bob"
        ]
    );
    assert_eq!(transport.most_at_once.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn a_small_list_waits_while_lichess_may_still_count_a_broken_export() {
    let transport = LichessLimitingDownloads::new();
    let lichess = lichess_over(&transport);
    let broken = export(&lichess);
    transport.until_asked(1).await;
    transport.export.send_replace(Export::Breaks);
    broken.await.unwrap().unwrap_err();
    let broke = Instant::now();
    transport.export.send_replace(Export::Runs);
    let again = export(&lichess);
    transport.until_asked(2).await;
    lichess.recent_games("Bob", false).await.unwrap();
    assert!(broke.elapsed() >= COUNTED_AFTER_ITS_CONNECTION_BROKE);
    assert!(broke.elapsed() < Duration::from_secs(62));
    assert!(!again.is_finished());
    assert_eq!(transport.asked().len(), 3);
    transport.never_refused();
}

#[tokio::test(start_paused = true)]
async fn a_429_to_a_small_list_holds_the_next_one_while_the_export_goes_on() {
    let transport = LichessLimitingDownloads::new();
    let lichess = lichess_over(&transport);
    let exporting = export(&lichess);
    transport.until_asked(1).await;
    transport.at_once.fetch_add(1, Ordering::SeqCst);
    lichess.recent_games("Bob", false).await.unwrap_err();
    transport.at_once.fetch_sub(1, Ordering::SeqCst);
    let began = Instant::now();
    every_small_list(&lichess).await.unwrap();
    assert!(began.elapsed() >= Duration::from_secs(60));
    assert_eq!(transport.refused.load(Ordering::SeqCst), 1);
    assert!(!exporting.is_finished());
}
