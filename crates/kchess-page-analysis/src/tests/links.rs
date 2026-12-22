use super::AFTER_E4;
use super::open;
use super::open_board;
use kchess_contracts::calls;
use kchess_contracts::types::DatabaseInfo;
use kchess_contracts::types::DatabaseSource;
use kchess_contracts::types::GameDbStatus;
use kchess_contracts::types::ProfileArea;

#[gpui_kit::test]
fn the_position_is_taken_to_the_editor_and_to_play(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load("1. e4 *");
    board.click("analysis-forward");
    for (item, page) in [
        ("Edit this position", "Editor:EditPosition"),
        ("Play Stockfish from here", "Computer:PlayComputerFrom"),
        ("Play a friend from here", "Local:PlayFriendFrom"),
    ] {
        board.more(item);
        let followed = board.opened().last().cloned().unwrap_or_default();
        assert!(followed.starts_with(page), "{item}: {followed}");
        assert!(followed.contains(AFTER_E4), "{item}: {followed}");
    }
    board.click("all-studies");
    assert_eq!(board.opened().last().map(String::as_str), Some("Studies"));
}

#[gpui_kit::test]
fn a_finished_game_is_not_played_on(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load("1. f3 e5 2. g4 Qh4# 0-1");
    board.click("analysis-end");
    let before = board.opened().len();
    board.more("Play Stockfish from here");
    assert_eq!(board.opened().len(), before, "nothing to play");
}

#[gpui_kit::test]
fn the_games_with_the_position_are_searched(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open_board(cx, Default::default(), |core| {
        core.answer::<calls::GameDbStatus>(GameDbStatus {
            databases: vec![DatabaseInfo {
                id: "tata".into(),
                name: "Tata Steel".into(),
                source: DatabaseSource::Imported,
                games: 3,
                bytes: 3072,
                updated_at: 0,
                index_depth: 0,
                attribution: None,
                player: None,
                lichess_rating: None,
            }],
            busy: false,
        });
    });
    let core = board.script.clone();
    board.in_window(move |_, cx| core.changed_elsewhere(cx, vec![ProfileArea::GameDb]));
    board.load("1. e4 *");
    board.click("analysis-forward");
    board.more("Games with this position");
    let followed = board.opened().last().cloned().unwrap_or_default();
    assert!(followed.contains("GamesAt"), "{followed}");
    assert!(followed.contains(AFTER_E4), "{followed}");
}
