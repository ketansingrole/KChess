use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _,
    Render, StyleRefinement, Styled as _, TestAppContext, TextRun, Window, WindowHandle, div, font,
    px,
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

struct Waiting {
    drawn: Rc<Cell<usize>>,
    shown: fn(&App) -> AnyElement,
}

impl Render for Waiting {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.drawn.set(self.drawn.get() + 1);
        (self.shown)(cx)
    }
}

struct Around(Entity<Waiting>);

impl Render for Around {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(gpui_kit::black())
            .child(AnyView::from(self.0.clone()).cached(StyleRefinement::default().size_full()))
    }
}

struct Waited {
    window: WindowHandle<Around>,
    drawn: Rc<Cell<usize>>,
}

impl Waited {
    fn open(cx: &mut TestAppContext, reduced_motion: bool, shown: fn(&App) -> AnyElement) -> Self {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            cx.set_reduce_motion(reduced_motion);
        });
        let drawn = Rc::default();
        let page = Waiting {
            drawn: Rc::clone(&drawn),
            shown,
        };
        let window = cx.add_window(|_, cx| Around(cx.new(|_| page)));
        cx.run_until_parked();
        Waited { window, drawn }
    }

    fn does_not_draw_again(&self, cx: &mut TestAppContext) {
        let before = self.drawn.get();
        assert!(before > 0);
        for _ in 0..5 {
            cx.executor().advance_clock(Duration::from_millis(50));
            let asked = self
                .window
                .update(cx, |_, window, cx| window.simulate_next_frame(cx))
                .unwrap();
            assert_eq!(asked, 0, "asked for the page to be drawn");
            cx.run_until_parked();
        }
        assert_eq!(self.drawn.get(), before);
    }

    fn bars(&self, cx: &mut TestAppContext, later: Duration) -> Vec<f32> {
        cx.executor().advance_clock(later);
        self.window
            .update(cx, |_, window, cx| {
                window.simulate_present(cx);
                let mut alphas: Vec<f32> = window
                    .painted_quads()
                    .iter()
                    .filter_map(|quad| quad.background.as_solid())
                    .filter(|color| *color != gpui_kit::black())
                    .map(|color| color.a)
                    .collect();
                alphas.dedup();
                alphas
            })
            .unwrap()
    }
}

fn placeholder(_: &App) -> AnyElement {
    Skeleton::new()
        .bg(gpui_kit::white())
        .rounded(px(4.))
        .into_any_element()
}

const PULSE: Duration = Duration::from_secs(2);

#[gpui_kit::test]
fn a_turning_spinner_does_not_draw_its_page_again(cx: &mut TestAppContext) {
    Waited::open(cx, false, |_| {
        kchess_ui::widgets::spinner(kchess_ui::widgets::SpinnerSize::BesideText).into_any_element()
    })
    .does_not_draw_again(cx);
}

#[gpui_kit::test]
fn placeholders_do_not_draw_their_page_again(cx: &mut TestAppContext) {
    let rows = |_: &App| {
        let palette = crate::theme::Palette::of(
            &crate::theme::colors(crate::theme::DEFAULT_THEME, &[], true),
            true,
        );
        kchess_ui::widgets::loading_rows("waiting", "Loading", 3, &palette).into_any_element()
    };
    Waited::open(cx, false, rows).does_not_draw_again(cx);
}

#[gpui_kit::test]
fn a_placeholder_pulses_as_the_window_presents(cx: &mut TestAppContext) {
    let page = Waited::open(cx, false, placeholder);
    let drawn = page.drawn.get();
    let into_the_pulse = page.bars(cx, PULSE / 4);
    let faintest = page.bars(cx, PULSE / 4);
    assert_eq!(faintest, [0.5]);
    assert!(into_the_pulse[0] > 0.5 && into_the_pulse[0] < 1.);

    page.window
        .update(cx, |_, _, cx| cx.notify())
        .expect("the window is open");
    cx.run_until_parked();
    assert_eq!(
        page.drawn.get(),
        drawn,
        "the page around it alone was drawn"
    );
    assert_eq!(page.bars(cx, PULSE / 2), [1.]);
    assert_eq!(page.bars(cx, PULSE / 2), [0.5], "still pulsing when reused");
}

#[gpui_kit::test]
fn a_placeholder_stands_still_with_reduced_motion(cx: &mut TestAppContext) {
    let page = Waited::open(cx, true, placeholder);
    assert_eq!(page.bars(cx, PULSE / 4), [1.]);
    assert_eq!(page.bars(cx, PULSE / 4), [1.]);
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
