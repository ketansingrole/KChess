use gpui_kit::{AnyWindowHandle, AppContext as _};
use kchess_ui_app::main_window;
use kchess_ui_board::testing::Started;

use super::{GAME, analysis};
use crate::AnalysisPage;

fn taken_out(
    app: &mut Started,
    page: &gpui_kit::Entity<AnalysisPage>,
) -> (AnyWindowHandle, AnyWindowHandle) {
    let before = app.with_window(|_, cx| cx.windows());
    let main = app.with_window(|window, cx| {
        let main = window.window_handle();
        main_window::set(main, cx);
        page.update(cx, |page, cx| {
            assert!(page.load_pgn(GAME, cx));
            page.show_line(&["e2e4".into(), "e7e5".into(), "g1f3".into()], cx);
            page.move_panel(cx);
        });
        main
    });
    app.cx().run_until_parked();
    let panel = app
        .with_window(|_, cx| {
            assert!(page.read(cx).panel_place.is_out());
            cx.windows()
                .into_iter()
                .find(|window| !before.contains(window))
        })
        .expect("the panel's window");
    (main, panel)
}

#[gpui_kit::test]
fn the_panel_works_in_its_own_window_and_comes_back(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, _shell) = analysis(cx);
    let (main, panel) = taken_out(&mut app, &page);
    assert_ne!(main, panel);
    app.cx()
        .update_window(panel, |_, window, cx| {
            window.draw(cx).clear(cx);
            page.update(cx, |page, cx| {
                page.sync_notes(window, cx);
                assert_eq!(page.notes.field.read(cx).value().to_string(), "Develops");
                page.notes
                    .field
                    .update(cx, |field, cx| field.set_value("Attacks e5", window, cx));
                page.write_comment(cx);
            });
        })
        .expect("the panel's window");
    app.with_window(|_, cx| page.update(cx, |page, cx| page.move_panel(cx)));
    app.cx().run_until_parked();
    app.with_window(|window, cx| {
        page.update(cx, |page, cx| {
            assert!(!page.panel_place.is_out());
            page.sync_notes(window, cx);
            assert_eq!(page.notes.field.read(cx).value().to_string(), "Attacks e5");
        });
        assert!(!cx.windows().contains(&panel));
    });
}

#[gpui_kit::test]
fn closing_the_panels_window_puts_the_panel_back(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, _shell) = analysis(cx);
    let (_, panel) = taken_out(&mut app, &page);
    app.cx()
        .update_window(panel, |_, window, _| window.remove_window())
        .expect("the panel's window");
    app.cx().run_until_parked();
    assert!(!app.with_window(|_, cx| page.read(cx).panel_place.is_out()));
}
