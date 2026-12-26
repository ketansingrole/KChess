use super::*;
use crate::variant::Variant;

const GAME: &str = "AbCd1234";

fn game(reads: u64, moves: &[&str]) -> GameFacts {
    let mut model = Model::idle();
    model.online_phase = GamePhase::Playing;
    model.online_id = GAME.into();
    model.shown_game = GAME.into();
    model.online_moves = moves.iter().map(|uci| (*uci).to_string()).collect();
    GameFacts {
        reads,
        ..model.facts(0.0)
    }
}

fn idle() -> GameFacts {
    Model::idle().facts(0.0)
}

fn on_the_board(facts: GameFacts) -> Watched {
    let mut window = Watched::starting();
    window.answered();
    window.told(facts);
    window
}

#[test]
fn a_window_joining_a_game_hears_no_move_it_did_not_see() {
    let mut window = Watched::starting();
    let effects = window.told(game(1, &["e2e4", "e7e5"]));
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Moved { .. })),
        "{effects:?}"
    );
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Started | Effect::Notify { .. })),
        "the game began before this window opened: {effects:?}"
    );
    assert_eq!(window.facts().moves.len(), 2);
}

#[test]
fn a_window_cut_off_keeps_its_board_until_the_new_core_has_looked() {
    let mut window = on_the_board(game(1, &["e2e4"]));
    window.cut_off();
    assert_eq!(window.facts().phase, GamePhase::Disconnected);
    assert!(window.checking());
    assert!(window.told(idle()).is_empty());
    assert_eq!(window.facts().id, GAME);
    let mut found = idle();
    found.phase = GamePhase::Disconnected;
    found.id = GAME.into();
    window.told(found);
    assert_eq!(
        window.facts().moves.len(),
        1,
        "the board stays while it is read"
    );
    assert_eq!(window.facts().phase, GamePhase::Disconnected);
    let effects = window.told(game(1, &["e2e4", "e7e5"]));
    assert!(effects.contains(&Effect::LoadChat { id: GAME.into() }));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Moved { .. }))
    );
    assert!(!effects.contains(&Effect::ResetView), "{effects:?}");
    assert!(!effects.contains(&Effect::Started), "{effects:?}");
}

#[test]
fn a_window_cut_off_learns_its_game_is_gone_once_the_check_answers() {
    let mut window = on_the_board(game(1, &["e2e4"]));
    window.cut_off();
    window.told(idle());
    window.answered();
    window.told(idle());
    assert_eq!(window.facts().phase, GamePhase::Idle);
}

#[test]
fn a_finished_board_stays_until_this_window_dismisses_it() {
    let mut over = game(1, &["e2e4"]);
    over.phase = GamePhase::Finished;
    let mut window = on_the_board(over);
    window.told(idle());
    assert_eq!(window.facts().phase, GamePhase::Finished);
    let mut another_windows_check = idle();
    another_windows_check.phase = GamePhase::Disconnected;
    another_windows_check.checking = true;
    window.told(another_windows_check);
    assert_eq!(window.facts().phase, GamePhase::Finished);
    assert!(window.checking());
    window.told(idle());
    window.dismissed();
    window.told(idle());
    assert_eq!(window.facts().phase, GamePhase::Idle);
    assert!(window.facts().id.is_empty());
}

#[test]
fn a_draw_offered_before_the_game_was_read_raises_no_alert() {
    let mut offered = game(1, &["e2e4", "e7e5"]);
    offered.draw_offer = Offer::Theirs;
    let alerts = |known: &GameFacts| {
        offered
            .changes_since(known)
            .iter()
            .filter(|effect| matches!(effect, Effect::Notify { .. }))
            .count()
    };
    assert_eq!(alerts(&game(0, &[])), 0);
    assert_eq!(alerts(&game(1, &["e2e4", "e7e5"])), 1);
}

#[test]
fn a_rematch_swaps_sides_and_keeps_the_variant_or_the_position_set_up() {
    let rematch = |setup: Setup| {
        let mut facts = game(1, &["e2e4"]);
        facts.last_game = Some(FinishedGame {
            id: GAME.into(),
            account: "Alice".into(),
            opponent: "bob".into(),
            color: Color::White,
            rated: true,
            setup,
            minutes: Some(5.0),
            increment: Some(3.0),
            days: None,
        });
        let rematch = facts.rematch().unwrap();
        assert_eq!(rematch.color, Color::Black);
        (rematch.variant, rematch.fen)
    };
    let position = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
    let set_up = |variant, fen: &str| Setup {
        variant,
        fen: fen.into(),
    };
    assert_eq!(rematch(Setup::standard()), (None, None));
    assert_eq!(
        rematch(set_up(Variant::Standard, position)),
        (None, Some(position.into()))
    );
    for variant in [Variant::ThreeCheck, Variant::Chess960] {
        assert_eq!(
            rematch(set_up(variant, &variant.default_fen())),
            (Some(variant), None)
        );
    }
}
