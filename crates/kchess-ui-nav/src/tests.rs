use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    AppContext as _, Bounds, Context, IntoElement, ParentElement as _, Pixels, Render, Styled as _,
    TestAppContext, Window, canvas, div, px, size,
};

use crate::page::{PageKey, page_key};
use crate::play_layout::{PANEL_MAX, PANEL_MIN, PANEL_ZEN, PlayLayout};
use crate::shell;
use kchess_ui::text::Message;

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui_kit::test]
fn keys_given_elsewhere_since_stay_there(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let window =
        kchess_ui_app::tests::open_window(cx, Default::default(), |_, cx| cx.new(|_| Blank)).0;
    cx.update_window(window, |_, window, cx| {
        let (asked, elsewhere, page) = (cx.focus_handle(), cx.focus_handle(), cx.focus_handle());
        window.focus(&asked, cx);
        shell::keeping_keys_since(Some(asked.clone()), window, cx, |window, cx| {
            window.focus(&page, cx)
        });
        assert!(page.is_focused(window), "still where they were asked");
        window.focus(&elsewhere, cx);
        shell::keeping_keys_since(Some(asked), window, cx, |window, cx| {
            window.focus(&page, cx)
        });
        assert!(elsewhere.is_focused(window), "given elsewhere since");
    })
    .unwrap();
}

#[test]
fn a_page_key_runs_its_action_by_any_of_its_names() {
    let keys = [
        PageKey {
            action: 1,
            keys: &["space", "enter"],
            shown: Message::verbatim("Space"),
            does: Message::verbatim("Start"),
        },
        PageKey {
            action: 2,
            keys: &["p"],
            shown: Message::verbatim("P"),
            does: Message::verbatim("Pause"),
        },
    ];
    assert_eq!(page_key(&keys, "enter"), Some(1));
    assert_eq!(page_key(&keys, "p"), Some(2));
    assert_eq!(page_key(&keys, "q"), None);
}

struct Row {
    layout: PlayLayout,
    max: Pixels,
    said: Rc<Cell<Pixels>>,
    drawn: Rc<Cell<Bounds<Pixels>>>,
}

impl Render for Row {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let board = self.layout.board_size(window, cx);
        self.said
            .set(self.layout.panel_width(board, self.max, window));
        let drawn = Rc::clone(&self.drawn);
        let panel = div()
            .relative()
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(self.max)
            .h(px(40.))
            .child(
                canvas(move |bounds, _, _| drawn.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            );
        let column = div().flex_none().w(board).h(board);
        self.layout.render("row", column, panel, window, cx)
    }
}

#[gpui_kit::test]
fn the_panel_is_as_wide_as_its_width_says(cx: &mut TestAppContext) {
    for max in [PANEL_MAX, PANEL_ZEN] {
        let said = Rc::new(Cell::new(px(0.)));
        let drawn = Rc::new(Cell::new(Bounds::default()));
        let window = cx.add_window(|_, cx| Row {
            layout: PlayLayout::new(cx),
            max,
            said: Rc::clone(&said),
            drawn: Rc::clone(&drawn),
        });
        let sizes = [(500., 700.), (640., 620.), (700., 1000.), (900., 700.)];
        let wider = [(1024., 768.), (1320., 880.), (1600., 900.), (2200., 1200.)];
        for (width, height) in sizes.into_iter().chain(wider) {
            cx.simulate_window_resize(window.into(), size(px(width), px(height)));
            for _ in 0..3 {
                cx.update_window(window.into(), |_, window, cx| {
                    window.simulate_next_frame(cx);
                    window.draw(cx).clear(cx);
                })
                .expect("the window is open");
            }
            let (said, drawn) = (said.get(), drawn.get().size.width);
            assert!(
                (said - drawn).abs() < px(1.),
                "the panel at {width}×{height}, at most {max:?}: said {said:?}, drawn {drawn:?}"
            );
        }
    }
}
