use std::time::Duration;

use kchess_testkit::random::{self, Rng};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{assert_help_returns, board, check_live, open, paused, play_live, settles, tracing};
use crate::lichess_sim::teams::Team;
use crate::lichess_sim::{SimLichess, SwissPlayer, battle_title};
use crate::signed_in::Profile;

#[derive(Clone, Copy, Debug, PartialEq)]
enum System {
    Arena,
    Swiss,
    TeamBattle,
    TeamArena,
}

impl System {
    fn name(self) -> &'static str {
        match self {
            System::Arena | System::TeamBattle | System::TeamArena => "arena",
            System::Swiss => "swiss",
        }
    }

    fn id(self) -> &'static str {
        match self {
            System::Arena => "Arena123",
            System::Swiss => "Swiss123",
            System::TeamBattle => "Battle12",
            System::TeamArena => "TeamAren",
        }
    }

    fn pairs_as_arena(self) -> bool {
        self != System::Swiss
    }
}

const LENGTH: Duration = Duration::from_secs(4 * 60);
const ROUNDS: usize = 5;
const EVENT_TEAM: &str = "club";
const ROUND_INTERVAL: Duration = Duration::from_secs(20);
const SCHOLAR: [&str; 7] = ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"];
const OVERTIME: Duration = Duration::from_secs(30 * 60);

#[derive(Debug)]
struct Run {
    system: System,
    steps: Vec<String>,
}

async fn place_kept(profile: &Profile, system: System) -> Option<bool> {
    let joined = profile.core.call("joinedTournaments", vec![]).await.ok()?;
    Some(
        joined
            .as_array()?
            .iter()
            .any(|entry| entry["id"] == json!(system.id())),
    )
}

async fn battle_team(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run) -> String {
    let system = run.system;
    let battle = sim.battle().expect("a battle");
    let mut failures = Vec::new();
    loop {
        assert!(
            failures.len() < 100,
            "the battle never read: {:?}, faults {:?}",
            failures.iter().rev().take(3).collect::<Vec<_>>(),
            sim.faults()
        );
        let args = vec![
            json!(system.name()),
            json!(system.id()),
            json!("Alice"),
            json!(1),
        ];
        let detail = profile.core.call("tournament", args).await;
        if let Ok(detail) = &detail {
            let read = &detail["teamBattle"];
            let names: Vec<(Value, Value)> = read["teams"]
                .as_array()
                .map(|teams| {
                    teams
                        .iter()
                        .map(|team| (team["id"].clone(), team["name"].clone()))
                        .collect()
                })
                .unwrap_or_default();
            let sent: Vec<(Value, Value)> = battle
                .teams
                .iter()
                .map(|(id, name, _)| (json!(id), json!(name)))
                .collect();
            assert_eq!(
                names,
                sent,
                "the battle's teams read as {read}: {run:?}, faults {:?}",
                sim.faults()
            );
            let with: Vec<String> = read["joinWith"]
                .as_array()
                .map(|teams| {
                    teams
                        .iter()
                        .filter_map(|team| team.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(with, battle.alices, "the teams to join with: {read}");
            let team = with[rng.below(with.len())].clone();
            run.step(format!("join with {team}"));
            return team;
        }
        failures.push(detail);
        tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await;
    }
}

async fn join(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run) -> bool {
    let system = run.system;
    let team = if system == System::TeamBattle {
        Some(battle_team(profile, sim, rng, run).await)
    } else {
        None
    };
    if system == System::TeamArena {
        team_verdict(profile, sim, rng, run).await;
    }
    loop {
        let mut args = vec![
            json!(system.name()),
            json!(system.id()),
            json!("Alice"),
            Value::Null,
        ];
        if let Some(team) = &team {
            args.push(json!(team));
        }
        let joined = profile.core.call("joinTournament", args).await;
        run.step(format!("join: {joined:?}"));
        if joined.is_err() && sim.event_finished() {
            return false;
        }
        if let Err(cause) = &joined
            && cause.kind == Some(kchess_contracts::ErrorKind::Refused)
            && let Some(team) = sim.event_team()
            && !sim.in_team(&team, "Alice")
        {
            run.step(format!("told: {}", cause.message));
            join_team(profile, sim, rng, run, &team).await;
            continue;
        }
        if let Err(cause) = &joined {
            assert_ne!(
                cause.kind,
                Some(kchess_contracts::ErrorKind::Refused),
                "Lichess refused a join: {run:?}, faults {:?}",
                sim.faults()
            );
        }
        if joined == Ok(json!(true)) {
            assert_eq!(
                place_kept(profile, system).await,
                Some(true),
                "a join that succeeded is not kept: {run:?}"
            );
            return true;
        }
        if sim.event_finished() {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await;
    }
}

async fn join_team(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run, team: &str) {
    let about = sim.teams().team(team).cloned().expect("the event's team");
    let message =
        (!about.open).then_some("I would like to play in the club's Swiss events, please.");
    for _ in 0..200 {
        let args = vec![
            json!("Alice"),
            json!(team),
            json!(message),
            json!(about.password),
        ];
        let joined = profile.core.call("joinTeam", args).await;
        run.step(format!("join team: {joined:?}"));
        match joined {
            Ok(Value::Bool(true)) => break,
            Err(cause) if cause.kind == Some(kchess_contracts::ErrorKind::Refused) => {
                panic!("the team turned Alice away: {run:?}")
            }
            _ => tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await,
        }
    }
    for _ in 0..200 {
        let read = profile
            .core
            .call("team", vec![json!(team), json!("Alice")])
            .await;
        if read
            .as_ref()
            .is_ok_and(|read| read["joined"] == json!(true))
        {
            run.step("in the team".to_string());
            return;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    panic!("never let into the team: {run:?}, teams {:?}", sim.teams());
}

async fn pause(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run) -> bool {
    let system = run.system;
    loop {
        let args = vec![json!(system.name()), json!(system.id()), json!("Alice")];
        let left = profile.core.call("leaveTournament", args).await;
        run.step(format!("pause: {left:?}"));
        if left == Ok(json!(true)) {
            assert_eq!(
                place_kept(profile, system).await,
                Some(false),
                "a pause that succeeded left the place kept: {run:?}"
            );
            return true;
        }
        if sim.event_finished() {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await;
    }
}

impl Run {
    fn step(&mut self, step: String) {
        self.steps.push(step);
    }
}

fn event_team(rng: &mut Rng) -> Team {
    let open = rng.chance(50);
    let mut members = vec![("Carol".to_string(), 0)];
    if rng.chance(50) {
        members.push(("Alice".to_string(), 0));
    }
    Team {
        id: EVENT_TEAM.into(),
        name: "Club".into(),
        open,
        password: (open && rng.chance(50)).then(|| "rook".to_string()),
        leaders: vec!["Carol".into()],
        members,
        requests: Vec::new(),
        public_members: true,
        arenas: Vec::new(),
        swiss: Vec::new(),
        accepts_after: (!open).then(|| 10_000 + rng.below(120_000) as i64),
    }
}

async fn team_verdict(profile: &Profile, sim: &SimLichess, rng: &mut Rng, run: &mut Run) {
    let mut joined_team = false;
    for _ in 0..200 {
        let args = vec![
            json!("arena"),
            json!(System::TeamArena.id()),
            json!("Alice"),
            json!(1),
        ];
        if let Ok(detail) = profile.core.call("tournament", args).await {
            let accepted = &detail["verdicts"]["accepted"];
            run.step(format!("verdicts: {}", detail["verdicts"]));
            if accepted == &json!(true) {
                assert!(
                    sim.in_team(EVENT_TEAM, "Alice") || sim.event_joined(),
                    "told she may join though not in the team: {run:?}"
                );
                return;
            }
            if !joined_team && accepted == &json!(false) {
                join_team(profile, sim, rng, run, EVENT_TEAM).await;
                joined_team = true;
            }
        }
        tokio::time::sleep(Duration::from_millis(1_000 + rng.below(4_000) as u64)).await;
    }
    panic!(
        "never told she may join: {run:?}, faults {:?}",
        sim.faults()
    );
}

fn simulate(seed: u64, rng: &mut Rng, system: System) {
    paused(async {
        let started = Instant::now();
        let sim = match system {
            System::Arena => {
                SimLichess::new(seed).with_arena(system.id(), LENGTH, SCHOLAR.to_vec())
            }
            System::TeamBattle => {
                let count = 2 + rng.below(3);
                let teams: Vec<(String, String, Option<String>)> = (0..count)
                    .map(|n| {
                        let flair = rng.chance(50).then(|| "activity.lichess".to_string());
                        (format!("team-{n}"), format!("Team {n}"), flair)
                    })
                    .collect();
                let mut alices = vec![teams[rng.below(count)].0.clone()];
                if rng.chance(30) {
                    let other = teams[rng.below(count)].0.clone();
                    if !alices.contains(&other) {
                        alices.push(other);
                    }
                }
                alices.sort();
                let others: Vec<(String, String, u64)> = teams
                    .iter()
                    .flat_map(|(team, _, _)| {
                        (0..rng.below(8))
                            .map(|n| (team.clone(), format!("{team}-p{n}"), rng.below(30) as u64))
                            .collect::<Vec<_>>()
                    })
                    .collect();
                SimLichess::new(seed)
                    .with_arena(system.id(), LENGTH, SCHOLAR.to_vec())
                    .with_battle(teams, alices, others)
            }
            System::Swiss => {
                let field: Vec<SwissPlayer> = (0..rng.below(7))
                    .map(|n| SwissPlayer {
                        name: format!("Player{n}"),
                        points: rng.below(2 * ROUNDS + 1) as f64 / 2.0,
                        tie_break: rng.below(80) as f64 / 4.0,
                        rating: 1200 + rng.below(1200) as u32,
                        title: rng.chance(20).then(|| "IM".to_string()),
                    })
                    .collect();
                SimLichess::new(seed)
                    .with_swiss(system.id(), ROUNDS, ROUND_INTERVAL, SCHOLAR.to_vec())
                    .with_teams(vec![event_team(rng)])
                    .with_event_team(EVENT_TEAM)
                    .with_swiss_field(field)
            }
            System::TeamArena => SimLichess::new(seed)
                .with_arena(system.id(), LENGTH, SCHOLAR.to_vec())
                .with_teams(vec![event_team(rng)])
                .with_event_team(EVENT_TEAM),
        };
        let profile = open(&sim);
        let core = &profile.core;
        let mut run = Run {
            system,
            steps: Vec::new(),
        };
        settles(
            || "the first check never answered".to_string(),
            async || core.call("resumeOnline", vec![]).await == Ok(Value::Null),
        )
        .await;
        let challenges_wanted = rng.chance(50);
        let account = if challenges_wanted { "Alice" } else { "" };
        core.call("stayConnected", vec![json!(account)])
            .await
            .unwrap();
        run.step(format!("challenges wanted: {challenges_wanted}"));
        let mut joined = join(&profile, &sim, rng, &mut run).await;
        let mut played: Vec<String> = Vec::new();
        loop {
            let context = |run: &Run| {
                format!(
                    "faults {:?}, paired {:?}, place {:?}, log {:?}, run {run:?}, Lichess was \
                     last asked {:?}",
                    sim.faults(),
                    sim.event_games(),
                    sim.event_place(),
                    sim.event_log(),
                    sim.seen().iter().rev().take(10).collect::<Vec<_>>()
                )
            };
            if system.pairs_as_arena() && joined && sim.event_pairs() {
                let status = core.call("assistanceStatus", vec![]).await.unwrap();
                assert_ne!(
                    status,
                    json!("allowed"),
                    "help was lent while in the arena: {}",
                    context(&run)
                );
            }
            let next = sim
                .event_games()
                .into_iter()
                .find(|id| !played.contains(id));
            if let Some(id) = next {
                settles(
                    || format!("pairing {id} never reached the board: {}", context(&run)),
                    async || board(&profile, &id).1 == "started",
                )
                .await;
                let live = play_live(&profile, &sim, &id, &SCHOLAR, rng).await;
                check_live(&profile, &sim, &id, &SCHOLAR, &live).await;
                run.step(format!("played {id}: {live:?}"));
                played.push(id);
                if rng.chance(25) && !sim.event_finished() {
                    joined = !pause(&profile, &sim, rng, &mut run).await;
                    tokio::time::sleep(Duration::from_millis(rng.below(30_000) as u64)).await;
                    if !sim.event_finished() {
                        joined = join(&profile, &sim, rng, &mut run).await;
                    }
                }
                continue;
            }
            if sim.event_finished() {
                break;
            }
            assert!(
                started.elapsed() < LENGTH + OVERTIME,
                "the arena never ended: {}",
                context(&run)
            );
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let context = || format!("faults {:?}, run {run:?}", sim.faults());
        if tracing() {
            eprintln!(
                "{} requests, at {:?}, unanswered {:?}, paired {:?}, log {:?}, {}",
                sim.seen().len(),
                Instant::now() - started,
                sim.unknown(),
                sim.event_games(),
                sim.event_log(),
                context()
            );
        }
        for id in sim.event_games() {
            assert!(sim.over(&id), "{id} is still on: {}", context());
        }
        if rng.chance(50) {
            settles(
                || format!("the finished event is still kept: {}", context()),
                async || {
                    let (name, id) = (json!(system.name()), json!(system.id()));
                    let args = vec![name, id, json!("Alice"), json!(1)];
                    core.call("tournament", args).await.is_ok()
                        && place_kept(&profile, system).await == Some(false)
                },
            )
            .await;
        }
        if system == System::TeamBattle {
            check_battle_standings(&profile, &sim, &context).await;
        }
        if system == System::Swiss {
            check_swiss_standings(&profile, &sim, &context).await;
        }
        assert_help_returns(core, &context).await;
        core.close().await;
    });
}

async fn check_swiss_standings(profile: &Profile, sim: &SimLichess, context: &dyn Fn() -> String) {
    let want: Vec<Value> = sim
        .swiss_results()
        .into_iter()
        .map(|line| {
            let mut row = json!({ "rank": line["rank"], "name": line["username"],
                                  "rating": line["rating"], "score": line["points"] });
            if let Some(title) = line.get("title") {
                row["title"] = title.clone();
            }
            row
        })
        .collect();
    let mut failures = Vec::new();
    for _ in 0..100 {
        let args = vec![
            json!("swiss"),
            json!(System::Swiss.id()),
            json!("Alice"),
            json!(1),
        ];
        match profile.core.call("tournament", args).await {
            Ok(read) => {
                assert_eq!(
                    read["standing"],
                    json!(want),
                    "the standings: {}",
                    context()
                );
                return;
            }
            Err(cause) => failures.push(cause),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    panic!("the standings never read: {failures:?}, {}", context());
}

async fn check_battle_standings(profile: &Profile, sim: &SimLichess, context: &dyn Fn() -> String) {
    let want: Vec<Value> = sim
        .battle_standings()
        .into_iter()
        .map(|(rank, id, score, players)| {
            let players: Vec<Value> = players
                .into_iter()
                .map(|(name, score)| match battle_title(score) {
                    Some(title) => json!({ "name": name, "title": title, "score": score }),
                    None => json!({ "name": name, "score": score }),
                })
                .collect();
            json!({ "rank": rank, "id": id, "score": score, "players": players })
        })
        .collect();
    let mut failures = Vec::new();
    for _ in 0..100 {
        let read = profile
            .core
            .call("tournamentTeams", vec![json!(System::TeamBattle.id())])
            .await;
        match read {
            Ok(read) => {
                assert_eq!(read, json!(want), "the battle's standings: {}", context());
                return;
            }
            Err(cause) => failures.push(cause),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    panic!(
        "the battle's standings never read: {failures:?}, {}",
        context()
    );
}

#[test]
fn random_arenas_bring_every_pairing_to_the_board() {
    random::check(10, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, System::Arena);
    });
}

#[test]
fn random_swiss_events_bring_every_pairing_to_the_board() {
    random::check(10, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, System::Swiss);
    });
}

#[test]
fn random_team_battles_bring_every_pairing_to_the_board() {
    random::check(10, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, System::TeamBattle);
    });
}

#[test]
fn random_team_arenas_bring_every_pairing_to_the_board() {
    random::check(10, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, System::TeamArena);
    });
}
