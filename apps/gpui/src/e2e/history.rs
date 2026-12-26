use super::Harness;

const SCHOLARS_MATE: [&str; 7] = ["e4", "e5", "Qh5", "Nc6", "Bc4", "Nf6", "Qxf7#"];

fn play_over_the_board(app: &mut Harness, moves: &[&str]) {
    app.open("Over the board");
    super::local::wait_resumed(app);
    super::local::type_moves(app, moves);
}

fn board_games(app: &mut Harness) {
    app.open("Your games");
    app.click(("history-source", 1usize));
}

fn mate_in_history(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    play_over_the_board(&mut app, &SCHOLARS_MATE);
    board_games(&mut app);
    app
}

#[gpui_kit::test]
fn finished_games_are_kept_when_the_app_restarts(cx: &mut gpui_kit::TestAppContext) {
    let app = mate_in_history(cx);
    let mut app = app.restart();
    board_games(&mut app);
    app.click(("history-row", 0usize));
    app.wait_for_moves(&SCHOLARS_MATE);
}
