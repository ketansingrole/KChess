mod bulk;
mod chat;
mod correspondence;
mod live;
mod tournaments;

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use crate::lichess_sim::{self, MoveFate, SimLichess};
use crate::signed_in::{self, Profile};
use kchess_core::Core;
use serde_json::{Value, json};
use tokio::time::Instant;

const DEADLINE: Duration = Duration::from_secs(30 * 60);
const SETTLE: Duration = Duration::from_secs(120);

fn paused<F: Future<Output = ()>>(body: F) {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(body);
}

fn open(sim: &SimLichess) -> Profile {
    signed_in::open_simulated(
        lichess_sim::ORIGIN,
        Arc::new(sim.clone()) as Arc<dyn kchess_core::net::Transport>,
    )
}

fn tracing() -> bool {
    kchess_host::env::var_os("SIM_TRACE").is_some()
}

async fn settles(what: impl Fn() -> String, mut done: impl AsyncFnMut() -> bool) {
    let since = Instant::now();
    while !done().await {
        assert!(since.elapsed() < SETTLE, "{}", what());
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

fn board(profile: &Profile, id: &str) -> (Vec<String>, String) {
    let mut finished: Option<String> = None;
    for (name, event) in profile.host.events.lock().unwrap().iter().rev() {
        if name != "online:event" {
            continue;
        }
        if event["type"] == json!("gameFinish") && event["game"]["gameId"] == json!(id) {
            let status = event["game"]["status"]["name"]
                .as_str()
                .unwrap_or("finished");
            finished.get_or_insert_with(|| status.to_string());
            continue;
        }
        if event["id"] != json!(id) {
            continue;
        }
        let state = match event["type"].as_str() {
            Some("gameFull") => &event["state"],
            Some("gameState") => event,
            _ => continue,
        };
        let moves = state["moves"]
            .as_str()
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let status = state["status"].as_str().unwrap_or_default().to_string();
        return (moves, finished.unwrap_or(status));
    }
    (Vec::new(), finished.unwrap_or_default())
}

fn replaced(profile: &Profile, id: &str) -> bool {
    let events = profile.events();
    let ours = |event: &Value| {
        event["id"] == json!(id) && matches!(event["type"].as_str(), Some("gameFull" | "gameState"))
    };
    let Some(last) = events
        .iter()
        .rposition(|(name, event)| name == "online:event" && ours(event))
    else {
        return false;
    };
    events[last..].iter().any(|(name, event)| {
        name == "online:event" && event["type"] == json!("gameFull") && event["id"] != json!(id)
    })
}

async fn assert_help_locked(core: &Core, sim: &SimLichess, context: &dyn Fn() -> String) {
    let assistance = core.call("assistanceStatus", vec![]).await.unwrap();
    let live = sim.live_games();
    assert!(
        live.is_empty() || assistance != json!("allowed"),
        "help was lent while {live:?} was on: {}",
        context()
    );
}

async fn assert_help_returns(core: &Core, context: &dyn Fn() -> String) {
    let last = std::cell::RefCell::new(Value::Null);
    settles(
        || {
            format!(
                "help still {} after the games ended: {}",
                last.borrow(),
                context()
            )
        },
        async || {
            let status = core.call("assistanceStatus", vec![]).await.unwrap();
            let allowed = status == json!("allowed");
            *last.borrow_mut() = status;
            allowed
        },
    )
    .await;
}

#[derive(Debug, Default)]
struct Live {
    tries: BTreeMap<&'static str, usize>,
    outcomes: Vec<(&'static str, Result<(), String>)>,
    left: usize,
    ended_away: bool,
}

async fn resume(profile: &Profile, sim: &SimLichess, id: &str, started: Instant) -> bool {
    loop {
        let outcome = if sim.correspondence(id) {
            let opened = profile
                .core
                .call("openGame", vec![json!("Alice"), json!(id)])
                .await;
            match opened {
                Ok(_) => return true,
                Err(_) if sim.over(id) => return false,
                Err(cause) => Err(cause),
            }
        } else {
            profile.core.call("resumeOnline", vec![]).await
        };
        match &outcome {
            Ok(resumed) if resumed["id"] == json!(id) => return true,
            Ok(resumed) if resumed["id"].is_string() && sim.over(id) => return false,
            Ok(Value::Null) => {
                assert!(sim.over(id), "no game to resume while Lichess has {id} on");
                return false;
            }
            _ => {}
        }
        let logs: Vec<String> = profile.host.logs.lock().unwrap().clone();
        assert!(
            started.elapsed() < DEADLINE,
            "{id} never resumed: {outcome:?}; Lichess was last asked {:?}; the core logged \
             last {:?}",
            sim.seen().iter().rev().take(8).collect::<Vec<_>>(),
            logs.iter().rev().take(8).collect::<Vec<_>>()
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn play_live(
    profile: &Profile,
    sim: &SimLichess,
    id: &str,
    script: &[&'static str],
    rng: &mut kchess_testkit::random::Rng,
) -> Live {
    let core = Arc::clone(&profile.core);
    let mut run = Live::default();
    let started = Instant::now();
    let mut tried_at: Option<usize> = None;
    loop {
        let (moves, status) = board(profile, id);
        if status == "mate" {
            break;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "the board of {id} is stuck at {moves:?} ({status}) while Lichess has {:?} \
             (faults {:?}, run {run:?}, unanswered paths {:?})",
            sim.played(id),
            sim.faults(),
            sim.unknown(),
        );
        assert_help_locked(&core, sim, &|| format!("{run:?}")).await;
        let ply = moves.len();
        if ply.is_multiple_of(2) && ply < script.len() && tried_at != Some(ply) {
            let uci = script[ply];
            *run.tries.entry(uci).or_default() += 1;
            let call = || core.call("playOnline", vec![json!(id), json!(uci)]);
            let outcomes = if rng.chance(15) {
                let (first, second) = futures_util::future::join(call(), call()).await;
                vec![first, second]
            } else {
                vec![call().await]
            };
            for outcome in outcomes {
                run.outcomes
                    .push((uci, outcome.map(|_| ()).map_err(|cause| cause.message)));
            }
            tried_at = Some(ply);
        }
        tokio::time::sleep(Duration::from_millis(50 + rng.below(400) as u64)).await;
        let failed = run
            .outcomes
            .iter()
            .rev()
            .take_while(|(uci, _)| script.get(ply) == Some(uci))
            .all(|(_, outcome)| outcome.is_err());
        if tried_at == Some(ply) && failed && board(profile, id).0.len() == ply && rng.chance(5) {
            tried_at = None;
        }
        if rng.chance(2) {
            run.left += 1;
            core.call("cancelOnline", vec![]).await.unwrap();
            assert_help_locked(&core, sim, &|| format!("left: {run:?}")).await;
            tokio::time::sleep(Duration::from_millis(rng.below(5_000) as u64)).await;
            assert_help_locked(&core, sim, &|| format!("away: {run:?}")).await;
            if !resume(profile, sim, id, started).await {
                run.ended_away = true;
                break;
            }
            tried_at = None;
        }
    }
    run
}

async fn check_live(
    profile: &Profile,
    sim: &SimLichess,
    id: &str,
    script: &[&'static str],
    run: &Live,
) {
    let context = || {
        format!(
            "{id}: faults {:?}, run {run:?}, asked {:?}",
            sim.faults(),
            sim.seen()
                .iter()
                .filter(|s| s.path.contains(id))
                .map(|s| (s.method.clone(), s.path.clone(), s.at, s.status))
                .collect::<Vec<_>>()
        )
    };
    assert!(sim.over(id), "{}", context());
    if !run.ended_away {
        settles(
            || {
                format!(
                    "the board stayed at {:?} after the game ended: {}",
                    board(profile, id).0,
                    context()
                )
            },
            async || board(profile, id).0 == sim.played(id) || replaced(profile, id),
        )
        .await;
    }
    let sent = sim.moves();
    let sent: Vec<_> = sent.iter().filter(|sent| sent.game == id).collect();
    for uci in script {
        let count = sent.iter().filter(|sent| sent.uci == *uci).count();
        let tries = run.tries.get(uci).copied().unwrap_or(0);
        assert!(
            count <= tries,
            "{uci} sent {count} times in {tries} tries: {}",
            context()
        );
    }
    let phone = sim.phone_moves();
    let phoned = |uci: &str| {
        phone
            .iter()
            .any(|(game, ply, _)| game == id && script.get(*ply) == Some(&uci))
    };
    for sent in sent.iter().filter(|sent| !phoned(&sent.uci)) {
        if sent.fate == MoveFate::Refused {
            let tries = run.tries.get(sent.uci.as_str()).copied().unwrap_or(0);
            assert!(
                tries > 1,
                "{} refused at ply {} though the player tried it once: {}",
                sent.uci,
                sent.ply,
                context()
            );
        }
    }
}
