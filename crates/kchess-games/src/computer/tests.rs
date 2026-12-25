use std::collections::BTreeSet;

use kchess_domain::games::computer::Sparring;
use shakmaty::{CastlingMode, Position};

use super::*;
use crate::sim::{Entry, Faults, Sim, World};

const READY: ComputerContext = ComputerContext {
    host: Host {
        now: 0.0,
        allowed: true,
        ready: true,
    },
    open: true,
    roll: 0.0,
};

fn at(now: f64) -> ComputerContext {
    ComputerContext {
        host: Host { now, ..READY.host },
        ..READY
    }
}

fn controller() -> ComputerController {
    let game = ComputerGame::resume(None, &READY.host).unwrap();
    ComputerController::new(SessionId::new(1), game)
}

fn chosen(color: Color, opponent: Opponent) -> NewGame {
    NewGame {
        setup: Setup::standard(),
        clock: None,
        color,
        level: EngineLevel::Club,
        opponent,
    }
}

fn against(opponent: Opponent) -> (ComputerController, Vec<ComputerEffect>) {
    let mut controller = controller();
    let started = ComputerInput::Start(Box::new(chosen(Color::Black, opponent)));
    let effects = stepped(&mut controller, started, &READY);
    (controller, effects)
}

fn stepped(
    controller: &mut ComputerController,
    input: ComputerInput,
    context: &ComputerContext,
) -> Vec<ComputerEffect> {
    let outcome = controller.step(input, context);
    outcome
        .effects
        .into_iter()
        .map(|issued| issued.effect)
        .collect()
}

fn searched(effects: &[ComputerEffect]) -> Search {
    let searches: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            ComputerEffect::Search(search) => Some(Search::clone(search)),
            _ => None,
        })
        .collect();
    let [search] = searches.as_slice() else {
        panic!("one search expected in {effects:?}");
    };
    search.clone()
}

fn answer(search: &Search, answer: Answer) -> ComputerInput {
    ComputerInput::Answered {
        search: Box::new(search.clone()),
        answer,
    }
}

#[test]
fn your_move_starts_one_search_and_its_answer_is_played() {
    let mut controller = controller();
    let effects = stepped(&mut controller, ComputerInput::Move("e2e4".into()), &READY);
    assert!(matches!(
        &effects[0],
        ComputerEffect::Moved {
            computer: false,
            ..
        }
    ));
    let search = searched(&effects);
    assert_eq!(search.source, Source::Engine);
    let effects = stepped(
        &mut controller,
        answer(&search, Answer::Move("e7e5".into())),
        &READY,
    );
    assert_eq!(
        effects,
        [ComputerEffect::Moved {
            san: "e5".into(),
            computer: true
        }]
    );
    let again = controller.step(answer(&search, Answer::Move("e7e5".into())), &READY);
    assert_eq!(again.verdict, Verdict::Unchanged);
    assert_eq!(controller.game().moves(), ["e2e4", "e7e5"]);
}

#[test]
fn an_opening_lookup_answered_after_a_new_game_changes_nothing() {
    for late in [
        Answer::Played(Vec::new()),
        Answer::Unavailable,
        Answer::Failed,
        Answer::Move("e2e4".into()),
    ] {
        let (mut controller, effects) = against(Opponent::People(1600));
        let first = searched(&effects);
        assert_eq!(first.source, Source::Explorer(1600));
        let effects = stepped(
            &mut controller,
            ComputerInput::Restart {
                color: Color::White,
            },
            &READY,
        );
        assert_eq!(effects, [ComputerEffect::StopEngine]);
        let outcome = controller.step(answer(&first, late.clone()), &READY);
        assert_eq!(outcome.verdict, Verdict::Unchanged, "{late:?}");
        assert!(outcome.effects.is_empty(), "{late:?}");
        let effects = stepped(&mut controller, ComputerInput::Move("e2e4".into()), &READY);
        assert_eq!(
            searched(&effects).source,
            Source::Explorer(1600),
            "the new game still opens from played games after {late:?}"
        );
    }
}

#[test]
fn a_lookup_with_no_move_goes_on_to_the_next_source_for_the_same_position() {
    let sparring = Sparring {
        database: "db".into(),
        player: "Carlsen".into(),
    };
    let (mut controller, effects) = against(Opponent::Player(sparring.clone()));
    let games = searched(&effects);
    assert_eq!(games.source, Source::Games(sparring));
    assert_eq!(controller.out_of_their_games(), Some(false));
    let effects = stepped(
        &mut controller,
        answer(&games, Answer::Played(Vec::new())),
        &READY,
    );
    let engine = searched(&effects);
    assert_eq!(engine.source, Source::Engine);
    assert_eq!(engine.request, games.request);
    assert_eq!(controller.out_of_their_games(), Some(true));
    stepped(
        &mut controller,
        answer(&engine, Answer::Move("d2d4".into())),
        &READY,
    );
    assert_eq!(controller.game().moves(), ["d2d4"]);

    let (mut controller, effects) = against(Opponent::People(1600));
    let explorer = searched(&effects);
    let effects = stepped(
        &mut controller,
        answer(&explorer, Answer::Unavailable),
        &READY,
    );
    assert_eq!(searched(&effects).source, Source::Human(1600));
}

#[test]
fn a_search_that_fails_checks_the_engine_and_stalls_after_one_retry() {
    let mut controller = controller();
    let effects = stepped(&mut controller, ComputerInput::Move("e2e4".into()), &READY);
    let first = searched(&effects);
    let effects = stepped(&mut controller, answer(&first, Answer::Failed), &READY);
    assert_eq!(effects, [ComputerEffect::CheckEngine]);
    let effects = stepped(&mut controller, ComputerInput::Availability, &READY);
    let retry = searched(&effects);
    stepped(&mut controller, answer(&retry, Answer::Failed), &READY);
    assert!(controller.stalled());
    let effects = stepped(&mut controller, ComputerInput::Availability, &READY);
    assert!(effects.is_empty(), "{effects:?}");
    let effects = stepped(&mut controller, ComputerInput::TryAgain, &READY);
    searched(&effects);
    assert!(!controller.stalled());
}

#[test]
fn nothing_is_played_before_the_saved_game_is_read() {
    let closed = ComputerContext {
        open: false,
        ..READY
    };
    let mut controller = controller();
    let outcome = controller.step(ComputerInput::Move("e2e4".into()), &closed);
    assert_eq!(outcome.verdict, Verdict::Refused(ComputerRefusal::NotOpen));
    stepped(
        &mut controller,
        ComputerInput::Restart {
            color: Color::Black,
        },
        &closed,
    );
    assert!(!controller.game().thinking());
    let effects = stepped(&mut controller, ComputerInput::Resumed, &READY);
    searched(&effects);
}

#[test]
fn a_refused_setup_leaves_the_game_being_played() {
    let mut controller = controller();
    stepped(&mut controller, ComputerInput::Move("e2e4".into()), &READY);
    let before = controller.game().state().clone();
    let wrong = NewGame {
        setup: Setup {
            fen: "not a position".into(),
            ..Setup::standard()
        },
        ..chosen(Color::Black, Opponent::People(1600))
    };
    let outcome = controller.step(ComputerInput::Start(Box::new(wrong)), &READY);
    assert!(matches!(
        outcome.verdict,
        Verdict::Refused(ComputerRefusal::Setup(_))
    ));
    assert_eq!(*controller.game().state(), before);
}

#[test]
fn time_away_from_the_game_is_charged_once() {
    let clock = Clock {
        minutes: 1.0,
        increment: 0.0,
    };
    let mut controller = controller();
    let started = NewGame {
        clock: Some(clock),
        ..chosen(Color::White, Opponent::Engine)
    };
    stepped(
        &mut controller,
        ComputerInput::Start(Box::new(started)),
        &at(0.0),
    );
    let effects = stepped(
        &mut controller,
        ComputerInput::Move("e2e4".into()),
        &at(0.0),
    );
    let search = searched(&effects);
    stepped(
        &mut controller,
        answer(&search, Answer::Move("e7e5".into())),
        &at(1_000.0),
    );
    let white = controller.game().remaining(Color::White, 31_000.0);
    for _ in 0..3 {
        stepped(&mut controller, ComputerInput::Tick, &at(31_000.0));
    }
    assert_eq!(controller.game().remaining(Color::White, 31_000.0), white);
    let effects = stepped(
        &mut controller,
        ComputerInput::Move("g1f3".into()),
        &at(31_000.0),
    );
    let old = searched(&effects);
    assert_eq!(controller.game().remaining(Color::White, 31_000.0), white);
    let undo = stepped(&mut controller, ComputerInput::Takeback, &at(31_000.0));
    assert!(undo.contains(&ComputerEffect::StopEngine));
    let replacement = stepped(
        &mut controller,
        ComputerInput::Move("d2d4".into()),
        &at(31_000.0),
    );
    searched(&replacement);
    let late = controller.step(answer(&old, Answer::Move("b8c6".into())), &at(31_000.0));
    assert_eq!(late.verdict, Verdict::Unchanged);
    assert!(late.effects.is_empty());
    assert_eq!(controller.game().moves(), ["e2e4", "e7e5", "d2d4"]);
    assert!(controller.game().thinking());
    let effects = stepped(&mut controller, ComputerInput::Tick, &at(95_000.0));
    assert_eq!(
        effects,
        [ComputerEffect::StopEngine, ComputerEffect::LowTime],
        "a flag falling during a search stops it"
    );
    assert!(
        stepped(&mut controller, ComputerInput::Tick, &at(96_000.0)).is_empty(),
        "and falls once"
    );
}

fn legal(game: &ComputerGame, pick: u64) -> Option<String> {
    let position = game.board().position();
    let moves = position.legal_moves();
    let index = usize::try_from(pick).ok()? % moves.len().max(1);
    Some(moves.get(index)?.to_uci(CastlingMode::Standard).to_string())
}

fn replayed(moves: &[String]) -> Option<String> {
    let host = READY.host;
    let mut game = ComputerGame::resume(None, &host).ok()?;
    for uci in moves {
        let mover = game.board().turn();
        game.set_color(mover);
        let (played, _) = game.play(uci, &host);
        assert!(played, "{uci} after {moves:?}");
    }
    legal(&game, moves.len() as u64 * 7 + 3)
}

fn world() -> World<ComputerController> {
    World {
        context: Box::new(|now| at(now as f64)),
        choose: Box::new(|rng, controller: &ComputerController, _| {
            let game = controller.game();
            match rng.below(14) {
                _ if game.over() => ComputerInput::Restart {
                    color: !game.color(),
                },
                0 => ComputerInput::Takeback,
                1 => ComputerInput::Redo,
                2 => ComputerInput::Restart {
                    color: game.color(),
                },
                3 => ComputerInput::Availability,
                4 => ComputerInput::Tick,
                5 => ComputerInput::Start(Box::new(chosen(game.color(), Opponent::People(1600)))),
                _ => legal(game, rng.next_u64() >> 1)
                    .map_or(ComputerInput::Tick, ComputerInput::Move),
            }
        }),
        answer: Box::new(|issued| {
            let ComputerEffect::Search(search) = &issued.effect else {
                return None;
            };
            let picked = match &search.source {
                Source::Explorer(_) if search.request.count >= 4 => Answer::Played(Vec::new()),
                _ => Answer::Move(replayed(&search.request.moves)?),
            };
            Some(answer(search, picked))
        }),
        digest: Box::new(|controller: &ComputerController| controller.game().moves().len() as u64),
    }
}

#[test]
fn late_answers_never_move_in_a_game_that_has_gone_on() {
    for seed in 0..100 {
        let mut sim = Sim::new(
            seed,
            1,
            Faults {
                late: 600,
                max_lag: 6,
                max_tick_ms: 500,
                ..Faults::default()
            },
            controller(),
            world(),
        );
        sim.run(150);
        sim.settle(20);
        let game = sim.controller().game();
        assert!(
            !game.thinking(),
            "seed {seed}: a search whose answer came is over"
        );
        assert!(
            game.over() || game.board().turn() == game.color(),
            "seed {seed}: the computer owes a move"
        );
        assert!(
            sim.journal()
                .iter()
                .any(|entry| matches!(entry, Entry::Late { .. })),
            "seed {seed}"
        );
        let answered: Vec<_> = sim
            .journal()
            .iter()
            .filter_map(|entry| match entry {
                Entry::Answered { effect, .. } => Some(*effect),
                _ => None,
            })
            .collect();
        let once: BTreeSet<_> = answered.iter().collect();
        assert_eq!(once.len(), answered.len(), "seed {seed}");
    }
}

#[test]
fn each_source_is_asked_for_its_own_moves() {
    use kchess_contracts::types::PositionLookupKind;
    let asked = |source: Source| {
        let mut game = ComputerGame::resume(None, &READY.host).unwrap();
        game.set_color(Color::Black);
        let request = game.search_start(&READY.host).unwrap();
        let search = Search { request, source };
        let asked = search.asked(&game);
        (search, asked)
    };
    let sparring = Sparring {
        database: "0123456789abcdef".into(),
        player: "Carlsen".into(),
    };
    let (games, call) = asked(Source::Games(sparring));
    assert!(matches!(call, Asked::Lookup(Ok(call)) if call.kind == PositionLookupKind::Database));
    assert_eq!(games.found(None), Answer::Played(Vec::new()));
    let (explorer, call) = asked(Source::Explorer(1600));
    let Asked::Lookup(Ok(call)) = call else {
        panic!("the explorer is looked up: {call:?}");
    };
    assert_eq!(call.kind, PositionLookupKind::Opening);
    assert_eq!(&*call.fen, kchess_domain::rules::INITIAL_FEN);
    assert_eq!(explorer.found(None), Answer::Unavailable);
    let (_, call) = asked(Source::Human(1600));
    assert!(matches!(call, Asked::Human(Ok(call)) if call.rating.get() == 1600));
    let (_, call) = asked(Source::Engine);
    assert!(matches!(call, Asked::Engine(Ok(call)) if call.level == EngineLevel::Club));
}

#[test]
fn a_player_whose_games_cannot_be_looked_up_leaves_the_move_to_the_engine() {
    let (mut controller, effects) = against(Opponent::Player(Sparring {
        database: "consultations".into(),
        player: "A partner, ".repeat(10),
    }));
    let search = searched(&effects);
    let Asked::Lookup(refused) = search.asked(controller.game()) else {
        panic!("their games are looked up first");
    };
    assert!(refused.is_err());
    let found = search.found(None);
    let effects = stepped(&mut controller, answer(&search, found), &READY);
    let search = searched(&effects);
    assert_eq!(search.source, Source::Engine);
    assert!(matches!(
        search.asked(controller.game()),
        Asked::Engine(Ok(_))
    ));
}
