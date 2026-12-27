use crate::fixtures;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fixtures::{MemoryStore, MemoryTokens, Recording, capabilities_for};
use kchess_contracts::types::{StudySyncRequest, StudySyncRequestFields};
use kchess_core_base::host::Host;
use kchess_core_base::net::{Answer, Http, NetError, Transport, answer};
use kchess_core_lichess::lichess::accounts::{Lichess, LichessStore};
use kchess_core_lichess::lichess::client::{LichessClient, TokenSource, http_client_builder};
use kchess_core_lichess::lichess::online::OnlineSession;
use kchess_core_lichess::lichess::policy::Policy;
use kchess_core_lichess::lichess::studies::sync_lichess_study;
use kchess_core_lichess::lichess::teams::join_team;
use serde_json::json;
use tokio_util::sync::CancellationToken;

const ROUND_TRIP: Duration = Duration::from_millis(100);
const FIRST: &str = "GET /api/user/first";
const SECOND: &str = "GET /api/user/second";
const THIRD: &str = "GET /api/user/third";
const EXPORT: &str = "GET /api/games/user/Someone";
const CHAPTER: &str = "[Event \"Example\"]\n[Site \"https://lichess.org/study/Study001/Chapter1\"]\n[Result \"*\"]\n\n1. e4 *";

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

#[tokio::test(start_paused = true)]
async fn what_a_player_sends_goes_before_the_waiting_reads_in_the_order_sent() {
    let page = Page::over(agrees);
    let lichess = &page.lichess;
    page.while_it_loads(async {
        tokio::join!(
            async { lichess.send_message("Alice", "Bob", "Hi").await.unwrap() },
            async {
                lichess
                    .add_player_note("Alice", "Bob", "Fast")
                    .await
                    .unwrap()
            },
            async {
                lichess
                    .set_bookmark("Alice", "AbCd1234", true)
                    .await
                    .unwrap()
            },
            async {
                join_team(lichess, "Alice", "club", None, None)
                    .await
                    .unwrap()
            },
        )
    })
    .await;
    assert_eq!(
        page.asked(),
        [
            FIRST,
            "POST /inbox/Bob",
            "POST /api/user/Bob/note",
            "POST /bookmark/AbCd1234",
            "POST /team/club/join",
            SECOND,
            THIRD,
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_question_lichess_takes_as_a_post_waits_its_turn_among_the_reads() {
    let page = Page::over(|asked| {
        Says::Whole(match asked {
            "POST /api/users" => "[]".into(),
            "POST /api/games/export/_ids" => CHAPTER.into(),
            _ => "{}".into(),
        })
    });
    let lichess = &page.lichess;
    page.while_it_loads(async {
        tokio::join!(
            async { lichess.profiles(&["Bob".into()]).await.unwrap() },
            async { lichess.login_checks().await.unwrap() },
            async { lichess.export_game("AbCd1234").await.unwrap() },
        )
    })
    .await;
    assert_eq!(
        page.asked(),
        [
            FIRST,
            SECOND,
            THIRD,
            "POST /api/users",
            "POST /api/token/test",
            "POST /api/games/export/_ids",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn uploading_a_studys_chapters_lets_a_page_load_between_them() {
    let page = Page::over(|asked| match asked {
        "GET /api/study/Study001.pgn" => Says::Whole(CHAPTER.into()),
        _ => Says::Whole("{}".into()),
    });
    let edited = StudySyncRequest::new(StudySyncRequestFields {
        account: "Alice".into(),
        study_id: "Study001".into(),
        baseline: CHAPTER.into(),
        pgn: CHAPTER.replace("1. e4", "1. d4"),
    })
    .unwrap();
    let (synced, ()) = tokio::join!(sync_lichess_study(&page.lichess, &edited), async {
        tokio::time::sleep(ROUND_TRIP / 2).await;
        page.loads().await;
    });
    synced.unwrap();
    assert_eq!(
        page.asked(),
        [
            "GET /api/study/Study001.pgn",
            FIRST,
            SECOND,
            THIRD,
            "POST /api/study/Study001/Chapter1/moves",
            "POST /api/study/Study001/Chapter1/tags",
            "GET /api/study/Study001.pgn",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_chat_line_and_the_read_before_it_pass_the_waiting_reads() {
    for (room, read) in [
        ("player", "GET /api/board/game/AbCd1234/chat"),
        ("spectator", "GET /api/game/AbCd1234/chat"),
    ] {
        let page = Page::over(|asked| match asked {
            "GET /api/account/playing" => Says::Whole(
                json!({ "nowPlaying": [{ "gameId": "AbCd1234", "speed": "blitz" }] }).to_string(),
            ),
            "GET /api/board/game/stream/AbCd1234" => Says::StaysOpen(format!(
                "{}\n",
                json!({
                    "type": "gameFull", "id": "AbCd1234", "white": {}, "black": {},
                    "speed": "blitz",
                    "state": { "type": "gameState", "moves": "e2e4", "status": "started" },
                })
            )),
            "GET /api/stream/event" => Says::StaysOpen(String::new()),
            "GET /api/board/game/AbCd1234/chat" => Says::Whole("[]".into()),
            _ => Says::Whole("{}".into()),
        });
        let online = OnlineSession::with_backoff(Arc::clone(&page.lichess), Default::default());
        assert!(online.resume().await.unwrap().is_some());
        tokio::time::sleep(ROUND_TRIP * 10).await;
        page.forgets_what_was_asked();
        page.while_it_loads(online.send_chat("AbCd1234", room, "Good luck"))
            .await
            .unwrap();
        assert_eq!(
            page.asked(),
            [
                FIRST,
                read,
                SECOND,
                "POST /api/board/game/AbCd1234/chat",
                THIRD,
            ]
        );
        online.close();
    }
}

#[tokio::test(start_paused = true)]
async fn after_a_rate_limit_a_send_goes_once_and_behind_one_read_at_most() {
    let limited = Mutex::new(true);
    let page = Page::over(move |_| {
        if std::mem::take(&mut *limited.lock().unwrap()) {
            Says::RateLimited
        } else {
            Says::Whole("{}".into())
        }
    });
    let began = tokio::time::Instant::now();
    page.while_it_loads(page.lichess.send_message("Alice", "Bob", "Hi"))
        .await
        .unwrap();
    assert!(began.elapsed() >= Duration::from_secs(20));
    let asked = page.asked();
    assert_eq!(asked.len(), 4, "{asked:?}");
    let sent = asked.iter().position(|asked| asked == "POST /inbox/Bob");
    assert!(sent.is_some_and(|sent| sent <= 2), "{asked:?}");
}

#[tokio::test(start_paused = true)]
async fn a_send_whose_connection_broke_is_not_repeated_and_lets_the_reads_go_on() {
    let page = Page::over(|asked| match asked {
        "POST /inbox/Bob" => Says::ConnectionBreaks,
        _ => Says::Whole("{}".into()),
    });
    let sent = page
        .while_it_loads(page.lichess.send_message("Alice", "Bob", "Hi"))
        .await;
    assert!(sent.is_err());
    assert_eq!(page.asked(), [FIRST, "POST /inbox/Bob", SECOND, THIRD]);
}

#[tokio::test(start_paused = true)]
async fn a_send_does_not_wait_for_a_running_export() {
    let page = Page::over(|asked| match asked {
        EXPORT => Says::StaysOpen("\n".into()),
        _ => Says::Whole("{}".into()),
    });
    let stop = CancellationToken::new();
    let mut ignored = |_: &str| Ok(());
    let exporting = page.lichess.export_pgn("Someone", &[], &stop, &mut ignored);
    let sending = async {
        tokio::time::sleep(ROUND_TRIP * 2).await;
        let sent = page.while_it_loads(page.lichess.send_message("Alice", "Bob", "Hi"));
        let sent = tokio::time::timeout(ROUND_TRIP * 5, sent).await;
        stop.cancel();
        sent.expect("sent beside the export").unwrap();
    };
    let (_, ()) = tokio::join!(exporting, sending);
    assert_eq!(
        page.asked(),
        [EXPORT, FIRST, "POST /inbox/Bob", SECOND, THIRD]
    );
}
