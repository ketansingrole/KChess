use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use kchess_testkit::{Request, ndjson as ndjson_lines};
use serde_json::{Value, json};

mod account;
mod archives;
mod bench;
mod board;
mod broadcasts;
mod engines;
mod players;
mod showcase;
mod social;
mod studies;
mod teams;
mod tournaments;
mod watch;

pub use archives::{MASTER_GAMES, MASTER_MONTH, STANDARD_MONTHS, TCEC_GAME};
pub use bench::{BENCH_USERNAME, LINE_MOVE_EVERY, Script, bench};
pub use broadcasts::{
    BROADCAST_BOARD, BROADCAST_CREATOR, BROADCAST_PLAYER, BROADCAST_ROUNDS, BROADCAST_TOUR,
    OFFICIAL_TOUR,
};
pub use players::{FIDE_PLAYER, SCOUTED, SCOUTED_GAMES};
pub use showcase::set_up;
pub use social::{LINKED_GAME, LINKED_PUZZLE, RACE, REPLAYED, RIVAL, TRAINED_THEME};
pub use studies::{OWN_STUDIES, STUDY, STUDY_CHAPTER, VARIANT_STUDY};
pub use teams::{HOPEFUL, MEMBERS, OPEN_TEAM, QUIET_TEAM, TEAM};
pub use tournaments::{ARENA, BATTLE, DONE_ARENA, ORGANISER, SWISS, SWISS_TRF};
pub use watch::{
    FOLLOWED_GAME, FOLLOWED_PAIR, IDLE_PLAYER, MORE_GAMES, SIMUL_GAME, SIMUL_HOST, STREAMED_GAME,
    STREAMER, THINKING_GAME, TV_ATOMIC, TV_BLITZ, TV_BULLET, TV_CLASSICAL, TV_FEATURED, TV_RAPID,
    WATCHED_GAME, WATCHED_PLAYER,
};

use account::{account, own_account, public_accounts};
use archives::public_archives;
use board::{own_challenges, own_games, summary};
use broadcasts::{broadcast_write, public_broadcasts};
use engines::{engine_host, external_engines};
use players::{public_players, public_rankings};
use showcase::{showcase_account, showcase_games, showcase_history};
use social::{public_games, social_signed};
use studies::own_studies;
use teams::team_signed;
use tournaments::{bulk_pairings, organiser_write, public_events};

const OPPONENT: &str = "Opponent";
const GAME: &str = "E2eGame1";
pub const GAME_LINK: &str = "E2eLink1";
pub const CORRESPONDENCE_GAME: &str = "E2eCorr1";
const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

const KEEP_ALIVE: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Session {
    pub username: String,
    pub streams: usize,
    pub listening: usize,
    pub revoked: bool,
    pub old_login: bool,
    pub game: bool,
    pub correspondence_turn: bool,
    pub correspondence_moves: String,
    pub elsewhere: bool,
    pub showcase: bool,
    pub board_refused: bool,
    pub refusals: usize,
    pub board_streams: usize,
    pub moves: Vec<String>,
    pub variant: Option<&'static str>,
    pub tournament: Option<&'static str>,
    pub berserked: bool,
    pub ai: Option<u8>,
    pub correspondence: bool,
    pub finished: Option<&'static str>,
    pub winner: Option<&'static str>,
    pub draw_offered: bool,
    pub takeback_offered: bool,
    pub chat: Vec<(String, String)>,
    pub writes: Vec<String>,
    pub bookmarks: Option<Vec<String>>,
    pub notes: Vec<Value>,
    pub events: Vec<Value>,
    pub inbox: Vec<Value>,
    pub hold_games: bool,
    pub hold_study_deletes: bool,
    pub synced: Vec<Value>,
    pub hold_playing: bool,
    pub fail_check: bool,
    pub checked: bool,
    pub hold_solves: bool,
    pub engines: Vec<Value>,
    pub teams: bool,
    pub joined_teams: Vec<String>,
    pub requested_teams: Vec<String>,
    pub kid: bool,
    pub bulks: Vec<Value>,
    pub studies_edited: u32,
    pub autoplay: Option<&'static [&'static str]>,
    version: usize,
}

impl Session {
    pub fn changed(&mut self) {
        self.version += 1;
    }
}

#[derive(Clone)]
pub struct Handle(Arc<Mutex<Session>>);

impl Handle {
    pub fn lock(&self) -> MutexGuard<'_, Session> {
        kchess_host::lock(&self.0)
    }

    pub fn start_game(&self) {
        let mut session = self.lock();
        session.game = true;
        session
            .events
            .push(json!({ "type": "gameStart", "game": summary(false, None) }));
        session.changed();
    }

    pub fn say(&self, user: &str, text: &str) {
        let mut session = self.lock();
        session.chat.push((user.to_string(), text.to_string()));
    }
}

pub struct Lichess {
    http: kchess_testkit::Server,
    stand: Arc<Stand>,
}

struct Stand {
    next: AtomicUsize,
    sessions: Mutex<HashMap<String, Handle>>,
    played: Mutex<HashMap<String, u64>>,
    every_scope: String,
    unknown: Mutex<BTreeSet<String>>,
    batches_drawn: AtomicUsize,
    puzzles_drawn: AtomicUsize,
    tv_line: Mutex<Option<&'static [(&'static str, &'static str)]>>,
}

impl Lichess {
    pub fn start(every_scope: &[&str]) -> std::io::Result<Lichess> {
        let stand = Arc::new(Stand {
            next: AtomicUsize::new(0),
            sessions: Mutex::new(HashMap::new()),
            played: Mutex::new(HashMap::new()),
            every_scope: every_scope.join(","),
            unknown: Mutex::new(BTreeSet::new()),
            batches_drawn: AtomicUsize::new(0),
            puzzles_drawn: AtomicUsize::new(0),
            tv_line: Mutex::new(None),
        });
        let serving = Arc::clone(&stand);
        let http =
            kchess_testkit::Server::start(move |request, out| serve(&serving, request, out))?;
        Ok(Lichess { http, stand })
    }

    pub fn base(&self) -> &str {
        self.http.base()
    }

    pub fn play(&self, name: &str, seconds: u64) {
        *kchess_host::lock(&self.stand.played)
            .entry(name.to_lowercase())
            .or_default() += seconds;
    }

    pub fn session(&self, username: &str, game: bool) -> (String, Handle) {
        let code = self.stand.next.fetch_add(1, Ordering::SeqCst).to_string();
        let session = Handle(Arc::new(Mutex::new(Session {
            username: username.to_string(),
            game,
            ..Session::default()
        })));
        kchess_host::lock(&self.stand.sessions).insert(code.clone(), session.clone());
        (code, session)
    }

    pub fn unknown(&self) -> Vec<String> {
        kchess_host::lock(&self.stand.unknown)
            .iter()
            .cloned()
            .collect()
    }
}

#[allow(
    clippy::expect_used,
    reason = "a test's step: a login the core cannot finish fails the test"
)]
pub fn return_from_login(url: &str, code: &str) {
    let query = url.split_once('?').map_or("", |(_, query)| query);
    let param = |name: &str| {
        query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == name).then(|| value.replace("%3A", ":").replace("%2F", "/"))
        })
    };
    let redirect = param("redirect_uri").expect("the login's redirect");
    let state = param("state").expect("the login's state");
    let rest = redirect.trim_start_matches("http://");
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let mut socket = TcpStream::connect(host).expect("the core's callback");
    write!(
        socket,
        "GET /{path}?code={code}&state={state} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .expect("the callback is written");
    let mut response = Vec::new();
    let mut chunk = [0u8; 1024];
    while !response_complete(&response) {
        match socket.read(&mut chunk) {
            Ok(read) if read > 0 => response.extend_from_slice(&chunk[..read]),
            _ => break,
        }
    }
}

fn response_complete(response: &[u8]) -> bool {
    let Some(end) = response.windows(4).position(|window| window == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&response[..end]);
    let length = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    response.len() >= end + 4 + length
}

fn login(request: &Request) -> Option<String> {
    request
        .header("authorization")?
        .strip_prefix("Bearer lip_e2e_")
        .map(str::to_string)
}

fn serve(stand: &Stand, request: Request, out: &mut TcpStream) -> std::io::Result<()> {
    if let Some(answer) = token(&request, out) {
        return answer;
    }
    if let Some(answer) = engine_host(out, &request) {
        return answer;
    }
    let session = login(&request).and_then(|login| {
        let sessions = kchess_host::lock(&stand.sessions);
        sessions.get(&login).cloned()
    });
    if let Some(answer) = public_accounts(stand, &request, out)
        .or_else(|| public_players(&request, session.as_ref(), out))
        .or_else(|| public_rankings(stand, &request, session.as_ref(), out))
        .or_else(|| public_games(stand, &request, out))
        .or_else(|| public_archives(stand, &request, session.as_ref(), out))
        .or_else(|| public_broadcasts(&request, out))
        .or_else(|| public_events(&request, out))
    {
        return answer;
    }
    let Some(session) = session else {
        stand.unknown_path(&request);
        return Ok(());
    };
    signed_in(stand, &request, &session, out)
}

fn token(request: &Request, out: &mut TcpStream) -> Option<std::io::Result<()>> {
    if (request.method.as_str(), request.path()) == ("POST", "/api/token") {
        let code = request
            .body
            .split('&')
            .find_map(|pair| pair.strip_prefix("code="))
            .unwrap_or_default();
        return Some(reply(
            out,
            &json!({ "token_type": "Bearer", "access_token": format!("lip_e2e_{code}"), "expires_in": 31_536_000 }),
        ));
    }
    None
}

fn signed_in(
    stand: &Stand,
    request: &Request,
    session: &Handle,
    out: &mut TcpStream,
) -> std::io::Result<()> {
    if session.lock().revoked {
        return unauthorized(out);
    }
    if let Some(answer) = external_engines(out, request, session) {
        return answer;
    }
    if let Some(answer) = bulk_pairings(stand, out, request, session) {
        return answer;
    }
    let path = request.path();
    if session.lock().showcase {
        let username = session.lock().username.clone();
        let name = username.to_lowercase();
        let user = format!("/api/user/{name}");
        if path == "/api/account" || path.to_lowercase() == user {
            return reply(out, &showcase_account(&username));
        }
        if path.to_lowercase() == format!("{user}/rating-history") {
            return reply(out, &showcase_history());
        }
        if path.to_lowercase() == format!("/api/games/user/{name}") {
            let mut games = showcase_games(&username);
            games.extend(session.lock().synced.clone());
            return ndjson_lines(out, &games);
        }
    }
    if path == format!("/api/puzzle/batch/{TRAINED_THEME}") {
        if request.method == "POST" {
            while session.lock().hold_solves {
                std::thread::sleep(Duration::from_millis(5));
            }
            let sent: Value = serde_json::from_str(&request.body).unwrap_or_default();
            let id = sent["solutions"][0]["id"].clone();
            return reply(
                out,
                &json!({ "rounds": [{ "id": id, "win": true, "ratingDiff": 7 }] }),
            );
        }
        let drawn = stand.batches_drawn.fetch_add(1, Ordering::Relaxed);
        return reply(
            out,
            &json!({
                "puzzles": [{
                    "game": { "id": LINKED_GAME },
                    "puzzle": {
                        "id": format!("KcRa{drawn}"),
                        "fen": "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4",
                        "lastMove": "g8f6",
                        "solution": ["h5f7"],
                        "rating": 1100,
                        "themes": [TRAINED_THEME],
                    },
                }],
                "glicko": { "rating": 1500.0, "deviation": 60.0 },
            }),
        );
    }
    if let Some(answered) = own_studies(session, request.method.as_str(), path, out) {
        return answered;
    }
    let own = format!("/api/user/{}", session.lock().username.to_lowercase());
    if request.method == "GET" && path.to_lowercase() == own {
        let username = session.lock().username.clone();
        return reply(out, &account(&username));
    }
    if request.method == "GET" && path.to_lowercase() == format!("{own}/rating-history") {
        return reply(out, &json!([]));
    }
    if let Some(answer) = own_games(request, session, out)
        .or_else(|| own_challenges(request, session, out))
        .or_else(|| own_account(request, session, out))
    {
        return answer;
    }
    social_signed(session, request, out)
        .or_else(|| organiser_write(session, request, out))
        .or_else(|| team_signed(session, request, out))
        .or_else(|| broadcast_write(session, request, out))
        .unwrap_or_else(|| {
            stand.unknown_path(request);
            not_found(out)
        })
}

fn reply(out: &mut TcpStream, body: &Value) -> std::io::Result<()> {
    kchess_testkit::json(out, 200, body)
}

fn refuse(out: &mut TcpStream, body: &Value) -> std::io::Result<()> {
    kchess_testkit::json(out, 400, body)
}

fn unauthorized(out: &mut TcpStream) -> std::io::Result<()> {
    kchess_testkit::json(out, 401, &json!({ "error": "No such token" }))
}

impl Stand {
    fn unknown_path(&self, request: &Request) {
        kchess_host::lock(&self.unknown).insert(format!("{} {}", request.method, request.path()));
    }
}

fn not_found(out: &mut TcpStream) -> std::io::Result<()> {
    kchess_testkit::json(out, 404, &json!({ "error": "Not found" }))
}

fn pgn(out: &mut TcpStream, body: &str) -> std::io::Result<()> {
    kchess_testkit::respond(out, 200, "application/x-chess-pgn", body.as_bytes())
}

fn ndjson(out: &mut TcpStream) -> std::io::Result<()> {
    ndjson_lines(out, &[])
}

fn stream(
    out: &mut TcpStream,
    first: Vec<Value>,
    open: impl Fn() -> bool,
    next: impl FnMut(usize) -> Option<Value>,
) -> std::io::Result<()> {
    kchess_testkit::ndjson_stream(out, first, KEEP_ALIVE, open, next)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

#[cfg(test)]
mod tests;
