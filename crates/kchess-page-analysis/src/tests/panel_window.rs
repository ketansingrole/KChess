use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AnyWindowHandle, AppContext as _};
use kchess_ui_app::main_window;
use kchess_ui_board::testing::Started;

use super::{GAME, analysis};
use crate::AnalysisPage;

fn taken_out(
    app: &mut Started,
    page: &gpui_kit::Entity<AnalysisPage>,
    pgn: &str,
) -> (AnyWindowHandle, AnyWindowHandle) {
    let before = app.with_window(|_, cx| cx.windows());
    let main = app.with_window(|window, cx| {
        let main = window.window_handle();
        main_window::set(main, cx);
        page.update(cx, |page, cx| {
            assert!(page.load_pgn(pgn, cx));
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
    let (main, panel) = taken_out(&mut app, &page, GAME);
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
    let (_, panel) = taken_out(&mut app, &page, GAME);
    app.cx()
        .update_window(panel, |_, window, _| window.remove_window())
        .expect("the panel's window");
    app.cx().run_until_parked();
    assert!(!app.with_window(|_, cx| page.read(cx).panel_place.is_out()));
}

#[gpui_kit::test]
fn the_panels_own_window_makes_the_moves_in_its_view(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, page, _shell) = analysis(cx);
    let pgn = super::moves_in_view::game(400, 0);
    let (_, panel) = taken_out(&mut app, &page, &pgn);
    let made = |app: &mut Started| {
        app.cx().run_until_parked();
        app.cx()
            .update_window(panel, |_, window, cx| {
                window.simulate_next_frame(cx);
                window.render_frame(cx);
                window
                    .elements()
                    .into_iter()
                    .filter(|element| {
                        let id = element.path().last().map(ToString::to_string);
                        id.is_some_and(|id| {
                            id.starts_with("tree-") && !id.starts_with("tree-number")
                        })
                    })
                    .map(|element| (element.bounds(), element.selected() == Some(true)))
                    .collect::<Vec<_>>()
            })
            .expect("the panel's window")
    };
    for at_the_end in [false, true] {
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                if at_the_end {
                    page.go_to_end(cx);
                } else {
                    page.go_to_start(cx);
                }
            });
        });
        for _ in 0..4 {
            made(&mut app);
        }
        let made = made(&mut app);
        assert!((20..400).contains(&made.len()), "{} moves made", made.len());
        let list = app.with_window(|_, cx| page.read(cx).moves_in_view.scroll.bounds());
        let shown = made.iter().find(|(_, shown)| *shown).map(|(chip, _)| *chip);
        assert_eq!(shown.is_some(), at_the_end);
        assert!(
            shown.is_none_or(|chip| list.intersects(&chip)),
            "{shown:?} in {list:?}"
        );
    }
}
