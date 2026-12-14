use kchess_domain::training::data::data;
use kchess_domain::training::rush::RushChoice;

use super::*;
use crate::sim::{Entry, Faults, Sim, World};

fn puzzle(index: u32) -> Puzzle {
    serde_json::from_value(serde_json::json!({
        "id": format!("p{index}"),
        "rating": 1000 + index,
        "plays": 1,
        "themes": [],
        "fen": "6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1",
        "lastMove": null,
        "solution": ["a1a8"],
        "gameId": "",
    }))
    .expect("a puzzle")
}

fn run(choice: RushChoice, puzzles: u32) -> RushController {
    RushController::new(
        SessionId::new(1),
        data().rush_configs[&choice].clone(),
        (0..puzzles).map(puzzle).collect(),
        0.,
    )
}

fn step(run: &mut RushController, input: RushInput, now: f64) -> Vec<RushEffect> {
    run.step(input, &RushContext { now })
        .effects
        .into_iter()
        .map(|issued| issued.effect)
        .collect()
}

fn shown(effects: &[RushEffect]) -> Option<&str> {
    effects.iter().find_map(|effect| match effect {
        RushEffect::Show(puzzle) => Some(puzzle.id.as_str()),
        _ => None,
    })
}

#[test]
fn a_solved_puzzle_scores_once_and_the_next_follows_the_pause() {
    let mut run = run(RushChoice::Storm, 3);
    assert_eq!(shown(&step(&mut run, RushInput::Begin, 0.)), Some("p0"));
    step(&mut run, RushInput::Moved { correct: true }, 500.);
    let solved = RushInput::Done { solved: true };
    let pause = RushEffect::Pause {
        after: 0,
        solved: true,
    };
    assert_eq!(step(&mut run, solved, 600.), [pause]);
    let again = run.step(solved, &RushContext { now: 700. });
    assert_eq!(
        again.verdict,
        Verdict::Refused(RushRefusal::BetweenPuzzles),
        "the same puzzle told twice"
    );
    assert_eq!(run.state().score, 1.);
    let next = RushInput::Next { after: 0 };
    assert_eq!(shown(&step(&mut run, next, 850.)), Some("p1"));
    assert!(step(&mut run, next, 900.).is_empty(), "a pause ends once");
    assert_eq!(run.index(), 1);
}

#[test]
fn a_move_after_the_clock_ran_out_ends_the_run_unscored() {
    let mut run = run(RushChoice::Storm, 3);
    let limit = run.state().time_left_ms.expect("a clock");
    step(&mut run, RushInput::Begin, 0.);
    let late = step(&mut run, RushInput::Moved { correct: true }, limit + 1.);
    assert_eq!(late, [RushEffect::Ended]);
    assert_eq!(run.state().moves, 0.);
    assert_eq!(run.state().time_left_ms, Some(0.));
    assert_eq!(run.state().over, Some(RushEnd::Time));
    let outcome = run.step(RushInput::End, &RushContext { now: limit + 9. });
    assert_eq!(outcome.verdict, Verdict::Refused(RushRefusal::Over));
    assert!(outcome.effects.is_empty(), "a run ends once");
    assert_eq!(run.elapsed(), limit + 1.);
}

#[test]
fn a_skipped_puzzle_scores_nothing_and_its_late_answer_is_refused() {
    let mut run = run(RushChoice::Streak, 3);
    step(&mut run, RushInput::Begin, 0.);
    assert!(run.can_skip());
    assert_eq!(shown(&step(&mut run, RushInput::Skip, 100.)), Some("p1"));
    assert!(!run.can_skip());
    let late = run.step(RushInput::Next { after: 0 }, &RushContext { now: 150. });
    assert_eq!(late.verdict, Verdict::Refused(RushRefusal::BetweenPuzzles));
    let again = run.step(RushInput::Skip, &RushContext { now: 200. });
    assert_eq!(again.verdict, Verdict::Refused(RushRefusal::NoSkipsLeft));
    assert_eq!((run.state().score, run.index()), (0., 1));
    step(&mut run, RushInput::Moved { correct: false }, 300.);
    assert_eq!(run.state().over, Some(RushEnd::Strikes));
}

#[test]
fn the_last_puzzle_completes_the_run() {
    let mut run = run(RushChoice::Survival, 1);
    step(&mut run, RushInput::Begin, 0.);
    step(&mut run, RushInput::Done { solved: true }, 10.);
    let ended = step(&mut run, RushInput::Next { after: 0 }, 20.);
    assert_eq!(ended, [RushEffect::Ended]);
    assert_eq!(run.state().over, Some(RushEnd::Complete));
}

#[test]
fn a_clock_that_steps_back_charges_nothing_twice() {
    let mut run = run(RushChoice::Storm, 3);
    let limit = run.state().time_left_ms.expect("a clock");
    for now in [0., 5_000., 1_000., 5_000.] {
        step(&mut run, RushInput::Tick, now);
    }
    assert_eq!(run.state().time_left_ms, Some(limit - 5_000.));
}

#[test]
fn a_hundred_seeded_runs_score_each_puzzle_at_most_once_and_end_once() {
    for seed in 0..100 {
        let world: World<RushController> = World {
            context: Box::new(|now| RushContext { now: now as f64 }),
            choose: Box::new(|rng, _, _| match rng.below(8) {
                0 => RushInput::Moved { correct: false },
                1..=3 => RushInput::Moved { correct: true },
                4 | 5 => RushInput::Done { solved: true },
                6 => RushInput::Skip,
                _ => RushInput::Tick,
            }),
            answer: Box::new(|issued| match issued.effect {
                RushEffect::Pause { after, .. } => Some(RushInput::Next { after }),
                _ => None,
            }),
            digest: Box::new(|run: &RushController| run.state().score as u64),
        };
        let faults = Faults {
            late: 500,
            max_lag: 5,
            max_tick_ms: 900,
            ..Faults::default()
        };
        let choice = [RushChoice::Storm, RushChoice::FiveMinutes][(seed % 2) as usize];
        let mut sim = Sim::new(seed, 1, faults, run(choice, 60), world);
        sim.run(600);
        sim.settle(10);
        let run = sim.controller();
        assert!(run.state().score <= run.index() as f64 + 1., "seed {seed}");
        assert!(run.over(), "seed {seed}: the clock or strikes end it");
        let advanced = sim
            .journal()
            .iter()
            .filter(|entry| matches!(entry, Entry::Answered { .. }))
            .count();
        assert!(run.index() <= advanced + 3, "seed {seed}");
    }
}
