use std::net::IpAddr;
use std::sync::atomic::{AtomicU8, AtomicU64};

use kchess_core_base::connectivity::{Connectivity, GLANCE, Surroundings};
use kchess_domain::online_game::model::OnlineAction;
use tokio::sync::mpsc::UnboundedSender;

use super::*;

const PINGED_DEAD_AFTER: Duration = Duration::from_secs(17);
const GAME: &str = "/api/board/game/stream/LiveGame";
const EVENTS: &str = "/api/stream/event";
const MOVE: &str = "/api/board/game/LiveGame/move/e2e4";

type Line = Result<bytes::Bytes, std::io::Error>;

struct Open {
    path: String,
    lines: UnboundedSender<Line>,
    died: Option<tokio::time::Instant>,
}

#[derive(Clone, Copy, PartialEq)]
enum MoveSent {
    Answered,
    AnswerLost,
    NeverReceived,
}

struct Site {
    asked: Mutex<Vec<(Duration, String)>>,
    moves: Mutex<Vec<String>>,
    open: Mutex<Vec<Open>>,
    unreachable: AtomicBool,
    next_move: Mutex<MoveSent>,
    late_on_the_old_one: Mutex<Option<Value>>,
    opens_after: Mutex<Duration>,
    busy: AtomicBool,
    status: Mutex<&'static str>,
    died: tokio::sync::Notify,
    began: tokio::time::Instant,
}

impl Site {
    fn new() -> Arc<Site> {
        Arc::new(Site {
            asked: Mutex::default(),
            moves: Mutex::default(),
            open: Mutex::default(),
            unreachable: AtomicBool::new(false),
            next_move: Mutex::new(MoveSent::Answered),
            late_on_the_old_one: Mutex::default(),
            opens_after: Mutex::default(),
            busy: AtomicBool::new(false),
            status: Mutex::new("started"),
            died: tokio::sync::Notify::new(),
            began: tokio::time::Instant::now(),
        })
    }

    fn asked(&self, path: &str) -> usize {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|(_, seen)| seen == path).count()
    }

    fn state(&self) -> Value {
        json!({ "type": "gameState", "moves": self.moves.lock().unwrap().join(" "),
            "wtime": 600_000, "btime": 600_000, "winc": 0, "binc": 0,
            "status": *self.status.lock().unwrap() })
    }

    fn full(&self) -> Value {
        json!({ "type": "gameFull", "id": "LiveGame", "rated": false, "speed": "rapid",
            "variant": { "key": "standard" }, "clock": { "initial": 600_000, "increment": 0 },
            "white": { "id": "alice", "name": "Alice" }, "black": { "id": "bob", "name": "Bob" },
            "initialFen": "startpos", "state": self.state() })
    }

    fn play(&self, uci: &str) {
        self.moves.lock().unwrap().push(uci.to_string());
        self.tell_the_state();
    }

    fn takes_back(&self, plies: usize) {
        let mut moves = self.moves.lock().unwrap();
        let left = moves.len() - plies;
        moves.truncate(left);
        drop(moves);
        self.tell_the_state();
    }

    fn ends(&self, status: &'static str) {
        *self.status.lock().unwrap() = status;
        self.tell_the_state();
    }

    fn tell_the_state(&self) {
        let state = format!("{}\n", self.state());
        for open in self.open.lock().unwrap().iter() {
            if open.died.is_none() && open.path == GAME {
                let _ = open.lines.send(Ok(state.clone().into()));
            }
        }
    }

    fn connections_die(self: &Arc<Self>) {
        for open in self.open.lock().unwrap().iter_mut() {
            open.died.get_or_insert_with(tokio::time::Instant::now);
        }
        let this = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(PINGED_DEAD_AFTER).await;
            this.open.lock().unwrap().retain(|open| {
                let found = open
                    .died
                    .is_some_and(|at| at.elapsed() >= PINGED_DEAD_AFTER);
                if found {
                    let _ = open
                        .lines
                        .send(Err(std::io::Error::other("keep-alive timed out")));
                }
                !found
            });
            this.died.notify_waiters();
        });
    }

    fn healthy(&self, path: &str) -> usize {
        let open = self.open.lock().unwrap();
        open.iter()
            .filter(|open| open.path == path && open.died.is_none() && !open.lines.is_closed())
            .count()
    }

    fn stream(
        self: &Arc<Self>,
        path: &str,
        first: Option<Value>,
    ) -> impl Fn(reqwest::Url) -> Answer {
        let (lines, body) = tokio::sync::mpsc::unbounded_channel();
        let first = first.map_or("\n".to_string(), |line| format!("{line}\n"));
        lines.send(Ok(first.into())).unwrap();
        let mut open = self.open.lock().unwrap();
        for same in open
            .iter_mut()
            .filter(|open| open.died.is_none() && open.path == path)
        {
            if path == GAME
                && let Some(late) = self.late_on_the_old_one.lock().unwrap().take()
            {
                let _ = same.lines.send(Ok(format!("{late}\n").into()));
            }
            same.lines = tokio::sync::mpsc::unbounded_channel().0;
        }
        open.push(Open {
            path: path.to_string(),
            lines: lines.clone(),
            died: None,
        });
        drop(open);
        let kept = lines.downgrade();
        tokio::spawn(async move {
            while let Some(lines) = kept.upgrade() {
                if lines.send(Ok("\n".into())).is_err() {
                    return;
                }
                drop(lines);
                tokio::time::sleep(Duration::from_secs(7)).await;
            }
        });
        let body = Mutex::new(Some(body));
        move |url| {
            let body = body.lock().unwrap().take().unwrap();
            let chunks = futures_util::stream::unfold(body, |mut body| async move {
                body.recv().await.map(|line| (line, body))
            });
            Box::pin(async move { answer(url, 200, &[], chunks) })
        }
    }
}

struct Wire(Arc<Site>);

fn unreachable() -> NetError {
    NetError::Transport {
        timeout: false,
        message: "network is unreachable".into(),
    }
}

impl Transport for Wire {
    fn execute(&self, request: reqwest::Request) -> Answer {
        let site = Arc::clone(&self.0);
        let url = request.url().clone();
        let path = url.path().to_string();
        site.asked
            .lock()
            .unwrap()
            .push((site.began.elapsed(), path.clone()));
        if site.unreachable.load(Ordering::SeqCst) {
            return Box::pin(async { Err(unreachable()) });
        }
        if path == GAME && site.busy.load(Ordering::SeqCst) {
            return Box::pin(async move { answer(url, 429, &[], futures_util::stream::empty()) });
        }
        if path == GAME {
            let wait = *site.opens_after.lock().unwrap();
            if wait.is_zero() {
                return site.stream(GAME, Some(site.full()))(url);
            }
            return Box::pin(async move {
                tokio::time::sleep(wait).await;
                let opened = site.stream(GAME, Some(site.full()))(url);
                opened.await
            });
        }
        if path == EVENTS || path == "/api/board/seek" {
            return site.stream(&path, None)(url);
        }
        let mut sent = MoveSent::Answered;
        if let Some((_, uci)) = path.split_once("/move/") {
            sent = std::mem::replace(&mut *site.next_move.lock().unwrap(), MoveSent::Answered);
            if sent != MoveSent::NeverReceived {
                site.play(uci);
            }
        }
        if path.ends_with("/resign") {
            sent = std::mem::replace(&mut *site.next_move.lock().unwrap(), MoveSent::Answered);
            site.ends("resign");
        }
        let body = match path.as_str() {
            "/api/account/playing" => json!({ "nowPlaying": [{ "gameId": "LiveGame",
                "fullId": "LiveGameabcd", "speed": "rapid", "compat": { "board": true } }] }),
            "/api/challenge" => json!({ "in": [], "out": [] }),
            _ => json!({ "ok": true }),
        };
        Box::pin(async move {
            if sent != MoveSent::Answered {
                site.died.notified().await;
                return Err(unreachable());
            }
            let body = futures_util::stream::iter([Ok(body.to_string().into())]);
            answer(url, 200, &[("content-type", "application/json")], body)
        })
    }
}

struct Computer {
    address: &'static AtomicU8,
    kept: &'static AtomicBool,
    slept: &'static AtomicU64,
    connectivity: Arc<Connectivity>,
}

macro_rules! computer {
    () => {
        computer!(false)
    };
    ($instants_count_sleep:expr) => {{
        static ADDRESS: AtomicU8 = AtomicU8::new(1);
        static KEPT: AtomicBool = AtomicBool::new(false);
        static SLEPT: AtomicU64 = AtomicU64::new(0);
        Computer {
            address: &ADDRESS,
            kept: &KEPT,
            slept: &SLEPT,
            connectivity: Connectivity::looking_at(Surroundings {
                route_out: || ADDRESS.load(Ordering::SeqCst) > 0,
                addresses: || {
                    let last = ADDRESS.load(Ordering::SeqCst);
                    [(last > 0).then(|| IpAddr::from([10, 0, 0, last])), None]
                },
                still_ours: |_| KEPT.load(Ordering::SeqCst),
                slept: || Duration::from_secs(SLEPT.load(Ordering::SeqCst)),
                instants_count_sleep: $instants_count_sleep,
            }),
        }
    }};
}

impl Computer {
    fn joins(&self, network: u8) {
        self.address.store(network, Ordering::SeqCst);
    }

    fn sleeps(&self, seconds: u64) {
        self.slept.fetch_add(seconds, Ordering::SeqCst);
    }
}

struct Playing {
    site: Arc<Site>,
    host: Arc<Recording>,
    online: OnlineSession,
}

async fn playing(computer: &Computer) -> Playing {
    let site = Site::new();
    let host = Arc::new(Recording::default());
    *host.connectivity.lock().unwrap() = Some(Arc::clone(&computer.connectivity));
    let online = session_over(Arc::new(Wire(Arc::clone(&site))), &host, &[("Alice", true)]);
    online.resume().await.unwrap();
    let playing = Playing { site, host, online };
    playing.shown(0).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(playing.streams(), (1, 1), "nothing moved, nothing reopened");
    playing
}

impl Playing {
    async fn shown(&self, moves: usize) {
        until("the board shows the game", || {
            let game = self.online.game().value;
            game.phase == GamePhase::Playing && game.moves.len() == moves
        })
        .await;
    }

    fn streams(&self) -> (usize, usize) {
        (self.site.asked(EVENTS), self.site.asked(GAME))
    }

    fn told_of_the_game(&self) -> Vec<Value> {
        let events = self.host.events.lock().unwrap();
        let told = events.iter().filter(|(name, _)| name == "online:event");
        told.map(|(_, event)| event.clone())
            .filter(|event| {
                ["gameFull", "gameState"].contains(&event["type"].as_str().unwrap_or_default())
            })
            .collect()
    }

    fn finished(&self) -> bool {
        self.online.game().value.phase == GamePhase::Finished
    }

    fn reconnected(&self) -> bool {
        states(&self.host).contains(&json!("reconnecting"))
    }
}

#[tokio::test(start_paused = true)]
async fn a_move_made_elsewhere_while_the_network_changed_is_shown_at_the_next_glance() {
    let computer = computer!();
    let game = playing(&computer).await;
    game.site.connections_die();
    game.site.play("e2e4");
    let changed = tokio::time::Instant::now();
    computer.joins(2);
    game.shown(1).await;
    assert!(changed.elapsed() <= GLANCE + Duration::from_millis(100));
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(game.streams(), (2, 2), "one stream each for one change");
    assert!(!game.reconnected(), "the board never said it was offline");
    game.online.close();
}

#[tokio::test(start_paused = true)]
async fn a_move_made_right_after_waking_is_played_once_and_brings_the_streams_back() {
    let computer = computer!();
    let game = playing(&computer).await;
    game.site.connections_die();
    computer.sleeps(3600);
    game.online
        .move_uci("LiveGame", "e2e4", Some(0))
        .await
        .unwrap();
    game.shown(1).await;
    assert_eq!(game.site.asked(MOVE), 1);
    assert_eq!(game.streams(), (2, 2));
    game.online.close();
}

#[tokio::test(start_paused = true)]
async fn a_move_in_flight_whose_answer_was_lost_is_shown_and_never_sent_again() {
    let computer = computer!();
    let game = playing(&computer).await;
    *game.site.next_move.lock().unwrap() = MoveSent::AnswerLost;
    game.site.connections_die();
    computer.joins(2);
    let online = game.online.clone();
    let sent = tokio::spawn(async move { online.move_uci("LiveGame", "e2e4", Some(0)).await });
    game.shown(1).await;
    assert_eq!(sent.await.unwrap(), Ok(()), "the new stream showed it");
    game.site.play("e7e5");
    game.shown(2).await;
    let next = tokio::time::Instant::now();
    game.online
        .move_uci("LiveGame", "g1f3", Some(2))
        .await
        .expect("the next move does not wait for the lost answer");
    assert!(next.elapsed() < Duration::from_secs(1));
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(game.site.asked(MOVE), 1);
    assert_eq!(game.site.moves.lock().unwrap().len(), 3);
    game.online.close();
}

#[tokio::test(start_paused = true)]
async fn a_move_in_flight_that_never_arrived_can_be_played_again_by_hand() {
    let computer = computer!();
    let game = playing(&computer).await;
    *game.site.next_move.lock().unwrap() = MoveSent::NeverReceived;
    game.site.connections_die();
    computer.joins(2);
    let failed = game.online.move_uci("LiveGame", "e2e4", Some(0)).await;
    assert!(failed.is_err());
    game.shown(0).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(game.site.asked(MOVE), 1, "KChess never sends it again");
    game.online
        .move_uci("LiveGame", "e2e4", Some(0))
        .await
        .expect("the player can");
    game.shown(1).await;
    assert_eq!(game.site.moves.lock().unwrap().len(), 1);
    game.online.close();
}

#[tokio::test(start_paused = true)]
async fn a_healthy_stream_is_read_until_its_replacement_opens() {
    let computer = computer!();
    computer.kept.store(true, Ordering::SeqCst);
    let game = playing(&computer).await;
    game.site.unreachable.store(true, Ordering::SeqCst);
    computer.joins(2);
    tokio::time::sleep(Duration::from_secs(40)).await;
    let tried = game.streams();
    assert!(tried.1 > 1 && tried.1 <= 13, "{tried:?}");
    game.site.play("e2e4");
    game.shown(1).await;
    assert!(!game.reconnected());
    assert_eq!(game.site.healthy(GAME), 1, "the old one is still read");
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(game.streams(), tried, "and is no longer replaced");
    game.online.close();
}

#[tokio::test(start_paused = true)]
async fn a_network_that_keeps_changing_reopens_the_streams_ever_less_often() {
    let computer = computer!();
    let game = playing(&computer).await;
    let before = game.site.asked.lock().unwrap().len();
    for change in 0..20 {
        game.site.connections_die();
        computer.joins(2 + change % 2);
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    let (events, games) = game.streams();
    let asked = game.site.asked.lock().unwrap().len() - before;
    assert!(
        games <= 8 && events <= 8,
        "{events} and {games} streams: {:?}",
        game.site.asked.lock().unwrap()
    );
    assert!(asked <= 24, "{asked} requests in a minute");
    game.site.play("e2e4");
    game.shown(1).await;
    game.online.close();
}

#[tokio::test(start_paused = true)]
async fn an_open_seek_is_left_alone_when_the_network_changes() {
    let computer = computer!();
    computer.kept.store(true, Ordering::SeqCst);
    let site = Site::new();
    let host = Arc::new(Recording::default());
    *host.connectivity.lock().unwrap() = Some(Arc::clone(&computer.connectivity));
    let online = session_over(Arc::new(Wire(Arc::clone(&site))), &host, &[("Alice", true)]);
    online.start(&seek_options(None)).await.unwrap();
    until("the seek opens", || site.healthy("/api/board/seek") == 1).await;
    computer.joins(2);
    computer.sleeps(30);
    computer.connectivity.glance();
    until("the events are read anew", || site.asked(EVENTS) == 2).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(site.asked("/api/board/seek"), 1);
    assert_eq!(site.healthy("/api/board/seek"), 1);
    online.close();
}

#[tokio::test(start_paused = true)]
async fn a_move_after_a_takeback_is_not_taken_for_one_already_played() {
    let computer = computer!();
    let game = playing(&computer).await;
    game.site.play("e2e4");
    game.site.play("e7e5");
    computer.joins(2);
    until("the stream is read anew", || game.streams() == (2, 2)).await;
    game.shown(2).await;
    game.site.takes_back(2);
    game.shown(0).await;
    *game.site.next_move.lock().unwrap() = MoveSent::NeverReceived;
    game.site.connections_die();
    let sent = game.online.move_uci("LiveGame", "e2e4", Some(0)).await;
    assert!(sent.is_err(), "Lichess never got it");
    game.online.close();
}

#[tokio::test(start_paused = true)]
async fn a_late_line_of_the_old_stream_never_follows_the_new_ones() {
    let computer = computer!();
    let game = playing(&computer).await;
    game.site.play("e2e4");
    let late = game.site.state();
    *game.site.late_on_the_old_one.lock().unwrap() = Some(late);
    game.shown(1).await;
    game.site.moves.lock().unwrap().push("e7e5".into());
    computer.joins(2);
    game.shown(2).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    game.shown(2).await;
    let told = game.told_of_the_game();
    assert_eq!(told.last().unwrap()["type"], "gameFull", "{told:?}");
    game.online.close();
}

#[tokio::test(start_paused = true)]
async fn a_game_that_ends_while_its_stream_is_replaced_is_told_once() {
    let computer = computer!();
    let game = playing(&computer).await;
    game.site.play("e2e4");
    *game.site.opens_after.lock().unwrap() = Duration::from_secs(1);
    computer.joins(2);
    until("the replacement is asked for", || game.streams().1 == 2).await;
    game.site.ends("resign");
    until("the game is over", || game.finished()).await;
    let told = game.told_of_the_game();
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(game.told_of_the_game(), told, "and nothing more");
    let asked = game.streams();
    computer.joins(3);
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(game.streams().1, asked.1, "its stream is not opened again");
    assert!(game.finished());
    game.online.close();
}

#[tokio::test(start_paused = true)]
async fn a_resignation_under_way_at_the_change_is_sent_once_and_shown() {
    let computer = computer!();
    let game = playing(&computer).await;
    game.site.play("e2e4");
    game.shown(1).await;
    *game.site.next_move.lock().unwrap() = MoveSent::AnswerLost;
    game.site.connections_die();
    computer.joins(2);
    let online = game.online.clone();
    let began = tokio::time::Instant::now();
    let resigned =
        tokio::spawn(async move { online.action("LiveGame", OnlineAction::Resign).await });
    until("the game is over", || game.finished()).await;
    assert!(began.elapsed() < Duration::from_secs(3));
    let told = game.told_of_the_game();
    assert!(resigned.await.unwrap().is_err(), "its answer never came");
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(game.told_of_the_game(), told);
    assert_eq!(game.site.asked("/api/board/game/LiveGame/resign"), 1);
    game.online.close();
}

#[tokio::test(start_paused = true)]
async fn a_busy_lichess_is_asked_for_one_replacement_and_the_old_stream_goes_on() {
    let computer = computer!();
    computer.kept.store(true, Ordering::SeqCst);
    let game = playing(&computer).await;
    game.site.busy.store(true, Ordering::SeqCst);
    computer.joins(2);
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(game.streams().1, 2);
    assert_eq!(game.site.healthy(GAME), 1);
    let sent = tokio::time::Instant::now();
    game.online
        .move_uci("LiveGame", "e2e4", Some(0))
        .await
        .unwrap();
    assert!(sent.elapsed() < Duration::from_secs(1), "moves go on");
    game.shown(1).await;
    assert!(!game.reconnected());
    game.online.close();
}

#[tokio::test(start_paused = true)]
async fn a_computer_too_busy_to_look_in_time_only_opens_one_more_stream() {
    let computer = computer!(true);
    computer.kept.store(true, Ordering::SeqCst);
    let game = playing(&computer).await;
    tokio::time::advance(GLANCE + Duration::from_secs(8)).await;
    until("a new stream", || game.streams() == (2, 2)).await;
    game.site.play("e2e4");
    game.shown(1).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(game.streams(), (2, 2));
    assert!(!game.reconnected());
    game.online.close();
}
