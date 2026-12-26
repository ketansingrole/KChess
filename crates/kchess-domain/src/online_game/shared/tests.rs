use serde_json::{Value, json};

use super::*;
use crate::color::Color;
use crate::misc::constants::NotificationKind;
use crate::online_game::facts::Watched;
use crate::online_game::model::Effect;

const GAME: &str = "AbCd1234";

fn event(value: Value) -> ServerEvent {
    ServerEvent::read(&value)
}

fn report(phase: &str, id: &str) -> OnlineConnection {
    serde_json::from_value(json!({
        "session": 1, "account": "Alice", "gameId": id, "lane": "game", "phase": phase,
    }))
    .unwrap()
}

fn start() -> ServerEvent {
    event(json!({ "type": "gameStart", "game": {
        "gameId": GAME, "speed": "blitz", "color": "white", "rated": true,
        "opponent": { "id": "bob", "username": "Bob" }, "compat": { "board": true },
    } }))
}

fn state(moves: &str, more: Value) -> Value {
    let mut state = json!({ "type": "gameState", "id": GAME, "moves": moves,
        "wtime": 300_000, "btime": 290_000, "status": "started" });
    for (key, value) in more.as_object().unwrap() {
        state[key] = value.clone();
    }
    state
}

fn full(moves: &str) -> ServerEvent {
    event(
        json!({ "type": "gameFull", "id": GAME, "rated": true, "speed": "blitz",
        "clock": { "initial": 300_000, "increment": 3000 },
        "variant": { "key": "standard" }, "initialFen": "startpos",
        "white": { "id": "alice", "name": "Alice", "rating": 1500 },
        "black": { "id": "bob", "name": "Bob", "rating": 1600 },
        "state": state(moves, json!({})) }),
    )
}

fn playing(moves: &str) -> Shared {
    let mut shared = Shared::new();
    shared.report(&report("connecting", GAME), 0.0);
    shared.event(&start(), 0.0);
    shared.event(&full(moves), 0.0);
    shared
}

fn phase(shared: &Shared) -> GamePhase {
    shared.at(0.0).1.phase
}

fn notified(kind: NotificationKind, title: &str, body: &str) -> Heard {
    Heard::Notified(kind, title.into(), body.into())
}

#[derive(Debug, PartialEq)]
enum Heard {
    Moved(Option<String>, bool),
    Notified(NotificationKind, String, String),
    NewBoard,
}

fn heard(effects: Vec<Effect>) -> Vec<Heard> {
    effects
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Moved { san, opponent } => Some(Heard::Moved(san, opponent)),
            Effect::Notify { kind, title, body } => {
                Some(Heard::Notified(kind, title.english(), body.english()))
            }
            Effect::ResetView => Some(Heard::NewBoard),
            _ => None,
        })
        .collect()
}

#[test]
fn a_window_hears_each_move_offer_and_ending_of_a_game_once() {
    use NotificationKind::{GameEvents, OpponentMove};
    let moved = |san: &str, opponent| Heard::Moved(Some(san.into()), opponent);
    let stream = [
        (
            start(),
            vec![
                Heard::NewBoard,
                notified(GameEvents, "Game started", "You are playing Bob as White."),
            ],
        ),
        (full(""), vec![]),
        (event(state("e2e4", json!({}))), vec![]),
        (
            event(state("e2e4 e7e5", json!({}))),
            vec![
                moved("e5", true),
                notified(OpponentMove, "Bob moved", "e5. Your move."),
            ],
        ),
        (
            event(state("e2e4 e7e5", json!({ "bdraw": true }))),
            vec![notified(GameEvents, "Draw offered", "Bob offers a draw.")],
        ),
        (
            event(state("e2e4 e7e5 g1f3", json!({ "bdraw": true }))),
            vec![moved("Nf3", false)],
        ),
        (
            event(state("e2e4 e7e5 g1f3 b8c6", json!({}))),
            vec![
                moved("Nc6", true),
                notified(OpponentMove, "Bob moved", "Nc6. Your move."),
            ],
        ),
        (
            event(json!({ "type": "opponentGone", "id": GAME, "gone": true,
                "claimWinInSeconds": 30 })),
            vec![],
        ),
        (
            event(json!({ "type": "opponentGone", "id": GAME, "gone": false })),
            vec![],
        ),
        (
            event(state(
                "e2e4 e7e5 g1f3 b8c6",
                json!({ "status": "resign", "winner": "white" }),
            )),
            vec![notified(
                GameEvents,
                "You won",
                "Against Bob · Resignation.",
            )],
        ),
    ];
    let mut shared = Shared::new();
    let mut window = Watched::starting();
    window.answered();
    if let Some((_, facts)) = shared.report(&report("connecting", GAME), 0.0) {
        window.told(facts);
    }
    for (event, expected) in stream {
        let told = shared
            .event(&event, 0.0)
            .map(|(_, facts)| window.told(facts))
            .unwrap_or_default();
        assert_eq!(heard(told), expected, "{event:?}");
    }
    assert_eq!(window.facts(), &shared.at(0.0).1);
}

#[test]
fn an_opponent_move_without_a_san_still_says_it_is_your_move() {
    let mut shared = playing("z9z9");
    let before = shared.at(0.0).1;
    shared.event(&event(state("z9z9 e7e5", json!({}))), 0.0);
    assert_eq!(
        heard(shared.at(0.0).1.changes_since(&before)),
        [
            Heard::Moved(None, true),
            notified(NotificationKind::OpponentMove, "Bob moved", "Your move.")
        ]
    );
}

#[test]
fn every_full_game_reads_the_chat_again() {
    let mut shared = Shared::new();
    let mut window = Watched::starting();
    window.answered();
    shared.report(&report("connecting", GAME), 0.0);
    for time in ["first", "after the stream came back"] {
        let (_, facts) = shared.event(&full(""), 0.0).unwrap();
        let loads = window
            .told(facts)
            .into_iter()
            .filter(|effect| *effect == Effect::LoadChat { id: GAME.into() })
            .count();
        assert_eq!(loads, 1, "{time}");
    }
}

#[test]
fn a_game_that_ends_after_a_move_was_lost_reads_its_chat_again() {
    let mut shared = playing("e2e4 e7e5");
    shared.unconfirmed(GAME, 0.0);
    let before = shared.at(0.0).1;
    let over = state(
        "e2e4 e7e5 g1f3",
        json!({ "status": "mate", "winner": "white" }),
    );
    shared.event(&event(over), 0.0);
    let effects = shared.at(0.0).1.changes_since(&before);
    assert!(effects.contains(&Effect::LoadChat { id: GAME.into() }));
}

fn over(moves: &str) -> ServerEvent {
    event(state(
        moves,
        json!({ "status": "resign", "winner": "white" }),
    ))
}

fn endings(effects: &[Effect]) -> (usize, usize) {
    let count = |wanted: fn(&Effect) -> bool| effects.iter().filter(|e| wanted(e)).count();
    (
        count(|effect| *effect == Effect::Ended),
        count(
            |effect| matches!(effect, Effect::Notify { title, .. } if *title == said::YOU_WON_NOTICE),
        ),
    )
}

#[test]
fn a_game_that_ends_while_its_window_is_disconnected_is_announced_once() {
    type Lose = fn(&mut Shared) -> Option<(u64, GameFacts)>;
    let losses: [Lose; 2] = [
        |shared| shared.unconfirmed(GAME, 0.0),
        |shared| shared.report(&report("disconnected", GAME), 0.0),
    ];
    for lose in losses {
        let mut shared = playing("e2e4 e7e5");
        let mut window = Watched::starting();
        window.answered();
        window.told(shared.at(0.0).1);
        window.told(lose(&mut shared).unwrap().1);
        assert_eq!(window.facts().phase, GamePhase::Disconnected);
        let ended = window.told(shared.event(&over("e2e4 e7e5"), 0.0).unwrap().1);
        assert_eq!(endings(&ended), (1, 1), "{ended:?}");
        window.told(shared.report(&report("disconnected", GAME), 0.0).unwrap().1);
        assert_eq!(window.facts().phase, GamePhase::Disconnected);
        let again = window.told(shared.event(&over("e2e4 e7e5"), 0.0).unwrap().1);
        assert_eq!(window.facts().phase, GamePhase::Finished);
        assert_eq!(endings(&again), (0, 0), "{again:?}");
    }
}

#[test]
fn a_game_that_ends_while_the_core_restarts_is_announced_with_its_result() {
    let finish = event(json!({ "type": "gameFinish", "game": {
        "gameId": GAME, "color": "white", "winner": "white", "status": { "name": "resign" } } }));
    for told in [finish, over("e2e4 e7e5")] {
        let mut window = Watched::starting();
        window.answered();
        window.told(playing("e2e4 e7e5").at(0.0).1);
        window.cut_off();
        let mut restarted = Shared::new();
        let game = Resumed {
            id: GAME.into(),
            account: "Alice".into(),
        };
        window.told(restarted.found(&game, 0.0).unwrap().1);
        let ended = window.told(restarted.event(&told, 0.0).unwrap().1);
        assert_eq!(endings(&ended), (1, 1), "{told:?}: {ended:?}");
        assert!(window.facts().result.is_some());
    }
}

#[test]
fn a_game_already_over_when_it_is_opened_is_not_announced() {
    let mut full = json!({ "type": "gameFull", "id": GAME, "speed": "blitz",
        "white": { "id": "alice" }, "black": { "id": "bob", "name": "Bob" } });
    full["state"] = state(
        "e2e4 e7e5",
        json!({ "status": "resign", "winner": "white" }),
    );
    let finish = json!({ "type": "gameFinish", "game": {
        "gameId": GAME, "winner": "white", "status": { "name": "resign" } } });
    for told in [event(full), event(finish)] {
        let mut shared = Shared::new();
        let mut window = Watched::starting();
        window.answered();
        window.told(shared.at(0.0).1);
        let game = Resumed {
            id: GAME.into(),
            account: "Alice".into(),
        };
        window.told(shared.opening(&game, 0.0).unwrap().1);
        let opened = window.told(shared.event(&told, 0.0).unwrap().1);
        assert_eq!(window.facts().phase, GamePhase::Finished);
        assert_eq!(endings(&opened), (0, 0), "{opened:?}");
    }
}

#[test]
fn the_clocks_start_once_both_sides_have_moved() {
    for (moves, ticking) in [
        ("", None),
        ("e2e4", None),
        ("e2e4 e7e5", Some(Color::White)),
    ] {
        let clock = playing(moves).at(0.0).1.timing.clock.unwrap();
        assert_eq!(clock.ticking, ticking, "after {moves:?}");
    }
}

#[test]
fn another_windows_check_leaves_a_seek_and_a_finished_board() {
    let mut seeking = Shared::new();
    seeking.seeking(1, Some("Alice"), 0.0);
    let mut finished = playing("e2e4 e7e5");
    finished.event(&event(state("e2e4 e7e5", json!({ "status": "draw" }))), 0.0);
    for (mut shared, kept) in [
        (seeking, GamePhase::Seeking),
        (finished, GamePhase::Finished),
    ] {
        for answer in ["idle", "disconnected"] {
            let status = shared.at(0.0).1.status;
            shared.checking(0.0);
            shared.report(&report("checking", ""), 0.0);
            assert_eq!(phase(&shared), kept);
            assert!(shared.at(0.0).1.checking);
            shared.report(&report(answer, ""), 0.0);
            shared.checked(answer == "disconnected", 0.0);
            let facts = shared.at(0.0).1;
            assert_eq!((facts.phase, facts.checking), (kept, false), "{answer}");
            assert_eq!(facts.status, status);
        }
    }
}

#[test]
fn a_check_that_finds_nothing_ends_idle_and_a_failed_one_keeps_a_lost_game() {
    let mut shared = Shared::new();
    shared.checking(0.0);
    assert_eq!(phase(&shared), GamePhase::Disconnected);
    assert!(!shared.at(0.0).1.may_start());
    shared.report(&report("checking", ""), 0.0);
    shared.report(&report("disconnected", ""), 0.0);
    shared.checked(true, 0.0);
    assert_eq!(phase(&shared), GamePhase::Idle);
    assert!(shared.at(0.0).1.may_start());

    let mut lost = playing("e2e4");
    lost.report(&report("disconnected", GAME), 0.0);
    lost.checking(0.0);
    lost.report(&report("checking", GAME), 0.0);
    lost.report(&report("disconnected", GAME), 0.0);
    lost.checked(true, 0.0);
    let facts = lost.at(0.0).1;
    assert_eq!(
        (facts.phase, facts.id.as_str()),
        (GamePhase::Disconnected, GAME)
    );
    assert!(facts.lost);
    assert!(!facts.may_start());
}

#[test]
fn a_seek_ends_on_the_game_it_found_and_a_late_failure_leaves_the_game() {
    let mut shared = Shared::new();
    shared.seeking(1, Some("Alice"), 0.0);
    shared.challenged(0.0);
    assert_eq!(
        shared.at(0.0).1.status,
        Some(said::CHALLENGE_SENT_WAITING_FOR_ACCEPTANCE)
    );
    shared.event(&start(), 0.0);
    shared.event(&full(""), 0.0);
    assert!(shared.seek_over(1, 0.0).is_none());
    assert_eq!(phase(&shared), GamePhase::Playing);
    assert!(!shared.at(0.0).1.may_start());
    assert!(
        shared.left(0.0).is_none(),
        "a game is not left by a late cancel"
    );
    let mut failed = Shared::new();
    failed.seeking(1, None, 0.0);
    failed.seek_over(1, 0.0);
    assert_eq!(phase(&failed), GamePhase::Idle);
}

#[test]
fn an_unconfirmed_move_pauses_the_game_until_lichess_tells_it_again() {
    let mut shared = playing("e2e4 e7e5");
    assert!(shared.unconfirmed("Other123", 0.0).is_none());
    shared.unconfirmed(GAME, 1_000.0);
    let facts = shared.at(5_000.0).1;
    assert_eq!(facts.phase, GamePhase::Disconnected);
    assert_eq!(facts.status, Some(said::THE_MOVE_COULD_NOT_BE_CONFIRMED));
    assert!(facts.live());
    let clock = facts.timing.clock.unwrap();
    assert_eq!((clock.ticking, clock.white), (None, 299_000.0));
    shared.event(&event(state("e2e4 e7e5 g1f3", json!({}))), 0.0);
    assert_eq!(phase(&shared), GamePhase::Playing);
}

#[test]
fn a_snapshot_read_later_counts_the_time_since_the_clock_was_told() {
    let mut shared = playing("e2e4 e7e5");
    let told = shared.at(0.0);
    let later = shared.at(2_500.0);
    assert_eq!(later.0, told.0, "time passing is no change");
    let clock = later.1.timing.clock.unwrap();
    assert_eq!((clock.white, clock.black), (297_500.0, 290_000.0));
    assert_eq!(later.1.timing.sample, told.1.timing.sample);
    let gone = json!({ "type": "opponentGone", "id": GAME, "gone": true,
        "claimWinInSeconds": 30 });
    shared.event(&event(gone), 0.0);
    assert_eq!(shared.at(10_000.0).1.timing.claim_in, Some(20_000.0));
}

#[test]
fn a_correspondence_game_opened_starts_without_an_alert() {
    let mut shared = Shared::new();
    let mut window = Watched::starting();
    window.answered();
    let game = Resumed {
        id: GAME.into(),
        account: "Alice".into(),
    };
    let mut effects = window.told(shared.opening(&game, 0.0).unwrap().1);
    let started = event(json!({ "type": "gameStart", "game": {
        "gameId": GAME, "speed": "correspondence", "color": "white" } }));
    effects.extend(window.told(shared.event(&started, 0.0).unwrap().1));
    assert!(effects.contains(&Effect::ResetView));
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Started | Effect::Notify { .. })),
        "{effects:?}"
    );
}

#[test]
fn a_game_whose_stream_already_failed_does_not_start_as_playing() {
    let mut shared = Shared::new();
    let refused: OnlineConnection = serde_json::from_value(json!({
        "session": 1, "account": "Alice", "gameId": GAME, "lane": "game",
        "phase": "disconnected", "kind": "refused",
    }))
    .unwrap();
    shared.report(&refused, 0.0);
    shared.event(&start(), 0.0);
    assert_eq!(phase(&shared), GamePhase::Disconnected);
}

#[test]
fn an_offer_made_shows_until_the_stream_says_otherwise() {
    let mut shared = playing("e2e4 e7e5");
    assert!(
        shared
            .acted("Other123", OnlineAction::OfferDraw, 0.0)
            .is_none()
    );
    shared.acted(GAME, OnlineAction::OfferDraw, 0.0);
    assert_eq!(shared.at(0.0).1.draw_offer, Offer::Mine);
    shared.event(&event(state("e2e4 e7e5 g1f3", json!({}))), 0.0);
    assert_eq!(shared.at(0.0).1.draw_offer, Offer::None);
}

#[test]
fn a_takeback_taken_up_or_declined_leaves_no_offer() {
    for (action, offered, after) in [
        (OnlineAction::Takeback, false, Offer::Mine),
        (OnlineAction::Takeback, true, Offer::None),
        (OnlineAction::DeclineTakeback, true, Offer::None),
    ] {
        let mut shared = playing("e2e4 e7e5");
        shared.event(
            &event(state("e2e4 e7e5", json!({ "btakeback": offered }))),
            0.0,
        );
        shared.acted(GAME, action, 0.0);
        assert_eq!(
            shared.at(0.0).1.takeback_offer,
            after,
            "{action:?} when they offered: {offered}"
        );
    }
}

#[test]
fn an_answer_that_comes_late_leaves_a_finished_game_alone() {
    let mut shared = finished();
    assert!(shared.acted(GAME, OnlineAction::OfferDraw, 0.0).is_none());
    assert!(shared.unconfirmed(GAME, 0.0).is_none());
}

#[test]
fn each_change_is_numbered_once_and_a_repeat_is_not() {
    let mut shared = Shared::new();
    let first = shared.seeking(1, Some("Alice"), 0.0).unwrap();
    assert_eq!(first.0, 1);
    assert!(shared.seeking(1, Some("Alice"), 5.0).is_none());
    assert_eq!(shared.seek_over(1, 6.0).unwrap().0, 2);
}

fn finished() -> Shared {
    let mut shared = playing("e2e4 e7e5");
    shared.event(&event(state("e2e4 e7e5", json!({ "status": "draw" }))), 0.0);
    shared
}

#[test]
fn a_refused_rematch_gives_the_finished_game_back() {
    let mut shared = finished();
    let before = shared.at(0.0).1;
    shared.seeking(1, Some("Alice"), 0.0);
    shared.challenged(0.0);
    shared.seek_over(1, 0.0);
    assert_eq!(shared.at(0.0).1, before);
}

#[test]
fn a_refused_seek_gives_the_correspondence_game_back() {
    let mut shared = Shared::new();
    shared.report(&report("connecting", GAME), 0.0);
    shared.event(
        &event(json!({ "type": "gameStart", "game": {
            "gameId": GAME, "speed": "correspondence", "color": "white",
            "opponent": { "id": "bob", "username": "Bob" }, "compat": { "board": true },
        } })),
        0.0,
    );
    let before = shared.at(0.0).1;
    assert!(before.may_start());
    shared.seeking(1, Some("Alice"), 0.0);
    shared.seek_over(1, 0.0);
    let after = shared.at(0.0).1;
    assert_eq!((after.phase, after.id), (before.phase, before.id));
}

#[test]
fn a_seek_that_ends_late_leaves_the_one_that_replaced_it() {
    let mut shared = Shared::new();
    shared.seeking(1, Some("Alice"), 0.0);
    shared.seeking(2, Some("Alice"), 0.0);
    assert!(shared.seek_over(1, 0.0).is_none());
    assert_eq!(phase(&shared), GamePhase::Seeking);
    shared.seek_over(2, 0.0);
    assert_eq!(phase(&shared), GamePhase::Idle);
}

#[test]
fn a_finished_game_put_away_is_not_lost_when_a_later_check_fails() {
    let mut shared = finished();
    shared.left(0.0);
    shared.checking(0.0);
    shared.report(&report("checking", ""), 0.0);
    shared.report(&report("disconnected", ""), 0.0);
    shared.checked(true, 0.0);
    let facts = shared.at(0.0).1;
    assert!(!facts.in_progress(), "{facts:?}");
    assert!(facts.may_start());
}
