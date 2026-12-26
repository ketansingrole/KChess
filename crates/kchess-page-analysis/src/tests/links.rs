use super::lookups::with_databases;
use super::{AFTER_E4, open};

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
    let mut board = with_databases(cx, |_| {});
    board.load("1. e4 *");
    board.click("analysis-forward");
    board.more("Games with this position");
    let followed = board.opened().last().cloned().unwrap_or_default();
    assert!(followed.contains("GamesAt"), "{followed}");
    assert!(followed.contains(AFTER_E4), "{followed}");
}
