#![allow(dead_code)]

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use bytes::Bytes;
use futures_util::stream;
use kchess_core::net::{Answer, NetError, Transport, answer};
use kchess_testkit::random::Rng;
use serde_json::{Value, json};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Position};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;

#[path = "lichess_sim_chat.rs"]
pub mod chat;
#[path = "lichess_sim_teams.rs"]
pub mod teams;
#[path = "lichess_sim_tv.rs"]
pub mod tv;

pub const ORIGIN: &str = "http://lichess.test";
const HEARTBEAT: Duration = Duration::from_secs(6);
const DAYS: u32 = 3;
pub const BULK_SCRIPT: [&str; 7] = ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"];
pub const CORRESPONDENCE_PAUSE: Duration = Duration::from_secs(10);

type Chunk = Result<Bytes, std::io::Error>;

#[derive(Clone, Debug)]
pub struct Faults {
    pub latency: Duration,
    pub think: Duration,
    pub split_line: u32,
    pub drop_stream: u32,
    pub stall_stream: u32,
    pub lose_move: u32,
    pub lose_answer: u32,
    pub fail_answer: u32,
    pub throttle: u32,
    pub unavailable: u32,
    pub phone: u32,
    pub accept: u32,
}

impl Faults {
    pub fn drawn(rng: &mut Rng) -> Faults {
        Faults {
            latency: Duration::from_millis(rng.below(1_500) as u64),
            think: Duration::from_millis(rng.below(4_000) as u64),
            split_line: rng.below(50) as u32,
            drop_stream: rng.below(30) as u32,
            stall_stream: rng.below(10) as u32,
            lose_move: rng.below(15) as u32,
            lose_answer: rng.below(30) as u32,
            fail_answer: rng.below(15) as u32,
            throttle: rng.below(15) as u32,
            unavailable: rng.below(20) as u32,
            phone: rng.below(60) as u32,
            accept: 30 + rng.below(60) as u32,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Seen {
    pub method: String,
    pub path: String,
    pub at: Instant,
    pub status: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MoveFate {
    Played,
    PlayedUnanswered,
    PlayedFailed,
    NeverArrived,
    Throttled,
    Refused,
}

impl MoveFate {
    pub fn played(self) -> bool {
        matches!(
            self,
            MoveFate::Played | MoveFate::PlayedUnanswered | MoveFate::PlayedFailed
        )
    }
}

#[derive(Clone, Debug)]
pub struct Sent {
    pub game: String,
    pub uci: String,
    pub ply: usize,
    pub fate: MoveFate,
    pub at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Speed {
    Rapid,
    Correspondence,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Standing {
    Open,
    Accepted,
    Declined,
    Canceled,
}

#[derive(Clone, Debug)]
pub struct Challenge {
    pub id: String,
    pub incoming: bool,
    pub speed: Speed,
    pub standing: Standing,
    script: Vec<&'static str>,
}

struct Open {
    sender: UnboundedSender<Chunk>,
    silent: Arc<AtomicBool>,
}

impl Open {
    fn new() -> (Open, UnboundedReceiver<Chunk>) {
        Open::with_keepalive(true)
    }

    fn quiet() -> (Open, UnboundedReceiver<Chunk>) {
        Open::with_keepalive(false)
    }

    fn with_keepalive(keepalive: bool) -> (Open, UnboundedReceiver<Chunk>) {
        let (sender, receiver) = unbounded_channel();
        let silent = Arc::new(AtomicBool::new(!keepalive));
        let (beating, quiet) = (sender.downgrade(), Arc::clone(&silent));
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(HEARTBEAT).await;
                let Some(sender) = beating.upgrade() else {
                    return;
                };
                if quiet.load(Ordering::SeqCst) {
                    continue;
                }
                if sender.send(Ok(Bytes::from_static(b"\n"))).is_err() {
                    return;
                }
            }
        });
        (Open { sender, silent }, receiver)
    }
}

enum Next {
    Stays,
    Drops,
    FallsSilent,
}

struct Game {
    speed: Speed,
    script: Vec<&'static str>,
    played: usize,
    over: bool,
    aborted: bool,
    tournament: Option<(Kind, String)>,
    simul: bool,
    bot: bool,
    streams: Vec<Open>,
    chat: chat::Chat,
}

impl Game {
    fn new(speed: Speed, script: Vec<&'static str>) -> Game {
        Game {
            speed,
            script,
            played: 0,
            over: false,
            aborted: false,
            tournament: None,
            simul: false,
            bot: false,
            streams: Vec::new(),
            chat: chat::Chat::default(),
        }
    }

    fn players_talk(&self) -> bool {
        self.tournament.is_none() && !self.simul
    }

    fn bob_chats(&self) -> bool {
        self.players_talk() && !self.bot
    }

    fn won_by_alice(&self) -> bool {
        self.over && !self.aborted
    }

    fn placement(&self) -> String {
        let mut position = Chess::default();
        for uci in &self.script[..self.played] {
            let played = UciMove::from_ascii(uci.as_bytes())
                .ok()
                .and_then(|uci| uci.to_move(&position).ok())
                .expect("the script is legal");
            position.play_unchecked(played);
        }
        position.board().to_string()
    }

    fn speed_name(&self) -> &'static str {
        match self.speed {
            Speed::Rapid => "rapid",
            Speed::Correspondence => "correspondence",
        }
    }

    fn state(&self) -> Value {
        let moves = self.script[..self.played].join(" ");
        let mut state = json!({ "type": "gameState", "moves": moves, "wtime": 600000,
                                "btime": 600000, "winc": 0, "binc": 0, "status": "started" });
        if self.aborted {
            state["status"] = json!("aborted");
        } else if self.over {
            state["status"] = json!("mate");
            state["winner"] = json!("white");
        }
        state
    }

    fn full(&self, id: &str) -> Value {
        let mut full = json!({
            "type": "gameFull",
            "id": id,
            "rated": false,
            "variant": { "key": "standard", "name": "Standard" },
            "speed": self.speed_name(),
            "white": { "id": "alice", "name": "Alice", "rating": 1500 },
            "black": { "id": "bob", "name": "Bob", "rating": 1500 },
            "initialFen": "startpos",
            "state": self.state(),
        });
        if self.bot {
            full["black"]["title"] = json!("BOT");
        }
        match self.speed {
            Speed::Rapid => full["clock"] = json!({ "initial": 600000, "increment": 0 }),
            Speed::Correspondence => full["daysPerTurn"] = json!(DAYS),
        }
        full
    }

    fn reference(&self, id: &str) -> Value {
        let mut game = json!({ "gameId": id, "id": id, "speed": self.speed_name(),
                               "color": "white", "fen": self.placement(),
                               "compat": { "board": true, "bot": false } });
        if self.aborted {
            game["status"] = json!({ "id": 25, "name": "aborted" });
        } else if self.over {
            game["status"] = json!({ "id": 30, "name": "mate" });
            game["winner"] = json!("white");
        }
        match &self.tournament {
            Some((Kind::Arena { .. }, id)) => game["tournamentId"] = json!(id),
            Some((Kind::Swiss { .. }, id)) => game["swissId"] = json!(id),
            None => {}
        }
        if self.simul {
            game["source"] = json!("simul");
        }
        game
    }

    fn playing(&self, id: &str) -> Value {
        let mut playing = json!({ "gameId": id, "fullId": id, "color": "white",
                "fen": self.placement(), "isMyTurn": self.played.is_multiple_of(2),
                "speed": self.speed_name(), "perf": self.speed_name(), "rated": false,
                "variant": { "key": "standard" }, "secondsLeft": 259200,
                "opponent": { "id": "bob", "username": "Bob" },
                "compat": { "board": true, "bot": false } });
        match &self.tournament {
            Some((Kind::Arena { .. }, id)) => playing["tournamentId"] = json!(id),
            Some((Kind::Swiss { .. }, id)) => playing["swissId"] = json!(id),
            None => {}
        }
        playing
    }
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Arena { length: Duration },
    Swiss { rounds: usize, interval: Duration },
}

#[derive(Clone, Debug)]
pub struct Bulk {
    pub id: String,
    pub players: Vec<(String, String)>,
    pub games: Vec<String>,
    pub pair_at: i64,
    pub start_clocks_at: Option<i64>,
    pub scheduled_at: i64,
    pub paired_at: Option<i64>,
    pub cancelled: bool,
    pub clocks_started: bool,
}

impl Bulk {
    fn json(&self) -> Value {
        let games: Vec<Value> = self
            .players
            .iter()
            .zip(&self.games)
            .map(|((white, black), id)| json!({ "id": id, "white": white, "black": black }))
            .collect();
        let mut bulk = json!({ "id": self.id, "games": games, "variant": "standard",
                               "clock": { "limit": 600, "increment": 0 }, "rated": false,
                               "pairAt": self.pair_at, "scheduledAt": self.scheduled_at });
        if let Some(at) = self.paired_at {
            bulk["pairedAt"] = json!(at);
        }
        if let Some(at) = self.start_clocks_at {
            bulk["startClocksAt"] = json!(at);
        }
        bulk
    }
}

struct Board {
    id: String,
    opponent: String,
    script: Vec<&'static str>,
    played: usize,
    over: bool,
    streams: Vec<Open>,
}

impl Board {
    fn position(&self, ply: usize) -> String {
        positions(&self.script)[ply].clone()
    }

    fn winner(&self) -> Option<&'static str> {
        let white_moved_last = !self.played.is_multiple_of(2);
        self.over
            .then_some(if white_moved_last { "white" } else { "black" })
    }

    fn description(&self, host: &str) -> Value {
        let (status, id) = if self.over {
            ("mate", 30)
        } else {
            ("started", 20)
        };
        let mut game = json!({
            "id": self.id, "variant": { "key": "standard", "name": "Standard" },
            "speed": "rapid", "perf": "rapid", "rated": false, "source": "simul",
            "initialFen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "fen": full_fen(&self.script[..self.played]), "turns": self.played,
            "player": if self.played.is_multiple_of(2) { "white" } else { "black" },
            "status": { "id": id, "name": status },
            "players": {
                "white": { "user": { "name": host, "id": host.to_lowercase() }, "rating": 2400 },
                "black": { "user": { "name": self.opponent, "id": self.opponent.to_lowercase() },
                           "rating": 1500 }
            }
        });
        if self.played > 0 {
            game["lastMove"] = json!(self.script[self.played - 1]);
        }
        if let Some(winner) = self.winner() {
            game["winner"] = json!(winner);
        }
        game
    }
}

fn positions(script: &[&str]) -> Vec<String> {
    let mut position = Chess::default();
    let mut all = vec![format!("{} w", position.board())];
    for uci in script {
        let played = UciMove::from_ascii(uci.as_bytes())
            .ok()
            .and_then(|uci| uci.to_move(&position).ok())
            .expect("the script is legal");
        position.play_unchecked(played);
        let side = if position.turn() == shakmaty::Color::White {
            "w"
        } else {
            "b"
        };
        all.push(format!("{} {side}", position.board()));
    }
    all
}

fn full_fen(moves: &[&str]) -> String {
    let mut position = Chess::default();
    for uci in moves {
        let played = UciMove::from_ascii(uci.as_bytes())
            .ok()
            .and_then(|uci| uci.to_move(&position).ok())
            .expect("the script is legal");
        position.play_unchecked(played);
    }
    shakmaty::fen::Fen::from_position(&position, shakmaty::EnPassantMode::Legal).to_string()
}

struct Simul {
    id: String,
    host: String,
    starts: Instant,
    started: bool,
    finished: bool,
    applicants: usize,
    boards: Vec<Board>,
    focus: usize,
}

impl Simul {
    fn json(&self) -> Value {
        let mut host = json!({ "id": self.host.to_lowercase(), "name": self.host,
                               "rating": 2400, "title": "FM" });
        if self.started && !self.finished {
            host["gameId"] = json!(self.boards[self.focus].id);
        }
        json!({ "id": self.id, "host": host, "name": self.host,
                "fullName": format!("{} simul", self.host),
                "variants": [{ "key": "standard", "icon": "#", "name": "Standard" }],
                "isCreated": !self.started, "isRunning": self.started && !self.finished,
                "isFinished": self.finished, "text": "",
                "nbApplicants": if self.started { 0 } else { self.applicants },
                "nbPairings": if self.started { self.boards.len() } else { 0 } })
    }
}

#[derive(Clone, Debug)]
pub struct SimulBoard {
    pub id: String,
    pub positions: Vec<String>,
    pub played: usize,
    pub over: bool,
    pub winner: Option<&'static str>,
}

struct Event {
    id: String,
    kind: Kind,
    script: Vec<&'static str>,
    ends: Option<Instant>,
    round: usize,
    rested_from: Option<Instant>,
    joined: bool,
    paused: bool,
    finished: bool,
    games: Vec<String>,
    log: Vec<(&'static str, Instant)>,
    battle: Option<Battle>,
    team: Option<String>,
    field: Vec<SwissPlayer>,
}

#[derive(Clone, Debug)]
pub struct SwissPlayer {
    pub name: String,
    pub points: f64,
    pub tie_break: f64,
    pub rating: u32,
    pub title: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Battle {
    pub teams: Vec<(String, String, Option<String>)>,
    pub alices: Vec<String>,
    pub joined_with: Option<String>,
    pub others: Vec<(String, String, u64)>,
}

const BATTLE_LEADERS: usize = 5;

pub fn battle_title(score: u64) -> Option<&'static str> {
    (score >= 25).then_some("FM")
}

pub type Leaders = Vec<(String, u64)>;

pub type TeamPlace = (u64, String, u64, Leaders);

impl Battle {
    fn standings(&self, alice: u64) -> Vec<TeamPlace> {
        let mut places: Vec<(String, u64, Leaders)> = self
            .teams
            .iter()
            .map(|(team, _, _)| {
                let mut players: Vec<(String, u64)> = self
                    .others
                    .iter()
                    .filter(|(of, _, _)| of == team)
                    .map(|(_, name, score)| (name.clone(), *score))
                    .collect();
                if self.joined_with.as_ref() == Some(team) {
                    players.push(("Alice".to_string(), alice));
                }
                players.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                players.truncate(BATTLE_LEADERS);
                let score = players.iter().map(|(_, score)| score).sum();
                (team.clone(), score, players)
            })
            .collect();
        places.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        places
            .into_iter()
            .enumerate()
            .map(|(at, (team, score, players))| (at as u64 + 1, team, score, players))
            .collect()
    }
}

impl Event {
    fn new(id: &str, kind: Kind, script: Vec<&'static str>) -> Event {
        Event {
            id: id.to_string(),
            kind,
            script,
            ends: None,
            round: 0,
            rested_from: None,
            joined: false,
            paused: false,
            finished: false,
            games: Vec::new(),
            log: Vec::new(),
            battle: None,
            team: None,
            field: Vec::new(),
        }
    }

    fn path(&self) -> &'static str {
        match self.kind {
            Kind::Arena { .. } => "tournament",
            Kind::Swiss { .. } => "swiss",
        }
    }

    fn arena_score(&self, games: &BTreeMap<String, Game>) -> u64 {
        let (mut score, mut wins) = (0, 0);
        for game in self.games.iter().filter_map(|id| games.get(id)) {
            if !game.over {
                continue;
            }
            let fire = if wins >= 2 { 2 } else { 1 };
            if game.won_by_alice() {
                score += 2 * fire;
                wins += 1;
            } else {
                wins = 0;
            }
        }
        score
    }

    fn busy(&self, games: &BTreeMap<String, Game>) -> bool {
        self.games
            .last()
            .is_some_and(|id| games.get(id).is_some_and(|game| !game.over))
    }

    fn detail(&self, games: &BTreeMap<String, Game>, member: bool) -> Value {
        match self.kind {
            Kind::Arena { length } => self.arena_detail(games, length, member),
            Kind::Swiss { rounds, interval } => self.swiss_detail(rounds, interval),
        }
    }

    fn arena_detail(
        &self,
        games: &BTreeMap<String, Game>,
        length: Duration,
        member: bool,
    ) -> Value {
        let mut detail = json!({
            "id": self.id, "fullName": "Simulated Rapid Arena",
            "clock": { "limit": 600, "increment": 0 }, "variant": "standard", "rated": false,
            "nbPlayers": 2, "startsAt": "2026-12-01T18:00:00Z", "isFinished": self.finished,
            "secondsToStart": 0, "berserkable": true, "standing": { "page": 1, "players": [] }
        });
        if let Some(ends) = self.ends {
            let wall = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("a clock after 1970");
            let left = ends.saturating_duration_since(Instant::now()) + Duration::from_secs(60);
            let minutes = length.as_secs() / 60 + 1;
            let starts = (wall + left).as_millis() as i64 - minutes as i64 * 60_000;
            detail["minutes"] = json!(minutes);
            detail["startsAt"] = json!(kchess_domain::calendar::iso_millis(starts));
        }
        if let Some(team) = &self.team {
            let accepted = member || self.joined;
            let verdict = if accepted {
                "ok".to_string()
            } else {
                format!("You are not in the team {team}")
            };
            detail["verdicts"] = json!({
                "list": [{ "condition": format!("Must be in team {team}"), "verdict": verdict }],
                "accepted": accepted,
            });
        }
        if let Some(battle) = &self.battle {
            let teams: serde_json::Map<String, Value> = battle
                .teams
                .iter()
                .map(|(id, name, flair)| (id.clone(), json!([name, flair])))
                .collect();
            detail["teamBattle"] = json!({ "teams": teams, "nbLeaders": 5,
                                           "joinWith": battle.alices });
        }
        if self.joined {
            let playing = self
                .games
                .last()
                .filter(|id| games.get(*id).is_some_and(|game| !game.over));
            detail["me"] = json!({ "rank": 1, "withdraw": self.paused });
            if let Some(id) = playing {
                detail["me"]["gameId"] = json!(id);
            }
        }
        detail
    }

    fn swiss_results(&self, games: &BTreeMap<String, Game>) -> Vec<Value> {
        let won = self
            .games
            .iter()
            .filter_map(|id| games.get(id))
            .filter(|game| game.won_by_alice())
            .count() as f64;
        let mut players = self.field.clone();
        players.push(SwissPlayer {
            name: "Alice".into(),
            points: won,
            tie_break: 0.0,
            rating: 1500,
            title: None,
        });
        players.push(SwissPlayer {
            name: "Bob".into(),
            points: 0.0,
            tie_break: 0.0,
            rating: 1500,
            title: None,
        });
        players.sort_by(|a, b| {
            b.points
                .total_cmp(&a.points)
                .then(b.tie_break.total_cmp(&a.tie_break))
                .then_with(|| a.name.cmp(&b.name))
        });
        players
            .into_iter()
            .enumerate()
            .map(|(at, player)| {
                let mut line = json!({ "rank": at + 1, "points": player.points,
                                       "tieBreak": player.tie_break, "rating": player.rating,
                                       "username": player.name });
                if let Some(title) = &player.title {
                    line["title"] = json!(title);
                }
                if player.name == "Alice" && self.paused {
                    line["absent"] = json!(true);
                }
                line
            })
            .collect()
    }

    fn swiss_detail(&self, rounds: usize, interval: Duration) -> Value {
        let status = if self.finished {
            "finished"
        } else if self.round > 0 {
            "started"
        } else {
            "created"
        };
        let mut detail = json!({
            "id": self.id, "name": "Simulated Rapid Swiss", "status": status,
            "variant": "standard", "rated": false, "clock": { "limit": 600, "increment": 0 },
            "round": self.round, "nbRounds": rounds, "nbPlayers": 2,
            "startsAt": "2026-12-01T18:00:00Z"
        });
        if let Some(from) = self
            .rested_from
            .filter(|_| !self.finished && self.round < rounds)
        {
            let left = (from + interval).saturating_duration_since(Instant::now());
            detail["nextRound"] = json!({ "in": left.as_secs() });
        }
        detail
    }
}

struct World {
    rng: Rng,
    seed: u64,
    epoch: Instant,
    asked: BTreeMap<(String, String, Duration), u64>,
    faults: Faults,
    games: BTreeMap<String, Game>,
    challenges: BTreeMap<String, Challenge>,
    event_streams: Vec<Open>,
    silent: Vec<Open>,
    seen: Vec<Seen>,
    moves: Vec<Sent>,
    phone_moves: Vec<(String, usize, Instant)>,
    answers: Vec<(String, &'static str, bool)>,
    outgoing_scripts: Vec<Vec<&'static str>>,
    event: Option<Event>,
    bulks: Vec<Bulk>,
    simul: Option<Simul>,
    teams: teams::Teams,
    tv: Option<tv::Tv>,
    tv_feeds: Vec<Open>,
    wall_epoch: i64,
    unknown: BTreeMap<String, usize>,
}

struct Turn<'a> {
    world: MutexGuard<'a, World>,
    rng: &'a mut Rng,
}

impl Deref for Turn<'_> {
    type Target = World;

    fn deref(&self) -> &World {
        &self.world
    }
}

impl DerefMut for Turn<'_> {
    fn deref_mut(&mut self) -> &mut World {
        &mut self.world
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        std::mem::swap(&mut self.world.rng, self.rng);
    }
}

#[derive(Clone)]
pub struct SimLichess {
    world: Arc<Mutex<World>>,
}

impl SimLichess {
    pub fn new(seed: u64) -> SimLichess {
        let mut rng = Rng::new(seed);
        let faults = Faults::drawn(&mut rng);
        SimLichess {
            world: Arc::new(Mutex::new(World {
                rng,
                seed,
                epoch: Instant::now(),
                asked: BTreeMap::new(),
                faults,
                games: BTreeMap::new(),
                challenges: BTreeMap::new(),
                event_streams: Vec::new(),
                silent: Vec::new(),
                seen: Vec::new(),
                moves: Vec::new(),
                phone_moves: Vec::new(),
                answers: Vec::new(),
                outgoing_scripts: Vec::new(),
                event: None,
                bulks: Vec::new(),
                simul: None,
                teams: teams::Teams::default(),
                tv: None,
                tv_feeds: Vec::new(),
                wall_epoch: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .expect("a clock after 1970")
                    .as_millis() as i64,
                unknown: BTreeMap::new(),
            })),
        }
    }

    pub fn with_game(self, id: &str, speed: Speed, script: Vec<&'static str>) -> SimLichess {
        self.world()
            .games
            .insert(id.to_string(), Game::new(speed, script));
        self
    }

    pub fn with_battle(
        self,
        teams: Vec<(String, String, Option<String>)>,
        alices: Vec<String>,
        others: Vec<(String, String, u64)>,
    ) -> SimLichess {
        if let Some(event) = self.world().event.as_mut() {
            event.battle = Some(Battle {
                teams,
                alices,
                joined_with: None,
                others,
            });
        }
        self
    }

    pub fn battle(&self) -> Option<Battle> {
        self.world()
            .event
            .as_ref()
            .and_then(|event| event.battle.clone())
    }

    pub fn battle_standings(&self) -> Vec<TeamPlace> {
        let world = self.world();
        world.event.as_ref().map_or_else(Vec::new, |event| {
            event.battle.as_ref().map_or_else(Vec::new, |battle| {
                battle.standings(event.arena_score(&world.games))
            })
        })
    }

    pub fn with_teams(self, teams: Vec<teams::Team>) -> SimLichess {
        self.world().teams.teams = teams;
        self
    }

    pub fn teams(&self) -> teams::Teams {
        self.world().teams.clone()
    }

    pub fn with_chat(self, id: &str) -> SimLichess {
        if let Some(game) = self.world().games.get_mut(id) {
            game.chat.chatty = true;
        }
        self
    }

    pub fn in_swiss(self, id: &str) -> SimLichess {
        let kind = Kind::Swiss {
            rounds: 1,
            interval: Duration::ZERO,
        };
        self.in_event(id, kind, "Swiss001")
    }

    pub fn in_arena(self, id: &str) -> SimLichess {
        let kind = Kind::Arena {
            length: Duration::from_secs(3_600),
        };
        self.in_event(id, kind, "Arena001")
    }

    pub fn against_bot(self, id: &str) -> SimLichess {
        if let Some(game) = self.world().games.get_mut(id) {
            game.bot = true;
        }
        self
    }

    pub fn in_simul(self, id: &str) -> SimLichess {
        if let Some(game) = self.world().games.get_mut(id) {
            game.simul = true;
        }
        self
    }

    fn in_event(self, id: &str, kind: Kind, event: &str) -> SimLichess {
        if let Some(game) = self.world().games.get_mut(id) {
            game.tournament = Some((kind, event.to_string()));
        }
        self
    }

    pub fn with_spectators(self, id: &str) -> SimLichess {
        const GALLERY: [&str; 3] = ["Carol", "Dave", "Erin"];
        let mut own = Rng::new(self.world().rng.next_u64());
        let gap = if own.chance(25) {
            Duration::from_millis(300)
        } else {
            CORRESPONDENCE_PAUSE
        };
        let (this, id) = (self.clone(), id.to_string());
        tokio::spawn(async move {
            let mut count = 0;
            loop {
                let wait = Duration::from_millis(own.below(gap.as_millis() as usize) as u64);
                tokio::time::sleep(wait).await;
                let mut world = this.turn(&mut own);
                if !world.games.get(&id).is_some_and(|game| !game.over) {
                    return;
                }
                let user = GALLERY[world.rng.below(GALLERY.len())];
                let lines = if world.rng.chance(20) {
                    1 + world.rng.below(3)
                } else {
                    1
                };
                for _ in 0..lines {
                    count += 1;
                    let text = format!("{user} watching, {count}");
                    world.say(&id, chat::SPECTATOR, user, &text);
                    if world.rng.chance(10) {
                        world.say(&id, chat::SPECTATOR, user, &text);
                    }
                }
            }
        });
        self
    }

    pub fn with_tv(self, channel: &str, scripts: Vec<Vec<&'static str>>) -> SimLichess {
        let games = scripts
            .into_iter()
            .enumerate()
            .map(|(at, script)| tv::TvGame::new(&format!("Tv{at:06}"), positions(&script), script))
            .collect();
        self.world().tv = Some(tv::Tv {
            channel: channel.to_string(),
            games,
            at: 0,
            done: false,
        });
        let mut own = Rng::new(self.world().rng.next_u64());
        let mut gallery = Rng::new(self.world().rng.next_u64());
        let this = self.clone();
        tokio::spawn(async move {
            let count = this.world().tv.as_ref().map_or(0, |tv| tv.games.len());
            for at in 0..count {
                if at > 0 {
                    let mut world = this.turn(&mut own);
                    let featured = {
                        let tv = world.tv.as_mut().expect("the channel");
                        tv.at = at;
                        tv.featured().featured()
                    };
                    world.tell_tv(&featured);
                }
                loop {
                    let think = {
                        let world = this.turn(&mut own);
                        if world.tv.as_ref().expect("the channel").featured().over() {
                            break;
                        }
                        let rng = &mut *world.rng;
                        if rng.chance(25) {
                            30_000 + rng.below(60_000)
                        } else {
                            1_000 + rng.below(7_000)
                        }
                    };
                    tokio::time::sleep(Duration::from_millis(think as u64)).await;
                    let mut world = this.turn(&mut own);
                    let moved = {
                        let tv = world.tv.as_mut().expect("the channel");
                        let game = &mut tv.games[at];
                        game.played += 1;
                        if game.over() {
                            game.chat.end();
                        }
                        game.moved()
                    };
                    world.tell_tv(&moved);
                }
                let rest = 5_000 + own.below(15_000);
                tokio::time::sleep(Duration::from_millis(rest as u64)).await;
            }
            if let Some(tv) = this.world().tv.as_mut() {
                tv.done = true;
            }
        });
        let this = self.clone();
        tokio::spawn(async move {
            const GALLERY: [&str; 3] = ["Carol", "Dave", "Erin"];
            let busy = gallery.chance(25);
            let mut count = 0;
            loop {
                let gap = if busy { 300 } else { 10_000 };
                tokio::time::sleep(Duration::from_millis(gallery.below(gap) as u64)).await;
                let mut world = this.turn(&mut gallery);
                let rng = &mut *world.rng;
                let user = GALLERY[rng.below(GALLERY.len())];
                let lines = if rng.chance(20) { 1 + rng.below(3) } else { 1 };
                let again: Vec<bool> = (0..lines).map(|_| rng.chance(10)).collect();
                let Some(tv) = world.tv.as_mut().filter(|tv| !tv.done) else {
                    return;
                };
                let game = &mut tv.games[tv.at];
                for again in again {
                    count += 1;
                    let text = format!("{user} on {}, {count}", game.id);
                    game.chat.say(chat::SPECTATOR, user, &text);
                    if again {
                        game.chat.say(chat::SPECTATOR, user, &text);
                    }
                }
            }
        });
        self
    }

    pub fn tv_done(&self) -> bool {
        self.world().tv.as_ref().is_none_or(|tv| tv.done)
    }

    pub fn tv_featured(&self) -> Option<String> {
        let world = self.world();
        world.tv.as_ref().map(|tv| tv.featured().id.clone())
    }

    pub fn tv_chat(&self, id: &str) -> Vec<(String, String)> {
        let world = self.world();
        world
            .tv
            .as_ref()
            .and_then(|tv| tv.game(id))
            .map_or_else(Vec::new, |game| game.chat.room(chat::SPECTATOR))
    }

    pub fn with_chat_history(self, id: &str, lines: &[(&'static str, &str, &str)]) -> SimLichess {
        {
            let mut world = self.world();
            for (room, user, text) in lines {
                world.say(id, room, user, text);
            }
        }
        self
    }

    pub fn chat(&self, id: &str, room: &str) -> (Vec<(String, String)>, usize) {
        let world = self.world();
        world.games.get(id).map_or((Vec::new(), 0), |game| {
            (game.chat.room(room), game.chat.said_while_on(room))
        })
    }

    pub fn chat_dropped(&self, id: &str) -> Vec<(String, String)> {
        let world = self.world();
        world
            .games
            .get(id)
            .map_or_else(Vec::new, |game| game.chat.dropped.clone())
    }

    pub fn with_outgoing(self, scripts: Vec<Vec<&'static str>>) -> SimLichess {
        self.world().outgoing_scripts = scripts;
        self
    }

    pub fn with_arena(self, id: &str, length: Duration, script: Vec<&'static str>) -> SimLichess {
        self.world().event = Some(Event::new(id, Kind::Arena { length }, script));
        self
    }

    pub fn with_swiss(
        self,
        id: &str,
        rounds: usize,
        interval: Duration,
        script: Vec<&'static str>,
    ) -> SimLichess {
        self.world().event = Some(Event::new(id, Kind::Swiss { rounds, interval }, script));
        self
    }

    pub fn with_event_team(self, team: &str) -> SimLichess {
        if let Some(event) = self.world().event.as_mut() {
            event.team = Some(team.to_string());
        }
        self
    }

    pub fn with_swiss_field(self, field: Vec<SwissPlayer>) -> SimLichess {
        if let Some(event) = self.world().event.as_mut() {
            event.field = field;
        }
        self
    }

    pub fn swiss_results(&self) -> Vec<Value> {
        let world = self.world();
        world
            .event
            .as_ref()
            .map_or_else(Vec::new, |event| event.swiss_results(&world.games))
    }

    pub fn event_joined(&self) -> bool {
        self.world()
            .event
            .as_ref()
            .is_some_and(|event| event.joined)
    }

    pub fn event_team(&self) -> Option<String> {
        self.world()
            .event
            .as_ref()
            .and_then(|event| event.team.clone())
    }

    pub fn in_team(&self, team: &str, user: &str) -> bool {
        let mut world = self.world();
        let now = world.wall_ms();
        world.teams.tick(now);
        world
            .teams
            .team(team)
            .is_some_and(|team| team.is_member(user))
    }

    pub fn event_pairs(&self) -> bool {
        self.world().event.as_ref().is_some_and(|event| {
            !event.finished
                && match event.kind {
                    Kind::Arena { .. } => event.ends.is_none_or(|ends| Instant::now() < ends),
                    Kind::Swiss { rounds, .. } => event.round < rounds,
                }
        })
    }

    pub fn event_games(&self) -> Vec<String> {
        self.world()
            .event
            .as_ref()
            .map_or_else(Vec::new, |event| event.games.clone())
    }

    pub fn event_finished(&self) -> bool {
        self.world()
            .event
            .as_ref()
            .is_some_and(|event| event.finished)
    }

    pub fn event_place(&self) -> (bool, bool) {
        self.world()
            .event
            .as_ref()
            .map_or((false, false), |event| (event.joined, event.paused))
    }

    pub fn event_log(&self) -> Vec<(&'static str, Instant)> {
        self.world()
            .event
            .as_ref()
            .map_or_else(Vec::new, |event| event.log.clone())
    }

    pub fn wall_ms(&self) -> i64 {
        self.world().wall_ms()
    }

    pub fn with_simul(
        self,
        id: &str,
        host: &str,
        taking: Duration,
        scripts: Vec<Vec<&'static str>>,
    ) -> SimLichess {
        let boards = scripts
            .into_iter()
            .enumerate()
            .map(|(n, script)| Board {
                id: format!("Sm{n:06}"),
                opponent: format!("Player{n}"),
                script,
                played: 0,
                over: false,
                streams: Vec::new(),
            })
            .collect();
        let starts = Instant::now() + taking;
        self.world().simul = Some(Simul {
            id: id.to_string(),
            host: host.to_string(),
            starts,
            started: false,
            finished: false,
            applicants: 0,
            boards,
            focus: 0,
        });
        let mut own = self.world().request_rng("SIMUL", id, false);
        self.run_simul(&mut own);
        self
    }

    pub fn stream_fell_silent(&self) -> bool {
        !self.world().silent.is_empty()
    }

    pub fn simul_boards(&self) -> Vec<SimulBoard> {
        let world = self.world();
        let Some(simul) = &world.simul else {
            return Vec::new();
        };
        simul
            .boards
            .iter()
            .map(|board| SimulBoard {
                id: board.id.clone(),
                positions: positions(&board.script),
                played: board.played,
                over: board.over,
                winner: board.winner(),
            })
            .collect()
    }

    pub fn simul_state(&self) -> (bool, bool, usize) {
        let world = self.world();
        let simul = world.simul.as_ref().expect("a simul");
        (simul.started, simul.finished, simul.applicants)
    }

    fn run_simul(&self, rng: &mut Rng) {
        let this = self.clone();
        let mut own = Rng::new(rng.next_u64());
        tokio::spawn(async move {
            loop {
                let wait = 1_000 + own.below(3_000) as u64;
                tokio::time::sleep(Duration::from_millis(wait)).await;
                let mut world = this.turn(&mut own);
                let world = &mut *world;
                let Some(simul) = world.simul.as_mut() else {
                    return;
                };
                if !simul.started {
                    if Instant::now() < simul.starts {
                        if world.rng.chance(40) {
                            simul.applicants += 1;
                        }
                        continue;
                    }
                    simul.started = true;
                }
                let at = simul.focus;
                let host = simul.host.clone();
                let board = &simul.boards[at];
                let reply =
                    (!board.over && board.played.is_multiple_of(2)).then(|| board.id.clone());
                let count = simul.boards.len();
                if let Some(next) = (1..=count)
                    .map(|step| (at + step) % count)
                    .find(|n| !simul.boards[*n].over)
                {
                    simul.focus = next;
                }
                if let Some(id) = reply {
                    world.simul_move(&id, &host);
                    let still_on = world
                        .simul
                        .as_ref()
                        .and_then(|simul| simul.boards.iter().find(|board| board.id == id))
                        .is_some_and(|board| !board.over);
                    if still_on {
                        let most = if world.rng.chance(20) { 90_000 } else { 8_000 };
                        let think = Duration::from_millis(1_000 + world.rng.below(most) as u64);
                        let mut opponent = Rng::new(world.rng.next_u64());
                        let (sim, id, host) = (this.clone(), id.clone(), host.clone());
                        tokio::spawn(async move {
                            tokio::time::sleep(think).await;
                            let mut world = sim.turn(&mut opponent);
                            world.simul_move(&id, &host);
                        });
                    }
                }
                let simul = world.simul.as_mut().expect("the simul");
                if simul.boards.iter().all(|board| board.over) {
                    simul.finished = true;
                    return;
                }
                if simul.boards[simul.focus].over {
                    let on = simul.boards.iter().position(|board| !board.over);
                    simul.focus = on.unwrap_or(simul.focus);
                }
            }
        });
    }

    pub fn bulks(&self) -> Vec<Bulk> {
        self.world().bulks.clone()
    }

    pub fn faults(&self) -> Faults {
        self.world().faults.clone()
    }

    pub fn played(&self, id: &str) -> Vec<String> {
        let world = self.world();
        world.games.get(id).map_or_else(Vec::new, |game| {
            game.script[..game.played]
                .iter()
                .map(|uci| uci.to_string())
                .collect()
        })
    }

    pub fn has_game(&self, id: &str) -> bool {
        self.world().games.contains_key(id)
    }

    pub fn over(&self, id: &str) -> bool {
        self.world().games.get(id).is_some_and(|game| game.over)
    }

    pub fn correspondence(&self, id: &str) -> bool {
        self.world()
            .games
            .get(id)
            .is_some_and(|game| game.speed == Speed::Correspondence)
    }

    pub fn aborted(&self, id: &str) -> bool {
        self.world().games.get(id).is_some_and(|game| game.aborted)
    }

    pub fn live_games(&self) -> Vec<String> {
        let world = self.world();
        world
            .games
            .iter()
            .filter(|(_, game)| game.speed == Speed::Rapid && !game.over)
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.world().seen.clone()
    }

    pub fn moves(&self) -> Vec<Sent> {
        self.world().moves.clone()
    }

    pub fn phone_moves(&self) -> Vec<(String, usize, Instant)> {
        self.world().phone_moves.clone()
    }

    pub fn challenge(&self, id: &str) -> Option<Challenge> {
        self.world().challenges.get(id).cloned()
    }

    pub fn challenges(&self) -> Vec<Challenge> {
        self.world().challenges.values().cloned().collect()
    }

    pub fn answers(&self, id: &str) -> Vec<(&'static str, bool)> {
        let world = self.world();
        world
            .answers
            .iter()
            .filter(|(challenge, _, _)| challenge == id)
            .map(|(_, action, done)| (*action, *done))
            .collect()
    }

    pub fn unknown(&self) -> BTreeMap<String, usize> {
        self.world().unknown.clone()
    }

    pub fn bob_challenges(
        &self,
        id: &str,
        speed: Speed,
        script: Vec<&'static str>,
        withdraw: Option<Duration>,
    ) {
        {
            let mut world = self.world();
            world.challenges.insert(
                id.to_string(),
                Challenge {
                    id: id.to_string(),
                    incoming: true,
                    speed,
                    standing: Standing::Open,
                    script,
                },
            );
            let event = world.challenge_event("challenge", id);
            world.broadcast(&event);
        }
        if let Some(after) = withdraw {
            let (this, id) = (self.clone(), id.to_string());
            let mut own = Rng::new(self.world().rng.next_u64());
            tokio::spawn(async move {
                tokio::time::sleep(after).await;
                let mut world = this.turn(&mut own);
                if world.settle(&id, Standing::Canceled) {
                    let event = world.challenge_event("challengeCanceled", &id);
                    world.broadcast(&event);
                }
            });
        }
    }

    fn pair_while_open(&self, rng: &mut Rng) {
        let this = self.clone();
        let mut own = Rng::new(rng.next_u64());
        tokio::spawn(async move {
            loop {
                let kind = this.world().event.as_ref().map(|event| event.kind);
                let wait = match kind {
                    Some(Kind::Arena { .. }) => 200 + own.below(3_000) as u64,
                    Some(Kind::Swiss { .. }) => 500,
                    None => return,
                };
                tokio::time::sleep(Duration::from_millis(wait)).await;
                let mut world = this.turn(&mut own);
                let world = &mut *world;
                let Some(event) = world.event.as_mut() else {
                    return;
                };
                let busy = event.busy(&world.games);
                let pairs = match event.kind {
                    Kind::Arena { .. } => {
                        if event.ends.is_some_and(|ends| Instant::now() >= ends) {
                            event.finished = !busy;
                            if event.finished {
                                return;
                            }
                            continue;
                        }
                        !busy
                    }
                    Kind::Swiss { rounds, interval } => {
                        if busy {
                            event.rested_from = None;
                            continue;
                        }
                        let from = *event.rested_from.get_or_insert_with(Instant::now);
                        if Instant::now() < from + interval {
                            continue;
                        }
                        if event.round == rounds {
                            event.finished = true;
                            return;
                        }
                        event.round += 1;
                        event.rested_from = None;
                        true
                    }
                };
                if !pairs || !event.joined || event.paused {
                    continue;
                }
                let id = format!("Tg{:06}", world.games.len() + 1);
                let mut game = Game::new(Speed::Rapid, event.script.clone());
                game.tournament = Some((event.kind, event.id.clone()));
                event.games.push(id.clone());
                let start = json!({ "type": "gameStart", "game": game.reference(&id) });
                world.games.insert(id, game);
                world.broadcast(&start);
            }
        });
    }

    fn event_post(
        &self,
        rng: &mut Rng,
        url: reqwest::Url,
        path: &str,
        id: &str,
        action: &str,
        body: &str,
    ) -> Result<reqwest::Response, NetError> {
        let team = reqwest::Url::parse(&format!("{ORIGIN}/?{body}"))
            .expect("a form")
            .query_pairs()
            .find(|(key, _)| key == "team")
            .map(|(_, team)| team.into_owned());
        let first_join = {
            let mut world = self.turn(rng);
            let percent = world.faults.unavailable;
            if world.rng.chance(percent) {
                return Ok(json_answer(url, 503, json!({ "error": "unavailable" })));
            }
            let lose = world.faults.lose_answer;
            let lost = world.rng.chance(lose);
            let now = world.wall_ms();
            world.teams.tick(now);
            let in_team = |team: &str| {
                world
                    .teams
                    .team(team)
                    .is_some_and(|team| team.is_member("Alice"))
            };
            let outside = world
                .event
                .as_ref()
                .and_then(|event| event.team.as_deref())
                .is_some_and(|team| !in_team(team));
            let Some(event) = world
                .event
                .as_mut()
                .filter(|event| event.id == id && event.path() == path)
            else {
                return not_found(url);
            };
            if action == "join" && outside {
                match event.kind {
                    Kind::Swiss { .. } => {
                        let error =
                            json!({ "error": "You are not in the team of this tournament" });
                        return Ok(json_answer(url, 400, error));
                    }
                    Kind::Arena { .. } if !event.joined => {
                        let error = json!({ "error": "Tournament restrictions" });
                        return Ok(json_answer(url, 400, error));
                    }
                    Kind::Arena { .. } => {}
                }
            }
            if event.finished {
                return Ok(json_answer(
                    url,
                    400,
                    json!({ "error": "This tournament is over." }),
                ));
            }
            let first_join = match action {
                "join" => {
                    if let Some(battle) = event.battle.as_mut() {
                        let allowed = match &team {
                            None => event.joined,
                            Some(team) => {
                                battle.teams.iter().any(|(id, _, _)| id == team)
                                    && battle.alices.contains(team)
                            }
                        };
                        if !allowed {
                            let error = json!({ "error": "Missing team" });
                            return Ok(json_answer(url, 400, error));
                        }
                        if !event.joined {
                            battle.joined_with = team.clone();
                        }
                    }
                    event.joined = true;
                    event.paused = false;
                    event.log.push(("join", Instant::now()));
                    let first = event.log.iter().filter(|(what, _)| *what == "join").count() == 1;
                    if let (true, Kind::Arena { length }) = (first, event.kind) {
                        event.ends = Some(Instant::now() + length);
                    }
                    first
                }
                "withdraw" => {
                    event.paused = true;
                    event.log.push(("withdraw", Instant::now()));
                    false
                }
                _ => return not_found(url),
            };
            if lost {
                drop(world);
                if first_join {
                    self.pair_while_open(rng);
                }
                return Err(lost_answer());
            }
            first_join
        };
        if first_join {
            self.pair_while_open(rng);
        }
        Ok(json_answer(url, 200, json!({ "ok": true })))
    }

    fn bulk_create(
        &self,
        rng: &mut Rng,
        url: reqwest::Url,
        body: &str,
    ) -> Result<reqwest::Response, NetError> {
        let form: BTreeMap<String, String> = reqwest::Url::parse(&format!("{ORIGIN}/?{body}"))
            .expect("a form")
            .query_pairs()
            .into_owned()
            .collect();
        let name = |login: &str| match login {
            "lip_alice" => Some("Alice".to_string()),
            "lip_bob" => Some("Bob".to_string()),
            _ => None,
        };
        let mut players = Vec::new();
        for pair in form
            .get("players")
            .map(String::as_str)
            .unwrap_or("")
            .split(',')
        {
            let named = pair
                .split_once(':')
                .and_then(|(white, black)| Some((name(white)?, name(black)?)));
            let Some(named) = named else {
                return Ok(json_answer(url, 400, json!({ "error": "Invalid players" })));
            };
            players.push(named);
        }
        let millis = |key: &str| form.get(key).and_then(|at| at.parse::<i64>().ok());
        let (pair_at, start_clocks_at) = (millis("pairAt"), millis("startClocksAt"));
        let (bulk, lost) = {
            let mut world = self.turn(rng);
            let percent = world.faults.unavailable;
            if world.rng.chance(percent) {
                return Ok(json_answer(url, 503, json!({ "error": "unavailable" })));
            }
            let lose = world.faults.lose_answer;
            let lost = world.rng.chance(lose);
            let now = world.wall_ms();
            let pair_at = pair_at.unwrap_or(now);
            let shares = |bulk: &Bulk| {
                bulk.players.iter().any(|(white, black)| {
                    players
                        .iter()
                        .any(|(w, b)| [w, b].contains(&white) || [w, b].contains(&black))
                })
            };
            let collides = world.bulks.iter().any(|bulk| {
                !bulk.cancelled
                    && bulk.paired_at.is_none()
                    && bulk.pair_at == pair_at
                    && shares(bulk)
            });
            if collides {
                let error = "A bulk containing the same players is scheduled at the same time";
                return Ok(json_answer(url, 400, json!({ "error": error })));
            }
            let number = world.bulks.len() + 1;
            let games = (0..players.len())
                .map(|game| format!("Bk{number:03}{game:03}"))
                .collect();
            let bulk = Bulk {
                id: format!("Bulk{number:04}"),
                players,
                games,
                pair_at,
                start_clocks_at,
                scheduled_at: now,
                paired_at: None,
                cancelled: false,
                clocks_started: false,
            };
            world.bulks.push(bulk.clone());
            (bulk, lost)
        };
        self.pair_bulk_later(rng, &bulk);
        if lost {
            return Err(lost_answer());
        }
        Ok(json_answer(url, 200, bulk.json()))
    }

    fn pair_bulk_later(&self, rng: &mut Rng, bulk: &Bulk) {
        let this = self.clone();
        let mut own = Rng::new(rng.next_u64());
        let (id, pair_at) = (bulk.id.clone(), bulk.pair_at);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let mut world = this.turn(&mut own);
                if world.wall_ms() < pair_at {
                    continue;
                }
                let now = world.wall_ms();
                let Some(bulk) = world.bulks.iter_mut().find(|bulk| bulk.id == id) else {
                    return;
                };
                if bulk.cancelled {
                    return;
                }
                bulk.paired_at = Some(now);
                let ids = bulk.games.clone();
                for id in ids {
                    let game = Game::new(Speed::Rapid, BULK_SCRIPT.to_vec());
                    let start = json!({ "type": "gameStart", "game": game.reference(&id) });
                    world.games.insert(id, game);
                    world.broadcast(&start);
                }
                return;
            }
        });
    }

    fn bulk_change(
        &self,
        rng: &mut Rng,
        url: reqwest::Url,
        method: &str,
        rest: &str,
    ) -> Result<reqwest::Response, NetError> {
        let mut world = self.turn(rng);
        let percent = world.faults.unavailable;
        if world.rng.chance(percent) {
            return Ok(json_answer(url, 503, json!({ "error": "unavailable" })));
        }
        let lose = world.faults.lose_answer;
        let lost = world.rng.chance(lose);
        let (id, start) = match (method, rest.strip_suffix("/start-clocks")) {
            ("POST", Some(id)) => (id, true),
            ("DELETE", None) => (rest, false),
            _ => return not_found(url),
        };
        let Some(bulk) = world
            .bulks
            .iter_mut()
            .find(|bulk| bulk.id == id && !bulk.cancelled)
        else {
            return not_found(url);
        };
        if start {
            bulk.clocks_started = true;
        } else if bulk.paired_at.is_some() {
            return not_found(url);
        } else {
            bulk.cancelled = true;
        }
        if lost {
            return Err(lost_answer());
        }
        Ok(json_answer(url, 200, json!({ "ok": true })))
    }

    fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap()
    }

    fn team_answer(
        &self,
        rng: &mut Rng,
        url: reqwest::Url,
        user: Option<&str>,
        method: &str,
        body: &str,
    ) -> Result<reqwest::Response, NetError> {
        let mut world = self.turn(rng);
        let percent = world.faults.unavailable;
        if world.rng.chance(percent) {
            return Ok(json_answer(url, 503, json!({ "error": "unavailable" })));
        }
        let lose = world.faults.lose_answer;
        let lost = method == "POST" && world.rng.chance(lose);
        let id: String = (0..8)
            .map(|_| char::from(b'a' + world.rng.below(26) as u8))
            .collect();
        let now = world.wall_ms();
        world.teams.tick(now);
        let answered = world.teams.answer(user, method, &url, body, now, id);
        if lost {
            return Err(lost_answer());
        }
        Ok(match answered {
            teams::Body::Json(status, value) => json_answer(url, status, value),
            teams::Body::Lines(lines) => {
                let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
                answer(
                    url,
                    200,
                    &[("content-type", "application/x-ndjson")],
                    stream::iter([Ok(Bytes::from(text))]),
                )
                .unwrap()
            }
        })
    }

    fn turn<'a>(&'a self, rng: &'a mut Rng) -> Turn<'a> {
        let mut world = self.world();
        std::mem::swap(&mut world.rng, rng);
        Turn { world, rng }
    }

    fn reply_later(&self, rng: &mut Rng, id: &str, ply: usize) {
        let mut own = Rng::new(rng.next_u64());
        let think = {
            let mut world = self.turn(&mut own);
            let speed = world.games.get(id).map(|game| game.speed);
            world.pause(speed)
        };
        let (this, id) = (self.clone(), id.to_string());
        tokio::spawn(async move {
            tokio::time::sleep(think).await;
            let phone = {
                let mut world = this.turn(&mut own);
                let Some(game) = world.games.get(&id) else {
                    return;
                };
                if game.over || game.played != ply + 1 {
                    return;
                }
                world.play(&id);
                let game = &world.games[&id];
                let correspondence = game.speed == Speed::Correspondence && !game.over;
                let chance = world.faults.phone;
                correspondence && world.rng.chance(chance)
            };
            if phone {
                this.phone_later(&mut own, &id, ply + 2);
            }
        });
    }

    fn phone_later(&self, rng: &mut Rng, id: &str, ply: usize) {
        let mut own = Rng::new(rng.next_u64());
        let wait = self.turn(&mut own).pause(Some(Speed::Correspondence));
        let (this, id) = (self.clone(), id.to_string());
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            {
                let mut world = this.turn(&mut own);
                let Some(game) = world.games.get(&id) else {
                    return;
                };
                if game.over || game.played != ply {
                    return;
                }
                world.phone_moves.push((id.clone(), ply, Instant::now()));
                world.play(&id);
                let on = world
                    .games
                    .get(&id)
                    .is_some_and(|game| game.chat.chatty && !game.over);
                if on && world.rng.chance(40) {
                    let text = format!("Alice's phone at ply {ply}");
                    world.say(&id, chat::PLAYER, "Alice", &text);
                }
            }
            if !this.over(&id) {
                this.reply_later(&mut own, &id, ply);
            }
        });
    }

    fn answer_later(&self, rng: &mut Rng, id: &str) {
        let mut own = Rng::new(rng.next_u64());
        let (think, accepts) = {
            let mut world = self.turn(&mut own);
            let think = world.pause(Some(Speed::Rapid)) * 2;
            let chance = world.faults.accept;
            let accepts = world.rng.chance(chance);
            if !accepts && world.rng.chance(50) {
                return;
            }
            (think, accepts)
        };
        let (this, id) = (self.clone(), id.to_string());
        tokio::spawn(async move {
            tokio::time::sleep(think).await;
            let mut world = this.turn(&mut own);
            if accepts {
                if world.settle(&id, Standing::Accepted) {
                    world.start_game(&id);
                }
            } else if world.settle(&id, Standing::Declined) {
                let event = world.challenge_event("challengeDeclined", &id);
                world.broadcast(&event);
            }
        });
    }
}

impl World {
    fn simul_move(&mut self, id: &str, host: &str) {
        let Some(simul) = self.simul.as_mut() else {
            return;
        };
        let Some(at) = simul.boards.iter().position(|board| board.id == id) else {
            return;
        };
        let board = &mut simul.boards[at];
        if board.over || board.played == board.script.len() {
            return;
        }
        board.played += 1;
        board.over = board.played == board.script.len();
        let uci = board.script[board.played - 1];
        let mut line = json!({ "fen": board.position(board.played), "lm": uci,
                               "wc": 600, "bc": 600 });
        if board.over {
            line = board.description(host);
        }
        let over = board.over;
        let streams = std::mem::take(&mut board.streams);
        let kept = self.write(streams, &line);
        let board = &mut self.simul.as_mut().expect("the simul").boards[at];
        if over {
            drop(kept);
        } else {
            board.streams = kept;
        }
    }

    fn wall_ms(&self) -> i64 {
        self.wall_epoch + (Instant::now() - self.epoch).as_millis() as i64
    }

    fn request_rng(&mut self, method: &str, path: &str, counted: bool) -> Rng {
        let at = Instant::now() - self.epoch;
        let nth = if counted {
            let nth = self
                .asked
                .entry((method.to_string(), path.to_string(), at))
                .or_default();
            *nth += 1;
            *nth
        } else {
            0
        };
        let mut hasher = DefaultHasher::new();
        (self.seed, method, path, at, nth).hash(&mut hasher);
        Rng::new(hasher.finish())
    }

    fn pause(&mut self, speed: Option<Speed>) -> Duration {
        match speed {
            Some(Speed::Correspondence) => {
                CORRESPONDENCE_PAUSE + Duration::from_millis(self.rng.below(60_000) as u64)
            }
            _ => {
                let most = self.faults.think.as_millis() as usize;
                Duration::from_millis(self.rng.below(most + 1) as u64)
            }
        }
    }

    fn play(&mut self, id: &str) {
        let Some(game) = self.games.get_mut(id) else {
            return;
        };
        game.played += 1;
        if game.played == game.script.len() {
            game.over = true;
        }
        let (line, over) = (game.state(), game.over);
        let streams = std::mem::take(&mut game.streams);
        let kept = self.write(streams, &line);
        let game = self.games.get_mut(id).expect("the game");
        game.streams = if over { Vec::new() } else { kept };
        let (bot, chatty, bob_chats, ply) =
            (game.bot, game.chat.chatty, game.bob_chats(), game.played);
        if over {
            game.chat.end();
            let finish = json!({ "type": "gameFinish", "game": game.reference(id) });
            self.broadcast(&finish);
            if bot && chatty {
                for room in [chat::PLAYER, chat::SPECTATOR] {
                    self.say(id, room, "Bob", "Good game, thanks for playing!");
                }
            }
        } else if chatty {
            if bot && ply == 1 {
                self.say(id, chat::PLAYER, "Bob", "Hi! I'm Bob, a bot. Good luck!");
                self.say(
                    id,
                    chat::SPECTATOR,
                    "Bob",
                    "Hi! I'm Bob, a bot. Enjoy the game!",
                );
            }
            if bob_chats && self.rng.chance(25) {
                self.say(id, chat::PLAYER, "Bob", &format!("Bob after ply {ply}"));
            }
            if self.rng.chance(25) {
                self.say(id, chat::SPECTATOR, "Carol", &format!("Carol at ply {ply}"));
            }
        }
    }

    fn say(&mut self, id: &str, room: &'static str, user: &str, text: &str) -> bool {
        let Some(game) = self.games.get_mut(id) else {
            return false;
        };
        let Some(line) = game.chat.say(room, user, text) else {
            return false;
        };
        if room != chat::PLAYER {
            return true;
        }
        let streams = std::mem::take(&mut game.streams);
        let kept = self.write(streams, &line);
        if let Some(game) = self.games.get_mut(id) {
            game.streams.extend(kept);
        }
        true
    }

    fn abort(&mut self, id: &str) {
        let Some(game) = self.games.get_mut(id) else {
            return;
        };
        game.over = true;
        game.aborted = true;
        game.chat.end();
        let line = game.state();
        let streams = std::mem::take(&mut game.streams);
        self.write(streams, &line);
        let finish = json!({ "type": "gameFinish", "game": self.games[id].reference(id) });
        self.broadcast(&finish);
    }

    fn settle(&mut self, id: &str, to: Standing) -> bool {
        match self.challenges.get_mut(id) {
            Some(challenge) if challenge.standing == Standing::Open => {
                challenge.standing = to;
                true
            }
            _ => false,
        }
    }

    fn start_game(&mut self, id: &str) {
        let Some(challenge) = self.challenges.get(id) else {
            return;
        };
        let game = Game::new(challenge.speed, challenge.script.clone());
        let start = json!({ "type": "gameStart", "game": game.reference(id) });
        self.games.insert(id.to_string(), game);
        self.broadcast(&start);
    }

    fn challenge_json(&self, id: &str) -> Value {
        let challenge = &self.challenges[id];
        let alice = json!({ "id": "alice", "name": "Alice", "rating": 1500 });
        let bob = json!({ "id": "bob", "name": "Bob", "rating": 1500 });
        let (challenger, dest, color) = if challenge.incoming {
            (bob, alice, "black")
        } else {
            (alice, bob, "white")
        };
        let (speed, time_control) = match challenge.speed {
            Speed::Rapid => (
                "rapid",
                json!({ "type": "clock", "limit": 600, "increment": 0, "show": "10+0" }),
            ),
            Speed::Correspondence => (
                "correspondence",
                json!({ "type": "correspondence", "daysPerTurn": DAYS }),
            ),
        };
        let status = match challenge.standing {
            Standing::Open => "created",
            Standing::Accepted => "accepted",
            Standing::Declined => "declined",
            Standing::Canceled => "canceled",
        };
        json!({ "id": id, "url": format!("{ORIGIN}/{id}"), "status": status,
                "challenger": challenger, "destUser": dest,
                "variant": { "key": "standard", "name": "Standard" }, "rated": false,
                "speed": speed, "timeControl": time_control, "color": color,
                "perf": { "name": speed } })
    }

    fn challenge_event(&self, kind: &str, id: &str) -> Value {
        json!({ "type": kind, "challenge": self.challenge_json(id),
                "compat": { "board": true, "bot": false } })
    }

    fn tell_tv(&mut self, line: &Value) {
        let feeds = std::mem::take(&mut self.tv_feeds);
        self.tv_feeds = self.write(feeds, line);
    }

    fn broadcast(&mut self, line: &Value) {
        let streams = std::mem::take(&mut self.event_streams);
        self.event_streams = self.write(streams, line);
    }

    fn write(&mut self, streams: Vec<Open>, line: &Value) -> Vec<Open> {
        let mut kept = Vec::new();
        for stream in streams {
            if !self.send(&stream, line) {
                continue;
            }
            match self.next() {
                Next::Stays => kept.push(stream),
                Next::Drops => {
                    let _ = stream.sender.send(Err(std::io::Error::new(
                        std::io::ErrorKind::ConnectionReset,
                        "simulated drop",
                    )));
                }
                Next::FallsSilent => {
                    stream.silent.store(true, Ordering::SeqCst);
                    self.silent.push(stream);
                }
            }
        }
        kept
    }

    fn next(&mut self) -> Next {
        let (drop, stall) = (self.faults.drop_stream, self.faults.stall_stream);
        if self.rng.chance(drop) {
            Next::Drops
        } else if self.rng.chance(stall) {
            Next::FallsSilent
        } else {
            Next::Stays
        }
    }

    fn send(&mut self, stream: &Open, line: &Value) -> bool {
        let text = Bytes::from(format!("{line}\n"));
        let percent = self.faults.split_line;
        if self.rng.chance(percent) {
            let at = 1 + self.rng.below(text.len() - 1);
            let (head, tail) = (text.slice(..at), text.slice(at..));
            return stream.sender.send(Ok(head)).is_ok() && stream.sender.send(Ok(tail)).is_ok();
        }
        stream.sender.send(Ok(text)).is_ok()
    }

    fn playing(&self) -> Value {
        let now_playing: Vec<Value> = self
            .games
            .iter()
            .filter(|(_, game)| !game.over)
            .map(|(id, game)| game.playing(id))
            .collect();
        json!({ "nowPlaying": now_playing })
    }

    fn receive_move(&mut self, id: &str, uci: &str) -> (usize, MoveFate) {
        let Some(game) = self.games.get(id) else {
            return (0, MoveFate::Refused);
        };
        let ply = game.played;
        let refused =
            game.over || !ply.is_multiple_of(2) || game.script.get(ply).copied() != Some(uci);
        let percent = self.faults.throttle;
        let fate = if self.rng.chance(percent) {
            MoveFate::Throttled
        } else if self.rng.chance(self.faults.lose_move) {
            MoveFate::NeverArrived
        } else if refused {
            MoveFate::Refused
        } else {
            self.play(id);
            let (lose, fail) = (self.faults.lose_answer, self.faults.fail_answer);
            if self.rng.chance(lose) {
                MoveFate::PlayedUnanswered
            } else if self.rng.chance(fail) {
                MoveFate::PlayedFailed
            } else {
                MoveFate::Played
            }
        };
        self.moves.push(Sent {
            game: id.to_string(),
            uci: uci.to_string(),
            ply,
            fate,
            at: Instant::now(),
        });
        (ply, fate)
    }
}

fn body(receiver: UnboundedReceiver<Chunk>) -> impl futures_util::Stream<Item = Chunk> {
    stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|chunk| (chunk, receiver))
    })
}

fn json_answer(url: reqwest::Url, status: u16, value: Value) -> reqwest::Response {
    let text = Bytes::from(value.to_string());
    answer(
        url,
        status,
        &[("content-type", "application/json")],
        stream::iter([Ok(text)]),
    )
    .unwrap()
}

fn ndjson_answer(url: reqwest::Url, receiver: UnboundedReceiver<Chunk>) -> reqwest::Response {
    answer(
        url,
        200,
        &[("content-type", "application/x-ndjson")],
        body(receiver),
    )
    .unwrap()
}

fn lost_answer() -> NetError {
    NetError::Transport {
        timeout: false,
        message: "simulated: the connection reset before the answer".into(),
    }
}

fn not_found(url: reqwest::Url) -> Result<reqwest::Response, NetError> {
    Ok(json_answer(url, 404, json!({ "error": "Not found" })))
}

impl Transport for SimLichess {
    fn execute(&self, request: reqwest::Request) -> Answer {
        let this = self.clone();
        Box::pin(async move {
            let url = request.url().clone();
            let method = request.method().as_str().to_string();
            let path = url.path().to_string();
            let user = request
                .headers()
                .get("Authorization")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| match value {
                    "Bearer lip_alice" => Some("Alice"),
                    "Bearer lip_bob" => Some("Bob"),
                    _ => None,
                });
            let body = request
                .body()
                .and_then(|body| body.as_bytes())
                .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
                .unwrap_or_default();
            let (index, latency) = {
                let mut world = this.world();
                world.seen.push(Seen {
                    method: method.clone(),
                    path: path.clone(),
                    at: Instant::now(),
                    status: 0,
                });
                let most = world.faults.latency.as_millis() as usize;
                let latency = world.request_rng(&method, &path, false).below(most + 1);
                (world.seen.len() - 1, Duration::from_millis(latency as u64))
            };
            tokio::time::sleep(latency).await;
            let mut rng = this.world().request_rng(&method, &path, true);
            let answered = if teams::Teams::routes(&path) {
                this.team_answer(&mut rng, url, user, &method, &body)
            } else {
                this.answer(&mut rng, url, &method, &path, &body)
            };
            if let Ok(response) = &answered {
                this.world().seen[index].status = response.status().as_u16();
            }
            answered
        })
    }
}

impl SimLichess {
    fn answer(
        &self,
        rng: &mut Rng,
        url: reqwest::Url,
        method: &str,
        path: &str,
        body: &str,
    ) -> Result<reqwest::Response, NetError> {
        if method == "GET"
            && let Some(id) = path.strip_prefix("/api/board/game/stream/")
        {
            return self.game_stream(rng, url, id);
        }
        if method == "GET"
            && let Some(id) = path.strip_prefix("/api/stream/game/")
        {
            return self.watch_stream(rng, url, id);
        }
        if method == "GET"
            && let Some(channel) = (path == "/api/tv/feed").then_some("best").or_else(|| {
                path.strip_prefix("/api/tv/")
                    .and_then(|rest| rest.strip_suffix("/feed"))
            })
        {
            return self.tv_feed(rng, url, channel);
        }
        if method == "GET" && path == "/api/stream/event" {
            return Ok(self.event_stream(rng, url));
        }
        if let Some(id) = path
            .strip_prefix("/api/board/game/")
            .and_then(|rest| rest.strip_suffix("/chat"))
        {
            return self.chat_answer(rng, url, method, id, body, chat::PLAYER);
        }
        if method == "GET"
            && let Some(id) = path
                .strip_prefix("/api/game/")
                .and_then(|rest| rest.strip_suffix("/chat"))
        {
            return self.chat_answer(rng, url, method, id, body, chat::SPECTATOR);
        }
        if method == "POST"
            && let Some(rest) = path.strip_prefix("/api/board/game/")
            && let Some((id, uci)) = rest.split_once("/move/")
        {
            return self.move_of(rng, url, id, uci);
        }
        if method == "GET"
            && let Some(id) = path
                .strip_prefix("/api/challenge/")
                .and_then(|rest| rest.strip_suffix("/show"))
        {
            let world = self.world();
            if !world.challenges.contains_key(id) {
                return not_found(url);
            }
            return Ok(json_answer(url, 200, world.challenge_json(id)));
        }
        if method == "POST"
            && let Some(rest) = path.strip_prefix("/api/challenge/")
        {
            return self.challenge_post(rng, url, rest, body);
        }
        for piece in ["tournament", "swiss"] {
            if method == "POST"
                && let Some((id, action)) = path
                    .strip_prefix(&format!("/api/{piece}/"))
                    .and_then(|rest| rest.split_once('/'))
            {
                return self.event_post(rng, url, piece, id, action, body);
            }
        }
        if path == "/api/bulk-pairing" && method == "POST" {
            return self.bulk_create(rng, url, body);
        }
        if let Some(rest) = path.strip_prefix("/api/bulk-pairing/")
            && (method == "DELETE" || method == "POST")
        {
            return self.bulk_change(rng, url, method, rest);
        }
        let mut world = self.turn(rng);
        let percent = world.faults.unavailable;
        if method == "GET" && world.rng.chance(percent) {
            return Ok(json_answer(url, 503, json!({ "error": "unavailable" })));
        }
        match (method, path) {
            ("GET", "/api/account/playing") => Ok(json_answer(url, 200, world.playing())),
            ("GET", "/api/account") => Ok(json_answer(
                url,
                200,
                json!({ "id": "alice", "username": "Alice" }),
            )),
            ("GET", "/api/challenge") => {
                let listed = |incoming: bool| -> Vec<Value> {
                    world
                        .challenges
                        .values()
                        .filter(|c| c.incoming == incoming && c.standing == Standing::Open)
                        .map(|c| world.challenge_json(&c.id))
                        .collect()
                };
                let (inbox, outbox) = (listed(true), listed(false));
                Ok(json_answer(url, 200, json!({ "in": inbox, "out": outbox })))
            }
            ("GET", event_path)
                if world.event.as_ref().is_some_and(|event| {
                    event_path == format!("/api/{}/{}", event.path(), event.id)
                }) =>
            {
                let now = world.wall_ms();
                world.teams.tick(now);
                let event = world.event.as_ref().expect("the event");
                let member = event.team.as_ref().is_some_and(|team| {
                    world
                        .teams
                        .team(team)
                        .is_some_and(|team| team.is_member("Alice"))
                });
                let detail = event.detail(&world.games, member);
                Ok(json_answer(url, 200, detail))
            }
            ("GET", teams)
                if world.event.as_ref().is_some_and(|event| {
                    event.battle.is_some() && teams == format!("/api/tournament/{}/teams", event.id)
                }) =>
            {
                let event = world.event.as_ref().expect("the event");
                let battle = event.battle.as_ref().expect("a battle");
                let places = battle.standings(event.arena_score(&world.games));
                let teams: Vec<Value> = places
                    .into_iter()
                    .map(|(rank, id, score, players)| {
                        let players: Vec<Value> = players
                            .into_iter()
                            .map(|(name, score)| {
                                let mut user = json!({ "name": name, "id": name.to_lowercase() });
                                if let Some(title) = battle_title(score) {
                                    user["title"] = json!(title);
                                }
                                if score % 3 == 0 {
                                    user["flair"] = json!("nature.leaf");
                                    user["patron"] = json!(true);
                                }
                                json!({ "user": user, "score": score })
                            })
                            .collect();
                        json!({ "rank": rank, "id": id, "score": score, "players": players })
                    })
                    .collect();
                Ok(json_answer(
                    url,
                    200,
                    json!({ "id": event.id, "teams": teams }),
                ))
            }
            ("GET", results)
                if world
                    .event
                    .as_ref()
                    .is_some_and(|event| results == format!("/api/swiss/{}/results", event.id)) =>
            {
                let event = world.event.as_ref().expect("the event");
                let nb = url
                    .query_pairs()
                    .find(|(key, _)| key == "nb")
                    .and_then(|(_, nb)| nb.parse().ok())
                    .unwrap_or(usize::MAX);
                let lines = event.swiss_results(&world.games);
                let text = lines
                    .iter()
                    .take(nb)
                    .map(|line| format!("{line}\n"))
                    .collect::<String>();
                Ok(answer(
                    url,
                    200,
                    &[("content-type", "application/x-ndjson")],
                    stream::iter([Ok(Bytes::from(text))]),
                )
                .unwrap())
            }
            ("GET", "/api/simul") => {
                let mut lists: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
                for key in ["pending", "created", "started", "finished"] {
                    lists.insert(key, Vec::new());
                }
                if let Some(simul) = &world.simul {
                    let key = if simul.finished {
                        "finished"
                    } else if simul.started {
                        "started"
                    } else {
                        "created"
                    };
                    lists.get_mut(key).expect("a list").push(simul.json());
                }
                Ok(json_answer(url, 200, json!(lists)))
            }
            ("GET", "/api/bulk-pairing") => {
                let bulks: Vec<Value> = world
                    .bulks
                    .iter()
                    .filter(|bulk| !bulk.cancelled)
                    .map(Bulk::json)
                    .collect();
                Ok(json_answer(url, 200, json!({ "bulks": bulks })))
            }
            ("GET", bulk_path) if bulk_path.starts_with("/api/bulk-pairing/") => {
                let id = &bulk_path["/api/bulk-pairing/".len()..];
                match world.bulks.iter().find(|b| b.id == id && !b.cancelled) {
                    Some(bulk) => Ok(json_answer(url, 200, bulk.json())),
                    None => not_found(url),
                }
            }
            ("GET", "/api/users/status") => Ok(json_answer(
                url,
                200,
                json!([{ "id": "bob", "name": "Bob", "online": true }]),
            )),
            _ => {
                *world.unknown.entry(format!("{method} {path}")).or_default() += 1;
                not_found(url)
            }
        }
    }

    fn game_stream(
        &self,
        rng: &mut Rng,
        url: reqwest::Url,
        id: &str,
    ) -> Result<reqwest::Response, NetError> {
        let mut world = self.turn(rng);
        let Some(game) = world.games.get(id) else {
            return not_found(url);
        };
        let (full, over) = (game.full(id), game.over);
        let (stream, receiver) = Open::new();
        let streams = world.write(vec![stream], &full);
        if !over {
            world
                .games
                .get_mut(id)
                .expect("the game")
                .streams
                .extend(streams);
        }
        Ok(ndjson_answer(url, receiver))
    }

    fn watch_stream(
        &self,
        rng: &mut Rng,
        url: reqwest::Url,
        id: &str,
    ) -> Result<reqwest::Response, NetError> {
        let mut world = self.turn(rng);
        let percent = world.faults.unavailable;
        if world.rng.chance(percent) {
            return Ok(json_answer(url, 503, json!({ "error": "unavailable" })));
        }
        let Some(simul) = world.simul.as_ref() else {
            return not_found(url);
        };
        let host = simul.host.clone();
        let Some(at) = simul.boards.iter().position(|board| board.id == id) else {
            return not_found(url);
        };
        let board = &simul.boards[at];
        let (description, over) = (board.description(&host), board.over);
        let (stream, receiver) = Open::quiet();
        let streams = world.write(vec![stream], &description);
        if !over {
            world.simul.as_mut().expect("the simul").boards[at]
                .streams
                .extend(streams);
        }
        Ok(ndjson_answer(url, receiver))
    }

    fn tv_feed(
        &self,
        rng: &mut Rng,
        url: reqwest::Url,
        channel: &str,
    ) -> Result<reqwest::Response, NetError> {
        let mut world = self.turn(rng);
        let percent = world.faults.unavailable;
        if world.rng.chance(percent) {
            return Ok(json_answer(url, 503, json!({ "error": "unavailable" })));
        }
        let featured = match world.tv.as_ref() {
            Some(tv) if tv.channel == channel || channel == "best" => tv.featured().featured(),
            _ => return not_found(url),
        };
        let (stream, receiver) = Open::quiet();
        let streams = world.write(vec![stream], &featured);
        world.tv_feeds.extend(streams);
        Ok(ndjson_answer(url, receiver))
    }

    fn event_stream(&self, rng: &mut Rng, url: reqwest::Url) -> reqwest::Response {
        let mut world = self.turn(rng);
        let mut replayed: Vec<Value> = world
            .games
            .iter()
            .filter(|(_, game)| !game.over)
            .map(|(id, game)| json!({ "type": "gameStart", "game": game.reference(id) }))
            .collect();
        let open: Vec<String> = world
            .challenges
            .values()
            .filter(|c| c.standing == Standing::Open)
            .map(|c| c.id.clone())
            .collect();
        replayed.extend(open.iter().map(|id| world.challenge_event("challenge", id)));
        let (stream, receiver) = Open::new();
        let mut streams = vec![stream];
        for line in replayed {
            streams = world.write(streams, &line);
        }
        world.event_streams.extend(streams);
        ndjson_answer(url, receiver)
    }

    fn move_of(
        &self,
        rng: &mut Rng,
        url: reqwest::Url,
        id: &str,
        uci: &str,
    ) -> Result<reqwest::Response, NetError> {
        let (ply, fate, over) = {
            let mut world = self.turn(rng);
            let (ply, fate) = world.receive_move(id, uci);
            (ply, fate, world.games.get(id).is_none_or(|game| game.over))
        };
        if fate.played() && !over {
            self.reply_later(rng, id, ply);
        }
        match fate {
            MoveFate::Played => Ok(json_answer(url, 200, json!({ "ok": true }))),
            MoveFate::PlayedUnanswered | MoveFate::NeverArrived => Err(lost_answer()),
            MoveFate::PlayedFailed => Ok(json_answer(url, 502, json!({ "error": "Bad gateway" }))),
            MoveFate::Throttled => Ok(json_answer(
                url,
                429,
                json!({ "error": "Too many requests. Try again later." }),
            )),
            MoveFate::Refused => Ok(json_answer(
                url,
                400,
                json!({ "error": "Not your turn, or game already over" }),
            )),
        }
    }

    fn chat_answer(
        &self,
        rng: &mut Rng,
        url: reqwest::Url,
        method: &str,
        id: &str,
        body: &str,
        read: &'static str,
    ) -> Result<reqwest::Response, NetError> {
        let (text, heard, lost) = {
            let mut world = self.turn(rng);
            let percent = world.faults.unavailable;
            if world.rng.chance(percent) {
                return Ok(json_answer(url, 503, json!({ "error": "unavailable" })));
            }
            let tv_chat = world
                .tv
                .as_ref()
                .and_then(|tv| tv.game(id))
                .filter(|_| method == "GET" && read == chat::SPECTATOR)
                .map(|game| &game.chat);
            if let Some(chat) = tv_chat {
                return if chat.room(chat::SPECTATOR).is_empty() {
                    not_found(url)
                } else {
                    Ok(json_answer(url, 200, chat.spectators_json()))
                };
            }
            let Some(game) = world.games.get(id) else {
                return not_found(url);
            };
            if method == "GET" {
                let lines = match read {
                    chat::PLAYER => game.chat.players_json(),
                    _ if game.chat.room(chat::SPECTATOR).is_empty() => return not_found(url),
                    _ => game.chat.spectators_json(),
                };
                return Ok(json_answer(url, 200, lines));
            }
            let room = match teams::field(body, "room").as_deref() {
                Some(chat::PLAYER) => chat::PLAYER,
                Some(chat::SPECTATOR) => chat::SPECTATOR,
                _ => return Ok(json_answer(url, 400, json!({ "error": "Invalid room" }))),
            };
            let text = teams::field(body, "text").unwrap_or_default();
            let heard = world.say(id, room, "Alice", &text);
            let percent = world.faults.lose_answer;
            (
                text,
                heard && room == chat::PLAYER,
                world.rng.chance(percent),
            )
        };
        if heard {
            self.answer_chat_later(rng, id, &text);
        }
        if lost {
            return Err(lost_answer());
        }
        Ok(json_answer(url, 200, json!({ "ok": true })))
    }

    fn answer_chat_later(&self, rng: &mut Rng, id: &str, text: &str) {
        let mut own = Rng::new(rng.next_u64());
        let (wait, answers) = {
            let mut world = self.turn(&mut own);
            let wait = world.pause(None);
            (wait, world.rng.chance(50))
        };
        if !answers {
            return;
        }
        let (this, id, text) = (self.clone(), id.to_string(), text.to_string());
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            let mut world = this.turn(&mut own);
            if world
                .games
                .get(&id)
                .is_some_and(|game| !game.over && game.bob_chats())
            {
                world.say(&id, chat::PLAYER, "Bob", &format!("Bob to {text}"));
            }
        });
    }

    fn challenge_post(
        &self,
        rng: &mut Rng,
        url: reqwest::Url,
        rest: &str,
        body: &str,
    ) -> Result<reqwest::Response, NetError> {
        let mut world = self.turn(rng);
        let percent = world.faults.unavailable;
        if world.rng.chance(percent) {
            return Ok(json_answer(url, 503, json!({ "error": "unavailable" })));
        }
        let withdrawal_answer_lost = |world: &mut World| {
            let percent = world.faults.lose_answer;
            world.rng.chance(percent)
        };
        let Some((id, action)) = rest.split_once('/') else {
            if rest != "bob" || world.outgoing_scripts.is_empty() {
                return Ok(json_answer(url, 400, json!({ "error": "No such player" })));
            }
            let id = format!("Ch{:06}", world.challenges.len() + 1);
            let script = world.outgoing_scripts.remove(0);
            let speed = if teams::field(body, "days").is_some() {
                Speed::Correspondence
            } else {
                Speed::Rapid
            };
            world.challenges.insert(
                id.clone(),
                Challenge {
                    id: id.clone(),
                    incoming: false,
                    speed,
                    standing: Standing::Open,
                    script,
                },
            );
            let event = world.challenge_event("challenge", &id);
            world.broadcast(&event);
            let created = world.challenge_json(&id);
            drop(world);
            self.answer_later(rng, &id);
            return Ok(json_answer(url, 200, created));
        };
        let (action, wanted, to): (&'static str, bool, Standing) = match action {
            "accept" => ("accept", true, Standing::Accepted),
            "decline" => ("decline", true, Standing::Declined),
            "cancel" => ("cancel", false, Standing::Canceled),
            _ => return not_found(url),
        };
        let fits = world
            .challenges
            .get(id)
            .is_some_and(|challenge| challenge.incoming == wanted);
        let unplayed = world
            .games
            .get(id)
            .is_some_and(|game| game.played == 0 && !game.over);
        if fits && action == "cancel" && unplayed {
            world.abort(id);
            if let Some(challenge) = world.challenges.get_mut(id) {
                challenge.standing = Standing::Canceled;
            }
            world.answers.push((id.to_string(), action, true));
            if withdrawal_answer_lost(&mut world) {
                return Err(lost_answer());
            }
            return Ok(json_answer(url, 200, json!({ "ok": true })));
        }
        let done = fits && world.settle(id, to);
        world.answers.push((id.to_string(), action, done));
        if !done {
            return not_found(url);
        }
        match to {
            Standing::Accepted => world.start_game(id),
            Standing::Canceled => {
                let event = world.challenge_event("challengeCanceled", id);
                world.broadcast(&event);
            }
            Standing::Declined => {
                let event = world.challenge_event("challengeDeclined", id);
                world.broadcast(&event);
            }
            Standing::Open => {}
        }
        if to == Standing::Canceled && withdrawal_answer_lost(&mut world) {
            return Err(lost_answer());
        }
        Ok(json_answer(url, 200, json!({ "ok": true })))
    }
}
