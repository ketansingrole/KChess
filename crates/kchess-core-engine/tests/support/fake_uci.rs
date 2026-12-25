#![allow(
    clippy::disallowed_types,
    reason = "the core reads Lichess and Chess.com, and keeps the profile, as JSON; what it answers is typed by `core_api!`"
)]

use std::fs::OpenOptions;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(unix)]
const TERM_IGNORED: &str = "KCHESS_FAKE_UCI_TERM_IGNORED";

enum Kind {
    Infinite,
    Depth { depth: u32 },
    MoveTime(u64),
}

#[derive(Default)]
struct Search {
    position: String,
    multipv: usize,
    stop: Option<Arc<AtomicBool>>,
}

fn emit(line: &str) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{line}").expect("write a reply");
    out.flush().expect("flush a reply");
}

fn scripted(mode: &str, position: &str) -> (String, &'static str) {
    if mode == "review" {
        let count = position
            .split_once(" moves ")
            .map_or(0, |(_, moves)| moves.split_whitespace().count());
        let white_cp = if count >= 6 { 900 } else { 0 };
        let side_to_move_cp = if count.is_multiple_of(2) {
            white_cp
        } else {
            -white_cp
        };
        (format!("score cp {side_to_move_cp}"), "d8e7")
    } else if position.contains("R5K1 w") {
        ("score mate 1".to_string(), "a1a8")
    } else {
        ("score cp 31".to_string(), "e2e4 e7e5")
    }
}

const HUMAN_LINES: [(&str, &str); 5] = [
    ("score cp 40", "e2e4 e7e5"),
    ("score cp 25", "d2d4 d7d5"),
    ("score cp 0", "g1f3"),
    ("score cp -60", "a2a3"),
    ("score mate -1", "f2f3 e7e5"),
];

fn info(mode: &str, position: &str, depth: u32, rank: usize) {
    if mode == "human" {
        if let Some((score, pv)) = HUMAN_LINES.get(rank - 1) {
            emit(&format!(
                "info depth {depth} seldepth {depth} multipv {rank} {score} nodes 9 pv {pv}"
            ));
        }
        return;
    }
    if mode == "scoreless" {
        emit(&format!(
            "info depth {depth} seldepth {depth} multipv {rank} nodes 9 pv e2e4"
        ));
        return;
    }
    let (score, pv) = scripted(mode, position);
    emit(&format!(
        "info depth {depth} seldepth {depth} multipv {rank} {score} nodes 9 pv {pv}"
    ));
}

fn run_search(mode: String, position: String, multipv: usize, stop: Arc<AtomicBool>, kind: Kind) {
    let stalls = mode == "stall" || mode == "stall-late";
    let best = scripted(&mode, &position)
        .1
        .split_whitespace()
        .next()
        .unwrap_or("0000")
        .to_string();
    match kind {
        Kind::Infinite => {
            let mut depth = 1;
            while !stop.load(Ordering::SeqCst) {
                if mode != "burst" || depth == 1 {
                    for rank in 1..=multipv {
                        info(&mode, &position, depth, rank);
                    }
                }
                depth = (depth + 1).min(20);
                thread::sleep(Duration::from_millis(5));
            }
        }
        Kind::Depth { depth } => {
            let stall_here = stalls && depth >= STALL_MIN_DEPTH;
            info(&mode, &position, if stall_here { 1 } else { depth }, 1);
            if stall_here {
                while !stop.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(5));
                }
                if mode == "stall-late" {
                    thread::sleep(Duration::from_millis(300));
                }
            }
        }
        Kind::MoveTime(ms) => {
            let ranks = if mode == "human" { multipv } else { 1 };
            for rank in 1..=ranks {
                info(&mode, &position, 1, rank);
            }
            let started = Instant::now();
            while !stop.load(Ordering::SeqCst) && started.elapsed() < Duration::from_millis(ms) {
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
    emit(&format!("bestmove {best}"));
}

static QUICK: AtomicBool = AtomicBool::new(false);

const QUICK_MOVETIME_MS: u64 = 20;

const STALL_MIN_DEPTH: u32 = 18;

const SLOW_REVIEW_GO_DELAY: Duration = Duration::from_millis(20);

const CONTROLLER_LINE_LIMIT: usize = 1_000_000;

fn capped(ms: u64, quick: bool) -> u64 {
    if quick { ms.min(QUICK_MOVETIME_MS) } else { ms }
}

fn search_command(mode: &str, line: &str, state: &Mutex<Search>) {
    match line {
        "uci" => {
            emit("id name kchess-fake");
            emit("uciok");
        }
        "isready" => emit("readyok"),
        "stop" => {
            if let Some(flag) = &lock(state).stop {
                flag.store(true, Ordering::SeqCst);
            }
        }
        "go perft 1" => {
            emit("h1h2: 1");
            emit("Nodes searched: 1");
        }
        _ if line.starts_with("position ") => lock(state).position = line.to_string(),
        _ if line.starts_with("setoption name MultiPV value ") => {
            let value = line
                .rsplit(' ')
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            lock(state).multipv = value;
        }
        _ if line.starts_with("go ") => {
            let words: Vec<&str> = line.split_whitespace().collect();
            let number = |name: &str| {
                words
                    .iter()
                    .position(|word| *word == name)
                    .and_then(|at| words.get(at + 1))
                    .and_then(|value| value.parse::<u64>().ok())
            };
            let human_timed = mode == "human" && number("movetime").is_some();
            let kind = if words.contains(&"infinite") {
                Kind::Infinite
            } else if let Some(depth) = number("depth").filter(|_| !human_timed) {
                Kind::Depth {
                    depth: depth as u32,
                }
            } else {
                Kind::MoveTime(capped(
                    number("movetime").unwrap_or(0),
                    QUICK.load(Ordering::SeqCst),
                ))
            };
            let stop = Arc::new(AtomicBool::new(false));
            let (position, multipv) = {
                let mut search = lock(state);
                search.stop = Some(Arc::clone(&stop));
                (search.position.clone(), search.multipv.max(1))
            };
            let mode = mode.to_string();
            thread::spawn(move || run_search(mode, position, multipv, stop, kind));
        }
        _ => {}
    }
}

fn lock(state: &Mutex<Search>) -> std::sync::MutexGuard<'_, Search> {
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let named = args.next();
    let started_as_copy = named.is_none();
    let mode = named
        .or_else(|| {
            let exe = std::env::current_exe().ok()?;
            let stem = exe.file_stem()?.to_str()?;
            Some(stem.strip_prefix("engine-")?.to_string())
        })
        .unwrap_or_else(|| "handshake".to_string());
    let slow_review = mode == "slow-review";
    let mode = if slow_review {
        "review".to_string()
    } else {
        mode
    };
    let mode = if mode == "quick" {
        QUICK.store(true, Ordering::SeqCst);
        "search".to_string()
    } else {
        mode
    };
    let log = args.next().or_else(|| {
        let exe = std::env::current_exe().ok()?;
        started_as_copy.then(|| exe.with_extension("log").display().to_string())
    });
    let searching = matches!(
        mode.as_str(),
        "search" | "burst" | "review" | "stall" | "stall-late" | "scoreless" | "human"
    );
    let state = Mutex::new(Search::default());

    #[cfg(unix)]
    if mode == "ignore-term" && kchess_host::env::var_os(TERM_IGNORED).is_none() {
        use std::os::unix::process::CommandExt as _;
        let exe = std::env::current_exe().expect("the fake engine's path");
        let mut again = std::process::Command::new("/bin/sh");
        again
            .args(["-c", "trap '' TERM; exec \"$0\" \"$@\""])
            .arg(exe)
            .arg(&mode)
            .args(&log)
            .env(TERM_IGNORED, "1");
        panic!("the fake engine could not run again: {}", again.exec());
    }

    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if let Some(path) = &log {
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .expect("open the fake engine's command log");
            file.write_all(format!("{line}\n").as_bytes())
                .expect("write the fake engine's command log");
        }
        if line == "quit" {
            break;
        }
        #[cfg(unix)]
        if mode == "mute" && line.starts_with("go") {
            use std::os::unix::process::CommandExt as _;
            let exe = std::env::current_exe().expect("the fake engine's path");
            let again = std::process::Command::new("/bin/sh")
                .args(["-c", "exec \"$0\" silent 1>&-"])
                .arg(exe)
                .exec();
            panic!("the fake engine could not run again: {again}");
        }
        if searching {
            if slow_review && line.starts_with("go ") {
                thread::sleep(SLOW_REVIEW_GO_DELAY);
            }
            search_command(&mode, &line, &state);
            continue;
        }
        if mode == "long-line" {
            emit(&"x".repeat(CONTROLLER_LINE_LIMIT + 1));
        }
        let reply = match (mode.as_str(), line.as_str()) {
            ("silent", _) => None,
            ("no-readyok", "uci") => Some("uciok"),
            ("no-readyok", _) => None,
            ("stop-ack", "stop") => Some("bestmove e2e4"),
            (_, "uci") => Some("uciok"),
            (_, "isready") => Some("readyok"),
            _ => None,
        };
        if let Some(reply) = reply {
            emit(reply);
        }
    }
}
