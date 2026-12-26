use gpui_kit::test::TestWindowExt as _;

use super::Harness;

fn analysis(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Analysis board");
    app.find("chess-board");
    app
}

pub(super) fn import(app: &mut Harness, text: &str) {
    app.click("analysis-import");
    app.fill_in_dialog("FEN, PGN or Lichess link", text);
    app.click("import-run");
    app.settle();
}

fn selected(app: &mut Harness, path: &str) -> Option<bool> {
    app.find(format!("tree-{path}")).selected()
}

#[gpui_kit::test]
fn the_analysis_with_its_comments_is_kept_when_the_app_restarts(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(&mut app, "1. e4 e5 2. Nf3 *");
    app.click("tree-e2e4 e7e5");
    app.click("add-comment");
    app.type_text("Symmetrical.");
    app.find("comment-e2e4 e7e5");

    let mut app = app.restart();
    app.open("Analysis board");
    app.find("tree-e2e4 e7e5 g1f3");
    assert_eq!(app.find("comment-e2e4 e7e5").label(), Some("Symmetrical."));
    assert_eq!(selected(&mut app, "e2e4 e7e5"), Some(true));
}

#[gpui_kit::test]
fn moves_from_before_the_read_are_saved_when_the_app_quits_first(
    cx: &mut gpui_kit::TestAppContext,
) {
    use crate::game::session::{Resumes, SessionSaver};
    let mut app = analysis(cx);
    let board = app.with_window(|window, cx| {
        kchess_ui_nav::shell::made::<crate::pages::analysis::AnalysisPage>(window, cx)
            .expect("the analysis board")
    });
    app.wait_for("the board's saved session to be read", |_, cx| {
        board.update(cx, |page, _| page.saver().loaded())
    });
    app.cx
        .update(|cx| board.update(cx, |page, _| page.saver().forget()));
    app.drag_square("e2", "e4", true);
    app.find("tree-e2e4");

    let mut app = app.restart_while_quitting(|app| {
        app.with_window(|window, cx| {
            board.update(cx, |page, cx| SessionSaver::answer(page, window, cx))
        })
    });
    app.open("Analysis board");
    app.find("tree-e2e4");
}

fn export(app: &mut Harness, label: &str, file: &str) -> Vec<u8> {
    app.click("analysis-export");
    app.click_label(label);
    app.wait_for_save_dialog();
    let folder = tempfile::tempdir().expect("a folder to save in");
    let path = folder.path().join(file);
    let chosen = path.clone();
    app.cx.simulate_new_path_selection(move |_| Some(chosen));
    app.wait_for("Export to take clicks again", |window, _| {
        window
            .try_find("analysis-export")
            .is_some_and(|button| button.disabled() != Some(true))
    });
    std::fs::read(&path).expect("the saved file")
}

#[gpui_kit::test]
fn a_pgn_file_keeps_the_variations_comments_and_headers(cx: &mut gpui_kit::TestAppContext) {
    let mut app = analysis(cx);
    import(
        &mut app,
        "[Date \"2001.02.03\"] 1. e4 e5 { The usual reply } (1... c5) 2. Nf3 *",
    );
    app.find("tree-e2e4 c7c5");
    let pgn = String::from_utf8(export(&mut app, "PGN file", "game.pgn")).expect("text");
    assert!(pgn.contains("[Date \"2001.02.03\"]"), "{pgn}");
    assert!(pgn.contains("The usual reply"), "{pgn}");
    assert!(pgn.contains("( 1... c5 )"), "{pgn}");
}

fn stored_session(app: &Harness) -> rusqlite::Connection {
    let profile = app.profile.as_ref().expect("the profile").path();
    let db = rusqlite::Connection::open(profile.join("kchess.db")).expect("the profile's database");
    db.busy_timeout(super::TIMEOUT).expect("a busy timeout");
    db
}

fn session_type(db: &rusqlite::Connection) -> String {
    db.query_row(
        "SELECT typeof(body) FROM documents WHERE key = 'session:analysis'",
        [],
        |row| row.get(0),
    )
    .expect("the session is stored")
}

fn tick_twice_past_the_save_delay(app: &mut Harness) {
    for _ in 0..(crate::game::session::SAVE_DELAY.as_millis() / 5 * 2) {
        app.tick();
    }
}

#[gpui_kit::test]
fn a_session_that_cannot_be_read_is_not_saved_over(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let db = stored_session(&app);
    db.execute(
        "INSERT INTO documents (key, body, updatedAt) VALUES ('session:analysis', X'7B7D', 0)
         ON CONFLICT(key) DO UPDATE SET body = excluded.body",
        [],
    )
    .expect("the unreadable session is written");
    app.open("Analysis board");
    app.wait_for("the failed read to show", |window, _| {
        window
            .try_find(("analysis-problem", 0usize))
            .and_then(|problem| problem.label().map(str::to_string))
            .is_some_and(|label| label.starts_with("Your unfinished game could not be read"))
    });
    app.click_square("e2", true);
    app.click_square("e4", true);
    assert_eq!(selected(&mut app, "e2e4"), Some(true));
    tick_twice_past_the_save_delay(&mut app);
    let flushed = std::rc::Rc::new(std::cell::Cell::new(false));
    let done = flushed.clone();
    app.cx.update(|cx| {
        let writes = cx
            .global::<crate::played::PlayedHandle>()
            .0
            .read(cx)
            .flushed();
        cx.spawn(async move |_| {
            let _ = writes.await;
            done.set(true);
        })
        .detach();
    });
    app.wait_for("the writes to be done", |_, _| flushed.get());
    assert_eq!(session_type(&db), "blob", "the session was saved over");

    app.press("secondary-n");
    app.click_label("Don't save");
    app.wait_gone("tree-e2e4");
    app.wait_for("the new board to be saved", |_, _| {
        session_type(&db) == "text"
    });
    assert!(!app.shows(("analysis-problem", 0usize)));
}
