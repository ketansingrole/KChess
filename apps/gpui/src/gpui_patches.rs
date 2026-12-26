use std::sync::Arc;

use gpui_kit::{
    AppContext as _, Context, IntoElement, Render, TestAppContext, TextRun, Window, div, font, px,
};

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui_kit::test]
fn text_not_shown_for_a_while_is_not_shaped_again(cx: &mut TestAppContext) {
    let window = cx.add_window(|_, _| Blank);
    let run = TextRun {
        len: "Puzzles".len(),
        font: font("Inter"),
        ..Default::default()
    };
    cx.update_window(window.into(), |_, window, cx| {
        let shaped =
            window
                .text_system()
                .layout_line("Puzzles", px(14.), std::slice::from_ref(&run), None);
        for _ in 0..4 {
            window.refresh();
            window.draw(cx).clear(cx);
        }
        let again =
            window
                .text_system()
                .layout_line("Puzzles", px(14.), std::slice::from_ref(&run), None);
        assert!(Arc::ptr_eq(&shaped, &again), "shaped again");
    })
    .unwrap();
}

struct Framed;

impl Render for Framed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::component::window_border()
    }
}

#[gpui_kit::test]
fn a_zoomed_window_is_resized_at_the_edges_it_shows(cx: &mut TestAppContext) {
    use gpui_kit::{Decorations, Modifiers, MouseButton, ResizeEdge, Tiling, point, size};
    cx.update(gpui_kit::init);
    let window = cx.add_window(|_, _| Framed).into();
    let (width, height) = (px(1600.), px(1000.));
    cx.simulate_window_resize(window, size(width, height));
    let tiling = Tiling::default();
    cx.simulate_window_decorations_change(window, Decorations::Client { tiling });
    let mut frame = None;
    for zoom in [1., 0.5, 2.] {
        let (inset, before) = cx
            .update_window(window, |_, window, cx| {
                window.set_zoom(zoom);
                window.draw(cx).clear(cx);
                let requests = window.frame_requests();
                let inset = requests.inset.expect("the invisible frame's width");
                let shown = gpui_kit::component::window_paddings(window).right;
                assert_eq!(inset, shown * zoom, "at {zoom}");
                assert_eq!(inset, *frame.get_or_insert(inset), "at {zoom}");
                (inset, requests.resizes.len())
            })
            .unwrap();
        let mut pointer = gpui_kit::VisualTestContext::from_window(window, cx);
        for at in [
            point(width - inset - px(1.), height / 2.),
            point(width / 2., height - inset - px(1.)),
            point(width / 2., height / 2.),
        ] {
            pointer.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
            pointer.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        }
        let resizes = cx
            .update_window(window, |_, window, _| window.frame_requests().resizes)
            .unwrap();
        assert_eq!(
            resizes[before..],
            [ResizeEdge::Right, ResizeEdge::Bottom],
            "at {zoom}"
        );
    }
}

#[gpui_kit::test]
fn a_zoomed_windows_menu_opens_at_the_pointer(cx: &mut TestAppContext) {
    use gpui_kit::point;
    let window = cx.add_window(|_, _| Blank);
    cx.update_window(window.into(), |_, window, _| {
        window.set_zoom(2.);
        window.show_window_menu(point(px(500.), px(10.)));
        assert_eq!(window.frame_requests().menus, [point(px(1000.), px(20.))]);
    })
    .unwrap();
}

struct Waiting {
    drawn: std::rc::Rc<std::cell::Cell<usize>>,
}

impl Render for Waiting {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.drawn.set(self.drawn.get() + 1);
        kchess_ui::widgets::spinner(kchess_ui::widgets::SpinnerSize::BesideText)
    }
}

#[gpui_kit::test]
fn a_turning_spinner_does_not_draw_its_page_again(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::component::init(cx);
        cx.set_reduce_motion(false);
    });
    let drawn = std::rc::Rc::default();
    let page = Waiting {
        drawn: std::rc::Rc::clone(&drawn),
    };
    let window = cx.add_window(|_, _| page);
    cx.run_until_parked();
    let before = drawn.get();
    for _ in 0..5 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(50));
        let asked = window
            .update(cx, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        assert_eq!(asked, 0, "the spinner asked for the page to be drawn");
        cx.run_until_parked();
    }
    assert!(before > 0);
    assert_eq!(drawn.get(), before);
}

#[test]
fn an_icon_uses_the_drawing_made_for_its_size() {
    let fluent = [12, 16, 20, 24, 28, 32, 48];
    assert_eq!(gpui_kit::icon_drawing(14., 1., &fluent), Some((16, 16)));
    assert_eq!(gpui_kit::icon_drawing(16., 1., &fluent), Some((16, 16)));
    assert_eq!(gpui_kit::icon_drawing(12., 1., &fluent), Some((12, 12)));
    assert_eq!(gpui_kit::icon_drawing(14., 2., &fluent), Some((32, 32)));
    assert_eq!(gpui_kit::icon_drawing(16., 2., &fluent), Some((32, 32)));
    assert_eq!(gpui_kit::icon_drawing(12., 2., &fluent), Some((24, 24)));
    assert_eq!(gpui_kit::icon_drawing(14., 2., &[16]), Some((16, 32)));
    assert_eq!(gpui_kit::icon_drawing(14., 1., &[16]), Some((16, 16)));
    assert_eq!(gpui_kit::icon_drawing(12., 1., &[16, 20]), Some((16, 10)));
    assert_eq!(gpui_kit::icon_drawing(14., 1.25, &fluent), Some((20, 20)));
    assert_eq!(gpui_kit::icon_drawing(20., 1.25, &fluent), Some((28, 25)));
    assert_eq!(gpui_kit::icon_drawing(18., 1.5, &[16]), Some((16, 24)));
    assert_eq!(gpui_kit::icon_drawing(12., 1., &[]), None);
}

#[test]
fn an_icon_is_the_same_size_on_every_display() {
    let sets: [&[u32]; 4] = [
        &[12, 16, 20, 24, 28, 32, 48],
        &[16, 20, 24, 28, 32, 48],
        &[16, 20, 24, 28],
        &[16],
    ];
    for drawn in sets {
        for box_points in 10..=40 {
            let points = box_points as f32;
            let (_, retina) = gpui_kit::icon_drawing(points, 2., drawn).expect("a drawing");
            let size = retina as f32 / 2.;
            for scale in [1., 1.25, 1.5, 1.75, 2., 2.25, 2.5, 3.] {
                let (_, side) = gpui_kit::icon_drawing(points, scale, drawn).expect("a drawing");
                let on_screen = side as f32 / scale;
                assert!(
                    (on_screen - size).abs() <= 0.5 / scale + 1e-3,
                    "a {points} pt box with drawings {drawn:?} is {on_screen} pt at {scale}x                      and {size} pt at 2x"
                );
            }
        }
    }
    let fluent = [12, 16, 20, 24, 28, 32, 48];
    assert_eq!(gpui_kit::icon_drawing(18., 1., &fluent), Some((16, 16)));
    assert_eq!(gpui_kit::icon_drawing(18., 2., &fluent), Some((32, 32)));
    assert_eq!(gpui_kit::icon_drawing(18., 1.5, &fluent), Some((24, 24)));
}

#[test]
fn an_icon_without_every_size_still_finds_its_drawing() {
    let renderer = gpui_kit::SvgRenderer::new(std::sync::Arc::new(crate::assets::Assets));
    let side = |name: &str, points: i32, scale: f32| {
        let device = (points as f32 * scale * 2.).ceil() as i32;
        let params = gpui_kit::RenderSvgParams {
            path: format!("icons/{name}.svg").into(),
            size: gpui_kit::size(
                gpui_kit::DevicePixels(device),
                gpui_kit::DevicePixels(device),
            ),
            scale_milli: (scale * 1000.) as u32,
        };
        renderer.icon_drawing_for(&params).map(|(_, side)| side)
    };
    assert_eq!(side("monitor", 14, 1.), Some(16));
    assert_eq!(side("monitor", 14, 2.), Some(32));
    assert_eq!(side("monitor", 18, 1.), Some(16));
    assert_eq!(side("monitor", 18, 1.25), Some(20));
    assert_eq!(side("swords", 14, 1.), Some(16));
    assert_eq!(side("swords", 14, 2.), Some(32));
    assert_eq!(side("swords", 18, 1.5), Some(24));
}
