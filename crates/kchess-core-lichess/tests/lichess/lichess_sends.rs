use crate::fixtures;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fixtures::{MemoryStore, MemoryTokens, Recording, capabilities_for};
use kchess_contracts::types::RelationAction;
use kchess_core_base::host::Host;
use kchess_core_base::net::{Answer, Http, NetError, Transport, answer};
use kchess_core_lichess::lichess::accounts::{Lichess, LichessStore};
use kchess_core_lichess::lichess::client::{LichessClient, TokenSource, http_client_builder};
use kchess_core_lichess::lichess::online::OnlineSession;
use kchess_core_lichess::lichess::policy::Policy;
use kchess_core_lichess::lichess::teams::{join_team, leave_team, team};
use serde_json::json;
use tokio_util::sync::CancellationToken;

const ROUND_TRIP: Duration = Duration::from_millis(100);
const FIRST: &str = "GET /api/user/first";
const SECOND: &str = "GET /api/user/second";
const THIRD: &str = "GET /api/user/third";
const EXPORT: &str = "GET /api/games/user/Someone";
const JOIN: &str = "POST /team/club/join";
const TEAM: &str = "GET /api/team/club";
const GAME: &str = "AbCd1234";
const CHAT: &str = "GET /api/board/game/AbCd1234/chat";
const SAY: &str = "POST /api/board/game/AbCd1234/chat";

enum Says {
    Whole(String),
    StaysOpen(String),
    RateLimited,
    ConnectionBreaks,
}

type Answers = Box<dyn Fn(&str) -> Says + Send + Sync>;

struct InProcess {
    asked: Arc<Mutex<Vec<String>>>,
    says: Answers,
}

impl Transport for InProcess {
    fn execute(&self, request: reqwest::Request) -> Answer {
        let url = request.url().clone();
        let asked = format!("{} {}", request.method(), url.path());
        let says = (self.says)(&asked);
        self.asked.lock().unwrap().push(asked);
        Box::pin(async move {
            tokio::time::sleep(ROUND_TRIP).await;
            let sent = |body: String| futures_util::stream::iter([Ok(body.into())]);
            match says {
                Says::Whole(body) => answer(url, 200, &[], sent(body)),
                Says::StaysOpen(line) => {
                    let quiet = futures_util::stream::pending();
                    let body = futures_util::StreamExt::chain(sent(line), quiet);
                    answer(url, 200, &[], body)
                }
                Says::RateLimited => {
                    answer(url, 429, &[("Retry-After", "20")], sent(String::new()))
                }
                Says::ConnectionBreaks => Err(NetError::Transport {
                    timeout: false,
                    message: "connection reset by peer".into(),
                }),
            }
        })
    }
}

struct Page {
    asked: Arc<Mutex<Vec<String>>>,
    client: LichessClient,
    lichess: Arc<Lichess>,
}

impl Page {
    fn over(says: impl Fn(&str) -> Says + Send + Sync + 'static) -> Page {
        let asked = Arc::default();
        let transport = InProcess {
            asked: Arc::clone(&asked),
            says: Box::new(says),
        };
        let host = Arc::new(Recording::default());
        let policy = Policy::new(
            Arc::clone(&host) as Arc<dyn Host>,
            Arc::clone(&host) as Arc<dyn kchess_core_store::usage::Meter>,
            Http::build(
                http_client_builder(),
                None,
                None,
                Some(Arc::new(transport) as Arc<dyn Transport>),
            )
            .unwrap(),
            CancellationToken::new(),
        );
        let client = LichessClient::with_base("http://lichess.test", policy);
        let lichess = Arc::new(Lichess::new(
            client.clone(),
            capabilities_for(&host),
            MemoryStore::with_accounts(&[("Alice", true)]) as Arc<dyn LichessStore>,
            MemoryTokens::with(&[("Alice", "Alice-token")]) as Arc<dyn TokenSource>,
            host as Arc<dyn Host>,
        ));
        Page {
            asked,
            client,
            lichess,
        }
    }

    async fn loads(&self) {
        let nobody = self
            .client
            .anonymous(kchess_contracts::types::UsageKind::Other);
        let reads = [FIRST, SECOND, THIRD].map(|read| {
            let path = read.trim_start_matches("GET ");
            let read = self.client.get(path, &nobody).read_text(None);
            async { drop(read.await) }
        });
        futures_util::future::join_all(reads).await;
    }

    async fn while_it_loads<T>(&self, act: impl Future<Output = T>) -> T {
        let (acted, ()) = tokio::join!(
            async {
                tokio::time::sleep(ROUND_TRIP / 2).await;
                act.await
            },
            self.loads()
        );
        acted
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    fn forgets_what_was_asked(&self) {
        self.asked.lock().unwrap().clear();
    }
}

fn agrees(_: &str) -> Says {
    Says::Whole(json!({ "ok": true }).to_string())
}

fn a_running_game(asked: &str) -> Says {
    match asked {
        "GET /api/account/playing" => {
            Says::Whole(json!({ "nowPlaying": [{ "gameId": GAME, "speed": "blitz" }] }).to_string())
        }
        "GET /api/board/game/stream/AbCd1234" => Says::StaysOpen(format!(
            "{}\n",
            json!({
                "type": "gameFull", "id": GAME, "white": {}, "black": {}, "speed": "blitz",
                "state": { "type": "gameState", "moves": "e2e4", "status": "started" },
            })
        )),
        "GET /api/stream/event" => Says::StaysOpen(String::new()),
        CHAT => Says::Whole("[]".into()),
        _ => Says::Whole("{}".into()),
    }
}

async fn playing(page: &Page) -> OnlineSession {
    let online = OnlineSession::with_backoff(Arc::clone(&page.lichess), Default::default());
    assert!(online.resume().await.unwrap().is_some());
    tokio::time::sleep(ROUND_TRIP * 10).await;
    page.forgets_what_was_asked();
    online
}

async fn joins(page: &Page) {
    join_team(&page.lichess, "Alice", "club", None, None)
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_request_to_join_a_team_goes_before_the_waiting_reads() {
    let page = Page::over(agrees);
    page.while_it_loads(joins(&page)).await;
    assert_eq!(page.asked(), [FIRST, JOIN, SECOND, THIRD]);
}

#[tokio::test(start_paused = true)]
async fn a_team_read_that_a_join_overtook_says_the_player_is_in() {
    let joined = AtomicBool::new(false);
    let page = Page::over(move |asked| {
        if asked == JOIN {
            joined.store(true, Ordering::SeqCst);
        }
        Says::Whole(
            json!({
                "ok": true, "id": "club", "name": "Club", "leader": {}, "leaders": [],
                "nbMembers": 1, "open": true, "joined": joined.load(Ordering::SeqCst),
            })
            .to_string(),
        )
    });
    let (_, club) = page
        .while_it_loads(async {
            let read = team(&page.lichess, "club", "Alice");
            let join = async {
                tokio::time::sleep(ROUND_TRIP / 4).await;
                joins(&page).await;
            };
            tokio::join!(join, read)
        })
        .await;
    assert_eq!(page.asked(), [FIRST, JOIN, SECOND, THIRD, TEAM]);
    assert_eq!(club.unwrap().joined, Some(true));
}

#[tokio::test(start_paused = true)]
async fn everything_else_a_player_sends_keeps_its_place_among_the_reads() {
    let page = Page::over(agrees);
    let lichess = &page.lichess;
    page.while_it_loads(async {
        let (followed, sent, noted, bookmarked, left) = tokio::join!(
            lichess.set_relation("Alice", "Bob", RelationAction::Follow),
            lichess.send_message("Alice", "Bob", "Hi"),
            lichess.add_player_note("Alice", "Bob", "Fast"),
            lichess.set_bookmark("Alice", GAME, true),
            leave_team(lichess, "Alice", "club"),
        );
        followed.and(sent).and(noted).and(bookmarked).unwrap();
        left.unwrap();
    })
    .await;
    assert_eq!(
        page.asked(),
        [
            FIRST,
            SECOND,
            THIRD,
            "POST /api/rel/follow/Bob",
            "POST /inbox/Bob",
            "POST /api/user/Bob/note",
            "POST /bookmark/AbCd1234",
            "POST /team/club/quit",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_chat_line_and_the_read_before_it_pass_the_waiting_reads() {
    let page = Page::over(a_running_game);
    let online = playing(&page).await;
    page.while_it_loads(online.send_chat(GAME, "player", "Good luck"))
        .await
        .unwrap();
    assert_eq!(page.asked(), [FIRST, CHAT, SECOND, SAY, THIRD]);
    online.close();
}

#[tokio::test(start_paused = true)]
async fn chat_lines_sent_one_after_another_let_a_page_load_between_them() {
    let page = Page::over(a_running_game);
    let online = playing(&page).await;
    page.while_it_loads(async {
        for line in ["Hello", "Good luck", "Have fun"] {
            online.send_chat(GAME, "player", line).await.unwrap();
        }
    })
    .await;
    assert_eq!(
        page.asked(),
        [FIRST, CHAT, SECOND, SAY, THIRD, CHAT, SAY, CHAT, SAY]
    );
    online.close();
}

#[tokio::test(start_paused = true)]
async fn many_chat_lines_at_once_all_go_and_then_the_page_loads() {
    let page = Page::over(a_running_game);
    let online = playing(&page).await;
    let lines = (0..20).map(|line| {
        let online = &online;
        async move {
            let line = format!("Line {line}");
            online.send_chat(GAME, "player", &line).await.unwrap();
        }
    });
    page.while_it_loads(futures_util::future::join_all(lines))
        .await;
    let asked = page.asked();
    let times = |wanted: &str| asked.iter().filter(|asked| *asked == wanted).count();
    assert_eq!((times(CHAT), times(SAY)), (20, 20));
    assert_eq!(asked.len(), 43, "{asked:?}");
    assert_eq!(asked[41..], [SECOND, THIRD]);
    online.close();
}

#[tokio::test(start_paused = true)]
async fn after_a_rate_limit_a_join_goes_once_and_behind_one_read_at_most() {
    let limited = Mutex::new(true);
    let page = Page::over(move |asked| {
        if std::mem::take(&mut *limited.lock().unwrap()) {
            Says::RateLimited
        } else {
            agrees(asked)
        }
    });
    let began = tokio::time::Instant::now();
    page.while_it_loads(joins(&page)).await;
    assert!(began.elapsed() >= Duration::from_secs(20));
    let asked = page.asked();
    assert_eq!(asked.len(), 4, "{asked:?}");
    let sent = asked.iter().position(|asked| asked == JOIN);
    assert!(sent.is_some_and(|sent| sent <= 2), "{asked:?}");
}

#[tokio::test(start_paused = true)]
async fn a_join_that_was_rate_limited_is_not_repeated_and_the_reads_wait_it_out() {
    let page = Page::over(|asked| match asked {
        JOIN => Says::RateLimited,
        _ => agrees(asked),
    });
    let began = tokio::time::Instant::now();
    let sent = page
        .while_it_loads(join_team(&page.lichess, "Alice", "club", None, None))
        .await;
    assert!(sent.is_err());
    assert!(began.elapsed() >= Duration::from_secs(20));
    assert_eq!(page.asked(), [FIRST, JOIN, SECOND, THIRD]);
}

#[tokio::test(start_paused = true)]
async fn a_join_whose_connection_broke_is_not_repeated_and_lets_the_reads_go_on() {
    let page = Page::over(|asked| match asked {
        JOIN => Says::ConnectionBreaks,
        _ => agrees(asked),
    });
    let sent = page
        .while_it_loads(join_team(&page.lichess, "Alice", "club", None, None))
        .await;
    assert!(sent.is_err());
    assert_eq!(page.asked(), [FIRST, JOIN, SECOND, THIRD]);
}

#[tokio::test(start_paused = true)]
async fn a_chat_line_whose_connection_broke_is_looked_for_and_never_repeated() {
    for arrived in [true, false] {
        let said = AtomicBool::new(false);
        let page = Page::over(move |asked| match asked {
            SAY => {
                said.store(arrived, Ordering::SeqCst);
                Says::ConnectionBreaks
            }
            CHAT if said.load(Ordering::SeqCst) => {
                Says::Whole(json!([{ "user": "Alice", "text": "Good luck" }]).to_string())
            }
            _ => a_running_game(asked),
        });
        let online = playing(&page).await;
        let sent = page
            .while_it_loads(online.send_chat(GAME, "player", "Good luck"))
            .await;
        assert_eq!(sent.is_ok(), arrived, "{sent:?}");
        let asked = page.asked();
        assert_eq!(asked[..4], [FIRST, CHAT, SECOND, SAY]);
        assert_eq!(asked.iter().filter(|asked| *asked == SAY).count(), 1);
        assert!(asked.iter().any(|asked| asked == THIRD));
        online.close();
    }
}

#[tokio::test(start_paused = true)]
async fn a_join_does_not_wait_for_a_running_export() {
    let page = Page::over(|asked| match asked {
        EXPORT => Says::StaysOpen("\n".into()),
        _ => agrees(asked),
    });
    let stop = CancellationToken::new();
    let mut ignored = |_: &str| Ok(());
    let exporting = page.lichess.export_pgn("Someone", &[], &stop, &mut ignored);
    let sending = async {
        tokio::time::sleep(ROUND_TRIP * 2).await;
        let sent = page.while_it_loads(joins(&page));
        let sent = tokio::time::timeout(ROUND_TRIP * 5, sent).await;
        stop.cancel();
        sent.expect("sent beside the export");
    };
    let (_, ()) = tokio::join!(exporting, sending);
    assert_eq!(page.asked(), [EXPORT, FIRST, JOIN, SECOND, THIRD]);
}
