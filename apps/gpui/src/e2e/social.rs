use super::Harness;
use super::fake_lichess::{self, RIVAL};

fn wait_for_write(app: &mut Harness, lichess: &fake_lichess::Handle, start: &str, parts: &[&str]) {
    app.wait_for(&format!("{start} to reach Lichess"), |_, _| {
        lichess
            .lock()
            .writes
            .iter()
            .any(|write| write.starts_with(start) && parts.iter().all(|part| write.contains(part)))
    });
}

fn clear_notifications(app: &mut Harness) {
    use gpui_kit::component::WindowExt as _;
    app.with_window(|window, cx| window.clear_notifications(cx));
}

#[gpui_kit::test]
fn a_note_about_a_player_is_saved_on_lichess(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open("Players");
    app.with_window(|window, cx| {
        let page = crate::shell::view::<crate::pages::players::PlayersPage>(cx).expect("Players");
        page.update(cx, |page, cx| page.show_player(RIVAL, window, cx));
    });
    app.wait_for("the notes read", |_, cx| {
        crate::shell::view::<crate::pages::players::PlayersPage>(cx)
            .is_some_and(|page| page.read(cx).notes_read())
    });
    clear_notifications(&mut app);
    app.click("players-note-add");
    app.fill_in_dialog("Note", "Plays the London every time");
    app.click("players-note-save");
    wait_for_write(
        &mut app,
        &lichess,
        &format!("POST /api/user/{RIVAL}/note"),
        &["text=Plays+the+London+every+time"],
    );
    app.wait_for_label(("players-note", 0usize), "Plays the London every time");
}
