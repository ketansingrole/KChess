use std::collections::BTreeSet;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt;
use kchess_contracts::{CoreError, ErrorKind};
use kchess_core_base::host::Config;
use kchess_core_base::net::{Answer, Http, Transport, answer};
use kchess_core_lichess::lichess::accounts::{Lichess, LichessStore};
use kchess_core_lichess::lichess::adapters::DbLichessStore;
use kchess_core_lichess::lichess::client::{LichessClient, http_client_builder};
use kchess_core_lichess::lichess::policy::Policy;
use kchess_core_store::store::{Database, games};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::fixtures::random::{self, Rng};
use crate::fixtures::{
    MemoryStore, MemoryTokens, Recording, Reply, Step, capabilities_for, game_json, ndjson, serve,
};

const NEWEST: i64 = 50_000_000;
const EXPORT: &str = "/api/games/user/Alice";

fn library(count: usize) -> Vec<Value> {
    created_at((0..count).map(|i| NEWEST - i as i64))
}

fn created_at(times: impl Iterator<Item = i64>) -> Vec<Value> {
    times
        .enumerate()
        .map(|(i, created)| game_json(&format!("Game{i:04}"), created, "Alice", "Bob"))
        .collect()
}

fn created(game: &Value) -> i64 {
    game["createdAt"].as_i64().unwrap()
}

fn asked_for(url: &reqwest::Url, name: &str) -> Option<i64> {
    let (_, value) = url.query_pairs().find(|(key, _)| key == name)?;
    Some(value.parse().unwrap())
}

fn exported(url: &reqwest::Url, library: &[Value]) -> Vec<Value> {
    let until = asked_for(url, "until").unwrap_or(i64::MAX);
    let max = asked_for(url, "max").unwrap() as usize;
    library
        .iter()
        .filter(|game| created(game) < until)
        .take(max)
        .cloned()
        .collect()
}

fn up_to_half_a_record(games: &[Value], whole: usize) -> Vec<u8> {
    let body = ndjson(games);
    let received: usize = body.split_inclusive('\n').take(whole).map(str::len).sum();
    let half = if whole < games.len() { 20 } else { 0 };
    body.as_bytes()[..received + half].to_vec()
}

#[derive(Clone, Copy, Debug)]
enum Page {
    Whole,
    DroppedAfter(usize),
    SilentAfter(usize),
    Refused(u16),
    Unreachable,
    OldestFirstDroppedAfter(usize),
}

struct Link {
    library: Vec<Value>,
    page: Box<dyn Fn(usize) -> Page + Send + Sync>,
    login_works: bool,
    asked: Mutex<Vec<Option<i64>>>,
    sizes: Mutex<Vec<i64>>,
}

impl Link {
    fn new(library: Vec<Value>, page: impl Fn(usize) -> Page + Send + Sync + 'static) -> Link {
        Link {
            library,
            page: Box::new(page),
            login_works: true,
            asked: Mutex::default(),
            sizes: Mutex::default(),
        }
    }

    fn still_played(&self, request: &reqwest::Request) -> String {
        let wanted = request.body().and_then(reqwest::Body::as_bytes).unwrap();
        let wanted = String::from_utf8_lossy(wanted).into_owned();
        let games: Vec<Value> = self
            .library
            .iter()
            .filter(|game| wanted.contains(game["id"].as_str().unwrap()))
            .cloned()
            .collect();
        ndjson(&games)
    }
}

impl Transport for Link {
    fn execute(&self, request: reqwest::Request) -> Answer {
        let url = request.url().clone();
        let once = |body: Vec<u8>| futures_util::stream::iter([Ok(Bytes::from(body))]);
        let answered = if url.path() == "/api/games/export/_ids" {
            answer(url, 200, &[], once(self.still_played(&request).into()))
        } else if !url.path().starts_with("/api/games/user/") {
            answer(url, 404, &[], once(b"{}".to_vec()))
        } else if !self.login_works && request.headers().contains_key("authorization") {
            let refusal = br#"{"error":"No such token"}"#;
            answer(url, 401, &[], once(refusal.to_vec()))
        } else {
            let size = asked_for(&url, "max").unwrap();
            self.sizes.lock().unwrap().push(size);
            let turn = {
                let mut asked = self.asked.lock().unwrap();
                asked.push(asked_for(&url, "until"));
                asked.len()
            };
            let mut games = exported(&url, &self.library);
            let dropped = futures_util::stream::iter([Err(std::io::Error::other("dropped"))]);
            match (self.page)(turn) {
                Page::Whole => answer(url, 200, &[], once(ndjson(&games).into())),
                Page::DroppedAfter(whole) => {
                    let body = once(up_to_half_a_record(&games, whole));
                    answer(url, 200, &[], body.chain(dropped))
                }
                Page::OldestFirstDroppedAfter(whole) => {
                    games.reverse();
                    let body = once(up_to_half_a_record(&games, whole));
                    answer(url, 200, &[], body.chain(dropped))
                }
                Page::SilentAfter(whole) => {
                    let body = once(up_to_half_a_record(&games, whole));
                    answer(url, 200, &[], body.chain(futures_util::stream::pending()))
                }
                Page::Refused(status) => answer(url, status, &[], once(b"{}".to_vec())),
                Page::Unreachable => Err(kchess_core_base::net::NetError::Transport {
                    timeout: false,
                    message: "no route".into(),
                }),
            }
        };
        Box::pin(async move { answered })
    }
}

fn syncing(
    base: &str,
    http: Http,
    store: Arc<dyn LichessStore>,
    lifetime: &CancellationToken,
) -> Lichess {
    telling(&Arc::default(), base, http, store, lifetime)
}

fn telling(
    host: &Arc<Recording>,
    base: &str,
    http: Http,
    store: Arc<dyn LichessStore>,
    lifetime: &CancellationToken,
) -> Lichess {
    let host = Arc::clone(host);
    let policy = Policy::new(host.clone(), host.clone(), http, lifetime.clone());
    Lichess::new(
        LichessClient::with_base(base, policy),
        capabilities_for(&host),
        store,
        MemoryTokens::with(&[("Alice", "lip_alice")]),
        host,
    )
}

fn over(link: &Arc<Link>, store: Arc<dyn LichessStore>, lifetime: &CancellationToken) -> Lichess {
    let transport = Arc::clone(link) as Arc<dyn Transport>;
    let http = Http::build(http_client_builder(), None, None, Some(transport)).unwrap();
    syncing("http://lichess.test", http, store, lifetime)
}

struct Synced {
    outcome: Result<(), CoreError>,
    asked: Vec<Option<i64>>,
    ids: BTreeSet<String>,
    cursor_moved: bool,
}

fn synced(outcome: Result<(), CoreError>, asked: Vec<Option<i64>>, store: &MemoryStore) -> Synced {
    let games = store.games.lock().unwrap();
    Synced {
        outcome,
        asked,
        ids: games.iter().map(|game| game.id.clone()).collect(),
        cursor_moved: store.cursors.lock().unwrap().contains_key("alice"),
    }
}

async fn sync(link: Link) -> Synced {
    let link = Arc::new(link);
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let lichess = over(&link, store.clone(), &CancellationToken::new());
    let outcome = lichess.sync_games(Some("Alice")).await;
    let asked = link.asked.lock().unwrap().clone();
    synced(outcome, asked, &store)
}

#[tokio::test(start_paused = true)]
async fn a_sync_goes_on_from_the_games_received_before_the_connection_dropped() {
    let link = Link::new(library(1200), |turn| match turn {
        2 | 3 => Page::DroppedAfter(300),
        _ => Page::Whole,
    });
    let synced = sync(link).await;
    synced.outcome.unwrap();
    assert_eq!(
        synced.asked,
        [
            None,
            Some(NEWEST - 98),
            Some(NEWEST - 397),
            Some(NEWEST - 696)
        ]
    );
    assert_eq!(synced.ids.len(), 1200);
    assert!(synced.cursor_moved);
}

#[tokio::test(start_paused = true)]
async fn a_sync_goes_on_when_a_page_falls_silent() {
    let link = Link::new(library(50), |turn| match turn {
        1 => Page::SilentAfter(10),
        _ => Page::Whole,
    });
    let synced = sync(link).await;
    synced.outcome.unwrap();
    assert_eq!(synced.asked.len(), 2);
    assert_eq!(synced.ids.len(), 50);
    assert!(synced.cursor_moved);
}

#[tokio::test(start_paused = true)]
async fn a_link_that_brings_no_more_games_ends_the_sync_before_its_cursor_moves() {
    let link = Link::new(library(50), |turn| {
        Page::DroppedAfter(if turn == 1 { 10 } else { 0 })
    });
    let synced = sync(link).await;
    assert_eq!(synced.outcome.unwrap_err().kind, Some(ErrorKind::Offline));
    assert_eq!(synced.asked.len(), 5);
    assert_eq!(synced.ids.len(), 10);
    assert!(!synced.cursor_moved);
}

#[tokio::test(start_paused = true)]
async fn a_link_that_brings_one_game_at_a_time_is_given_up() {
    let synced = sync(Link::new(library(5000), |_| Page::DroppedAfter(2))).await;
    assert_eq!(synced.outcome.unwrap_err().kind, Some(ErrorKind::Offline));
    assert_eq!(synced.asked.len(), 101);
    assert!(!synced.cursor_moved);
}

#[tokio::test(start_paused = true)]
async fn a_sync_that_received_nothing_is_not_asked_again() {
    let synced = sync(Link::new(library(50), |_| Page::DroppedAfter(0))).await;
    assert!(synced.outcome.is_err());
    assert_eq!(synced.asked.len(), 1);
    assert!(!synced.cursor_moved);
}

#[tokio::test(start_paused = true)]
async fn a_dropped_page_that_is_not_newest_first_is_not_gone_on_from() {
    let link = Link::new(library(50), |turn| match turn {
        1 => Page::OldestFirstDroppedAfter(10),
        _ => Page::Whole,
    });
    let synced = sync(link).await;
    assert_eq!(synced.outcome.unwrap_err().kind, Some(ErrorKind::Offline));
    assert_eq!(synced.asked.len(), 1);
    assert!(!synced.cursor_moved);
}

#[tokio::test(start_paused = true)]
async fn an_error_after_a_drop_ends_the_sync_at_once() {
    for (status, kind) in [
        (429, ErrorKind::RateLimited),
        (500, ErrorKind::Unavailable),
        (502, ErrorKind::Unavailable),
        (404, ErrorKind::NotFound),
    ] {
        let link = Link::new(library(50), move |turn| match turn {
            1 => Page::DroppedAfter(10),
            _ => Page::Refused(status),
        });
        let synced = sync(link).await;
        assert_eq!(synced.outcome.unwrap_err().kind, Some(kind), "{status}");
        assert_eq!(synced.asked.len(), 2, "{status}");
        assert_eq!(synced.ids.len(), 10, "{status}");
        assert!(!synced.cursor_moved, "{status}");
    }
}

#[tokio::test(start_paused = true)]
async fn public_games_kept_from_a_dropped_page_leave_the_cursor_alone() {
    let mut link = Link::new(library(50), |turn| match turn {
        1 => Page::DroppedAfter(10),
        _ => Page::Whole,
    });
    link.login_works = false;
    let synced = sync(link).await;
    synced.outcome.unwrap();
    assert_eq!(synced.ids.len(), 50);
    assert!(!synced.cursor_moved);
}

async fn stopped_while_waiting_to_go_on(stop: impl FnOnce(&Lichess, &CancellationToken)) {
    let link = Arc::new(Link::new(library(50), |_| Page::DroppedAfter(10)));
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let lifetime = CancellationToken::new();
    let lichess = over(&link, store.clone(), &lifetime);
    let began = tokio::time::Instant::now();
    let stopping = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        stop(&lichess, &lifetime);
    };
    let (outcome, ()) = tokio::join!(lichess.sync_games(Some("Alice")), stopping);
    assert!(began.elapsed() < Duration::from_secs(1));
    let asked = link.asked.lock().unwrap().clone();
    let synced = synced(outcome, asked, &store);
    assert_eq!(synced.outcome.unwrap_err().message, "Sync was cancelled.");
    assert_eq!(synced.asked.len(), 1);
    assert!(!synced.cursor_moved);
}

#[tokio::test(start_paused = true)]
async fn a_logout_while_a_dropped_sync_waits_to_go_on_stops_it() {
    stopped_while_waiting_to_go_on(|lichess, _| {
        lichess.invalidate_login(&["Alice".to_string()]);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn quitting_while_a_dropped_sync_waits_to_go_on_stops_it() {
    stopped_while_waiting_to_go_on(|_, lifetime| lifetime.cancel()).await;
}

struct Told {
    outcome: Result<(), CoreError>,
    sizes: Vec<i64>,
    stored: usize,
    announced: Vec<Value>,
    cursor_moved: bool,
}

async fn told(link: Link, store: &Arc<MemoryStore>, names: &[&str]) -> Told {
    let link = Arc::new(link);
    let host = Arc::new(Recording::default());
    let transport = Arc::clone(&link) as Arc<dyn Transport>;
    let http = Http::build(http_client_builder(), None, None, Some(transport)).unwrap();
    let lifetime = CancellationToken::new();
    let lichess = telling(&host, "http://lichess.test", http, store.clone(), &lifetime);
    let mut outcome = Ok(());
    for name in names {
        outcome = lichess.sync_games(Some(name)).await;
    }
    let events = host.events.lock().unwrap();
    let ids: BTreeSet<String> = store
        .games
        .lock()
        .unwrap()
        .iter()
        .map(|game| game.id.clone())
        .collect();
    let sizes = link.sizes.lock().unwrap().clone();
    Told {
        outcome,
        sizes,
        stored: ids.len(),
        announced: events
            .iter()
            .filter(|(name, _)| name == "profile:changed")
            .map(|(_, payload)| payload["areas"].clone())
            .collect(),
        cursor_moved: store.cursors.lock().unwrap().contains_key("alice"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_first_sync_asks_for_a_hundred_games_and_announces_them_once() {
    for (games, sizes, stored) in [
        (0, vec![100], 0),
        (1, vec![100], 1),
        (99, vec![100], 99),
        (100, vec![100, 901], 100),
        (101, vec![100, 901], 101),
        (999, vec![100, 901], 999),
        (1000, vec![100, 901, 1000], 1000),
        (1001, vec![100, 901, 1000], 1001),
        (5000, vec![100, 901, 1000, 1000, 1000, 1000], 5000),
        (6100, vec![100, 901, 1000, 1000, 1000, 1000], 5000),
    ] {
        let store = MemoryStore::with_accounts(&[("Alice", true)]);
        let told = told(
            Link::new(library(games), |_| Page::Whole),
            &store,
            &["Alice"],
        )
        .await;
        told.outcome.unwrap();
        assert_eq!(told.sizes, sizes, "{games}");
        assert_eq!(told.stored, stored, "{games}");
        let announced = usize::from(games > 0);
        assert_eq!(
            told.announced,
            vec![json!(["lichessGames"]); announced],
            "{games}"
        );
        assert!(told.cursor_moved, "{games}");
    }
}

#[tokio::test(start_paused = true)]
async fn games_created_together_around_the_hundredth_are_all_kept() {
    let times = (0..300).map(|i| NEWEST - if (90..110).contains(&i) { 90 } else { i });
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let link = Link::new(created_at(times), |_| Page::Whole);
    let told = told(link, &store, &["Alice"]).await;
    told.outcome.unwrap();
    assert_eq!(told.stored, 300);
}

#[tokio::test(start_paused = true)]
async fn a_later_sync_asks_for_whole_pages_and_announces_nothing() {
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let first = Link::new(library(150), |_| Page::Whole);
    told(first, &store, &["Alice"]).await.outcome.unwrap();
    let again = Link::new(library(150), |_| Page::Whole);
    let again = told(again, &store, &["Alice"]).await;
    again.outcome.unwrap();
    assert_eq!(again.sizes, [1000]);
    assert_eq!(again.announced, Vec::<Value>::new());
}

#[tokio::test(start_paused = true)]
async fn a_first_sync_that_stops_after_its_first_games_starts_over_next_time() {
    for page in [Page::Refused(429), Page::Unreachable, Page::Refused(503)] {
        let store = MemoryStore::with_accounts(&[("Alice", true)]);
        let link = Link::new(library(2500), move |turn| match turn {
            1 => Page::Whole,
            _ => page,
        });
        let stopped = told(link, &store, &["Alice"]).await;
        assert!(stopped.outcome.is_err(), "{page:?}");
        assert_eq!(stopped.stored, 100, "{page:?}");
        assert_eq!(stopped.announced.len(), 1, "{page:?}");
        assert!(!stopped.cursor_moved, "{page:?}");

        let whole = Link::new(library(2500), |_| Page::Whole);
        let whole = told(whole, &store, &["Alice"]).await;
        whole.outcome.unwrap();
        assert_eq!(whole.sizes, [100, 901, 1000, 1000], "{page:?}");
        assert_eq!(whole.stored, 2500, "{page:?}");
        assert!(whole.cursor_moved, "{page:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_first_page_that_drops_is_announced_once_and_gone_on_from_in_whole_pages() {
    let link = Link::new(library(2500), |turn| match turn {
        1 => Page::DroppedAfter(40),
        3 => Page::DroppedAfter(500),
        _ => Page::Whole,
    });
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let told = told(link, &store, &["Alice"]).await;
    told.outcome.unwrap();
    assert_eq!(told.sizes, [100, 1000, 1000, 1000]);
    assert_eq!(told.stored, 2500);
    assert_eq!(told.announced.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_refused_first_page_announces_nothing() {
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let link = Link::new(library(500), |_| Page::Refused(429));
    let told = told(link, &store, &["Alice"]).await;
    assert_eq!(told.outcome.unwrap_err().kind, Some(ErrorKind::RateLimited));
    assert_eq!(told.sizes, [100]);
    assert_eq!(told.announced, Vec::<Value>::new());
    assert!(!told.cursor_moved);
}

#[tokio::test(start_paused = true)]
async fn each_account_announces_its_own_first_games() {
    let store = MemoryStore::with_accounts(&[("Alice", true), ("Bob", false)]);
    let link = Link::new(library(150), |_| Page::Whole);
    let told = told(link, &store, &["Alice", "Bob"]).await;
    told.outcome.unwrap();
    assert_eq!(told.sizes, [100, 901, 100, 901]);
    assert_eq!(told.announced.len(), 2);
    assert_eq!(store.games.lock().unwrap().len(), 300);
}

struct LogsOutOnSecondPage {
    link: Link,
    lichess: std::sync::OnceLock<Arc<Lichess>>,
}

impl Transport for LogsOutOnSecondPage {
    fn execute(&self, request: reqwest::Request) -> Answer {
        let second = request.url().path() == EXPORT && asked_for(request.url(), "until").is_some();
        if let (true, Some(lichess)) = (second, self.lichess.get()) {
            lichess.invalidate_login(&["Alice".to_string()]);
            lichess.cancel_account_syncs(&["Alice".to_string()]);
        }
        self.link.execute(request)
    }
}

#[tokio::test(start_paused = true)]
async fn a_logout_after_the_first_games_stops_the_sync_and_saves_no_more() {
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let transport = Arc::new(LogsOutOnSecondPage {
        link: Link::new(library(2500), |_| Page::Whole),
        lichess: std::sync::OnceLock::new(),
    });
    let shared = Arc::clone(&transport) as Arc<dyn Transport>;
    let http = Http::build(http_client_builder(), None, None, Some(shared)).unwrap();
    let lifetime = CancellationToken::new();
    let lichess = Arc::new(syncing(
        "http://lichess.test",
        http,
        store.clone(),
        &lifetime,
    ));
    transport.lichess.set(Arc::clone(&lichess)).ok().unwrap();
    let outcome = lichess.sync_games(Some("Alice")).await;
    assert_eq!(outcome.unwrap_err().message, "Sync was cancelled.");
    assert_eq!(store.games.lock().unwrap().len(), 100);
    assert!(store.cursors.lock().unwrap().is_empty());
}

fn any_library(rng: &mut Rng) -> Vec<Value> {
    let mut at = NEWEST;
    let (count, tied) = if rng.chance(10) {
        (990 + rng.below(1100), 0)
    } else {
        (rng.below(80), 40)
    };
    let times: Vec<i64> = (0..count)
        .map(|_| {
            if !rng.chance(tied) {
                at -= 1 + rng.below(3) as i64;
            }
            at
        })
        .collect();
    let mut library = created_at(times.into_iter());
    for game in &mut library {
        if rng.chance(4) {
            game["status"] = json!("started");
        }
    }
    library
}

fn any_page(rng: &mut Rng, games: usize) -> Page {
    let whole = rng.below(games + 2);
    match rng.below(10) {
        0..=4 => Page::DroppedAfter(whole),
        5 => Page::SilentAfter(whole),
        6 => Page::Refused(503),
        7 => Page::Unreachable,
        _ => Page::Whole,
    }
}

fn ids(library: &[Value], in_progress: bool) -> Vec<String> {
    let mut ids: Vec<String> = library
        .iter()
        .filter(|game| (game["status"] == "started") == in_progress)
        .map(|game| game["id"].as_str().unwrap().to_string())
        .collect();
    ids.sort();
    ids
}

fn stored(database: &Database, sql: &'static str) -> Vec<String> {
    database
        .read(move |ctx| {
            let mut statement = ctx.db.prepare(sql).unwrap();
            let rows = statement.query_map([], |row| row.get(0)).unwrap();
            Ok(rows.map(Result::unwrap).collect())
        })
        .unwrap()
}

async fn over_any_link_with_quits(rng: &mut Rng) {
    let library = any_library(rng);
    let dir = tempfile::tempdir().unwrap();
    let open = || {
        let config = Config::new(dir.path().to_path_buf());
        Arc::new(Database::new(config, Arc::new(Recording::default())))
    };
    open()
        .write(|ctx| games::add_account(ctx.db, "Alice", true))
        .unwrap();
    let mut finished = false;
    for sync in 0..12 {
        let database = open();
        let pages: Vec<Page> = (0..120).map(|_| any_page(rng, library.len())).collect();
        let link = Arc::new(Link::new(library.clone(), move |turn| {
            if sync == 11 { Page::Whole } else { pages[turn] }
        }));
        let lifetime = CancellationToken::new();
        let store = Arc::new(DbLichessStore::new(Arc::clone(&database)));
        let lichess = over(&link, store, &lifetime);
        let quits_after = (sync < 11 && rng.chance(40)).then(|| rng.below(60));
        let quit = async {
            match quits_after {
                Some(turns) => {
                    for _ in 0..turns {
                        tokio::task::yield_now().await;
                    }
                }
                None => std::future::pending().await,
            }
        };
        finished = tokio::select! {
            biased;
            () = quit => false,
            outcome = lichess.sync_games(Some("Alice")) => outcome.is_ok(),
        };
        drop((lichess, database));
        let database = open();
        let cursor = "SELECT username FROM accounts WHERE lastSyncedAt IS NOT NULL";
        let kept = stored(&database, "SELECT id FROM games ORDER BY id");
        let complete = ids(&library, false);
        assert!(kept.iter().all(|id| complete.contains(id)));
        assert_eq!(BTreeSet::from_iter(&kept).len(), kept.len());
        if finished || !stored(&database, cursor).is_empty() {
            assert_eq!(kept, complete);
            assert_eq!(
                stored(&database, "SELECT id FROM pending_game_sync ORDER BY id"),
                ids(&library, true)
            );
            finished = true;
            break;
        }
    }
    assert!(finished);
}

#[test]
fn a_moved_cursor_means_every_game_is_stored_once_whatever_the_link_and_quits() {
    random::check(40, |rng| {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .unwrap()
            .block_on(over_any_link_with_quits(rng));
    });
}

fn direct() -> reqwest::ClientBuilder {
    http_client_builder().no_proxy()
}

#[tokio::test]
async fn a_compressed_page_cut_on_the_wire_is_gone_on_from() {
    let fixture = serve(|seen| {
        let url = reqwest::Url::parse(&format!("http://lichess.test{}", seen.target)).unwrap();
        if url.path() != EXPORT {
            return Reply::Json(404, "{}".into());
        }
        let games = ndjson(&exported(&url, &library(400)));
        if asked_for(&url, "until").is_some() {
            return Reply::Text(200, "application/x-ndjson", games);
        }
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(games.as_bytes()).unwrap();
        let whole = gzip.finish().unwrap();
        let mut sent = b"HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\n\
            Content-Encoding: gzip\r\nTransfer-Encoding: chunked\r\n\r\n"
            .to_vec();
        sent.extend(format!("{:x}\r\n", whole.len()).into_bytes());
        sent.extend(&whole[..whole.len() / 2]);
        Reply::Script(vec![Step::Send(sent), Step::Close])
    })
    .await;
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let http = direct().build().unwrap().into();
    let lichess = syncing(
        &fixture.base,
        http,
        store.clone(),
        &CancellationToken::new(),
    );
    let outcome = lichess.sync_games(Some("Alice")).await;
    let synced = synced(outcome, Vec::new(), &store);
    synced.outcome.unwrap();
    assert_eq!(fixture.to(EXPORT).len(), 2);
    assert_eq!(synced.ids.len(), 400);
    assert!(synced.cursor_moved);
}

async fn export_over_http2(
    request: http::Request<h2::RecvStream>,
    mut respond: h2::server::SendResponse<Bytes>,
) {
    let url = reqwest::Url::parse(&request.uri().to_string()).unwrap();
    let status = if url.path() == EXPORT { 200 } else { 404 };
    let head = http::Response::builder().status(status).body(()).unwrap();
    let mut stream = respond.send_response(head, false).unwrap();
    if status == 404 {
        stream.send_data(Bytes::from_static(b"{}"), true).unwrap();
        return;
    }
    let games = exported(&url, &library(50));
    if asked_for(&url, "until").is_some() {
        stream.send_data(ndjson(&games).into(), true).unwrap();
        return;
    }
    let cut = up_to_half_a_record(&games, 10);
    stream.send_data(cut.into(), false).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    stream.send_reset(h2::Reason::INTERNAL_ERROR);
}

#[tokio::test]
async fn a_page_reset_over_http2_is_gone_on_from() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut connection = h2::server::handshake(socket).await.unwrap();
                while let Some(Ok((request, respond))) = connection.accept().await {
                    tokio::spawn(export_over_http2(request, respond));
                }
            });
        }
    });
    let store = MemoryStore::with_accounts(&[("Alice", true)]);
    let http = direct().http2_prior_knowledge().build().unwrap().into();
    let lichess = syncing(&base, http, store.clone(), &CancellationToken::new());
    let outcome = lichess.sync_games(Some("Alice")).await;
    let synced = synced(outcome, Vec::new(), &store);
    synced.outcome.unwrap();
    assert_eq!(synced.ids.len(), 50);
    assert!(synced.cursor_moved);
}
