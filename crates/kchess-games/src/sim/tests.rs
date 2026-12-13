use std::hash::{DefaultHasher, Hash, Hasher};

use kchess_domain::games::Setup;
use kchess_domain::games::local::LocalGame;
use shakmaty::{CastlingMode, Position};

use super::*;
use crate::controller::{Outcome, SessionId, Verdict};
use crate::local::{LocalContext, LocalController, LocalInput};

fn hashed(value: &impl Debug) -> u64 {
    let mut hasher = DefaultHasher::new();
    format!("{value:?}").hash(&mut hasher);
    hasher.finish()
}

fn local_world() -> World<LocalController> {
    World {
        context: Box::new(|now| LocalContext { now: now as f64 }),
        choose: Box::new(|rng, controller: &LocalController, seen| {
            let game = controller.game();
            if game.over() {
                return LocalInput::Start {
                    setup: Setup::standard(),
                    clock: None,
                };
            }
            if rng.below(12) == 0 {
                return LocalInput::Takeback;
            }
            let legal = game.board().position().legal_moves();
            let chosen = &legal[rng.below(legal.len() as u64) as usize];
            LocalInput::Move {
                uci: chosen.to_uci(CastlingMode::Standard).to_string(),
                seen,
            }
        }),
        answer: Box::new(|_| None),
        digest: Box::new(|controller: &LocalController| hashed(controller.game().state())),
    }
}

fn local(seed: u64) -> Sim<LocalController> {
    let game = LocalGame::resume(None, 0.0).unwrap();
    Sim::new(
        seed,
        2,
        Faults {
            max_tick_ms: 3_000,
            ..Faults::default()
        },
        LocalController::new(SessionId::new(1), game),
        local_world(),
    )
}

#[test]
fn replaying_a_seed_reproduces_every_input_effect_and_state() {
    for seed in [1, 42, 0xDEAD_BEEF] {
        let mut first = local(seed);
        let mut again = local(seed);
        first.run(200);
        again.run(200);
        assert_eq!(first.journal(), again.journal(), "seed {seed}");
        assert_eq!(
            first.controller().game().state(),
            again.controller().game().state()
        );
    }
    let mut one = local(1);
    let mut two = local(2);
    one.run(50);
    two.run(50);
    assert_ne!(one.journal(), two.journal());
}

#[test]
fn two_clients_with_lagging_boards_see_their_stale_moves_refused() {
    let mut sim = local(7);
    sim.run(300);
    let refused = sim
        .journal()
        .iter()
        .filter(|entry| matches!(entry, Entry::Stepped { verdict, .. } if verdict.contains("StaleBoard")))
        .count();
    let applied = sim
        .journal()
        .iter()
        .filter(|entry| matches!(entry, Entry::Stepped { verdict, .. } if verdict == "Applied"))
        .count();
    assert!(
        refused > 0,
        "two clients should race at least once in 300 steps"
    );
    assert!(applied > refused);
}

#[test]
fn the_clock_only_moves_forward() {
    let mut sim = local(3);
    let mut last = 0;
    for _ in 0..50 {
        sim.run(1);
        assert!(sim.now_ms() >= last);
        last = sim.now_ms();
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Probe {
    Think,
    Engine { search: u64, best: String },
}

#[derive(Clone, Debug, PartialEq)]
struct Search(u64);

struct Analyst {
    revision: Revision,
    search: u64,
    shown: Vec<String>,
}

impl Controller for Analyst {
    type Input = Probe;
    type Context = ();
    type Effect = Search;
    type Refusal = ();

    fn session(&self) -> SessionId {
        SessionId::new(9)
    }

    fn revision(&self) -> Revision {
        self.revision
    }

    fn step(&mut self, input: Probe, _: &()) -> Outcome<Search, ()> {
        let effects = match input {
            Probe::Think => {
                self.search += 1;
                vec![Search(self.search)]
            }
            Probe::Engine { search, best } if search == self.search => {
                self.shown.push(best);
                Vec::new()
            }
            Probe::Engine { .. } => {
                return Outcome::issued(
                    self.session(),
                    self.revision,
                    Verdict::Unchanged,
                    Vec::new(),
                );
            }
        };
        self.revision = self.revision.next();
        Outcome::issued(self.session(), self.revision, Verdict::Applied, effects)
    }
}

fn analyst() -> Sim<Analyst> {
    let world = World {
        context: Box::new(|_| ()),
        choose: Box::new(|_, _: &Analyst, _| Probe::Think),
        answer: Box::new(|issued: &Issued<Search>| {
            Some(Probe::Engine {
                search: issued.effect.0,
                best: format!("bestmove {}", issued.effect.0),
            })
        }),
        digest: Box::new(|analyst: &Analyst| hashed(&analyst.shown)),
    };
    let controller = Analyst {
        revision: Revision::FIRST,
        search: 0,
        shown: Vec::new(),
    };
    Sim::new(5, 1, Faults::default(), controller, world)
}

#[test]
fn a_deliberately_late_engine_reply_is_ignored_once_a_newer_search_began() {
    let mut sim = analyst();
    sim.delay_next_answer(3);
    sim.send(ClientId(0), Probe::Think);
    sim.send(ClientId(0), Probe::Think);
    sim.settle(5);
    assert_eq!(sim.controller().shown, ["bestmove 2"]);
    let late = sim
        .journal()
        .iter()
        .any(|entry| matches!(entry, Entry::Late { due, .. } if *due == 4));
    assert!(late, "{:#?}", sim.journal());
    let ignored = sim.journal().iter().rev().find_map(|entry| match entry {
        Entry::Stepped { verdict, .. } => Some(verdict.clone()),
        _ => None,
    });
    assert_eq!(ignored.as_deref(), Some("Unchanged"));
}

#[test]
fn a_lost_answer_never_arrives_and_is_recorded() {
    let mut sim = analyst();
    sim.lose_next_answer();
    sim.send(ClientId(0), Probe::Think);
    sim.settle(10);
    assert!(sim.controller().shown.is_empty());
    assert_eq!(sim.pending(), 0);
    assert!(
        sim.journal()
            .iter()
            .any(|entry| matches!(entry, Entry::Lost { .. }))
    );
}

#[test]
fn a_held_answer_waits_for_its_barrier() {
    let mut sim = analyst();
    sim.hold(|_| true);
    sim.send(ClientId(0), Probe::Think);
    sim.settle(10);
    assert!(sim.controller().shown.is_empty());
    assert_eq!(sim.pending(), 1);
    sim.release();
    sim.settle(1);
    assert_eq!(sim.controller().shown, ["bestmove 1"]);
}

#[test]
fn a_local_game_issues_no_answers_so_nothing_waits() {
    let mut sim = local(11);
    sim.run(40);
    assert_eq!(sim.pending(), 0);
    let effects = sim
        .journal()
        .iter()
        .any(|entry| matches!(entry, Entry::Stepped { effects, .. } if !effects.is_empty()));
    assert!(effects);
}
