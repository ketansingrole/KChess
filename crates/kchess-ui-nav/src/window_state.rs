use std::time::Duration;

use gpui_kit::*;

#[derive(Clone, Copy)]
pub struct Sizes {
    pub first: (f32, f32),
    pub smallest: (f32, f32),
}

const TITLE_STRIP_HEIGHT: f32 = 52.;
const TITLE_STRIP_MIN_WIDTH: f32 = 120.;
const SAVE_DELAY: Duration = Duration::from_millis(500);

pub use kchess_contracts::types::WindowState;

type Area = (f32, f32, f32, f32);

pub fn usable(state: WindowState) -> Option<WindowState> {
    let finite = [state.x, state.y, state.width, state.height]
        .iter()
        .all(|n| n.is_finite());
    (finite && state.width > 0. && state.height > 0.).then_some(WindowState {
        x: state.x.round(),
        y: state.y.round(),
        width: state.width.round(),
        height: state.height.round(),
        ..state
    })
}

fn title_strip_display(state: &WindowState, areas: &[Area]) -> Option<Area> {
    areas.iter().copied().find(|&(x, y, width, height)| {
        let overlap = (state.x + state.width).min(x + width) - state.x.max(x);
        overlap >= TITLE_STRIP_MIN_WIDTH.min(state.width)
            && state.y >= y
            && state.y + TITLE_STRIP_HEIGHT <= y + height
    })
}

fn restored(
    sizes: Sizes,
    saved: Option<&WindowState>,
    areas: &[Area],
    primary: Area,
) -> (Option<(f32, f32)>, (f32, f32)) {
    let fit = |(width, height): (f32, f32), area: Area| {
        (
            width.min(area.2).max(sizes.smallest.0),
            height.min(area.3).max(sizes.smallest.1),
        )
    };
    let Some((saved, area)) =
        saved.and_then(|saved| Some((saved, title_strip_display(saved, areas)?)))
    else {
        return (None, fit(sizes.first, primary));
    };
    let (width, height) = fit((saved.width, saved.height), area);
    let x = saved.x.min(area.0 + area.2 - width).max(area.0);
    let y = saved.y.min(area.1 + area.3 - height).max(area.1);
    (Some((x, y)), (width, height))
}

pub fn bounds_for(
    sizes: Sizes,
    saved: Option<WindowState>,
    cx: &App,
) -> (Option<WindowBounds>, WindowState) {
    let area = |bounds: Bounds<Pixels>| {
        (
            bounds.origin.x.as_f32(),
            bounds.origin.y.as_f32(),
            bounds.size.width.as_f32(),
            bounds.size.height.as_f32(),
        )
    };
    let areas: Vec<Area> = cx
        .displays()
        .iter()
        .map(|display| area(display.visible_bounds()))
        .collect();
    let primary = cx
        .primary_display()
        .map(|display| area(display.visible_bounds()))
        .unwrap_or((0., 0., sizes.first.0, sizes.first.1));
    let (place, (width, height)) = restored(sizes, saved.as_ref(), &areas, primary);
    let windowed = match place {
        Some((x, y)) => Bounds::new(point(px(x), px(y)), size(px(width), px(height))),
        None => Bounds::centered(None, size(px(width), px(height)), cx),
    };
    let state = WindowState {
        x: windowed.origin.x.as_f32(),
        y: windowed.origin.y.as_f32(),
        width,
        height,
        maximized: saved.is_some_and(|s| s.maximized),
        full_screen: saved.is_some_and(|s| s.full_screen),
    };
    let bounds = if state.full_screen {
        WindowBounds::Fullscreen(windowed)
    } else if state.maximized {
        WindowBounds::Maximized(windowed)
    } else {
        WindowBounds::Windowed(windowed)
    };
    (Some(bounds), state)
}

pub fn track<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    keep: fn(WindowState, &mut App),
) -> Subscription {
    let pending: std::rc::Rc<std::cell::RefCell<Option<Task<()>>>> = Default::default();
    cx.observe_window_bounds(window, move |_, window, cx| {
        let bounds = window.window_bounds();
        let (normal, maximized, full_screen) = match bounds {
            WindowBounds::Windowed(bounds) => (bounds, false, false),
            WindowBounds::Maximized(bounds) => (bounds, true, false),
            WindowBounds::Fullscreen(bounds) => (bounds, false, true),
        };
        let state = WindowState {
            x: normal.origin.x.as_f32(),
            y: normal.origin.y.as_f32(),
            width: normal.size.width.as_f32(),
            height: normal.size.height.as_f32(),
            maximized,
            full_screen,
        };
        *pending.borrow_mut() = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            cx.update(|cx| keep(state, cx));
        }));
    })
}

#[cfg(test)]
mod tests {
    use super::{Area, Sizes, WindowState, restored};

    const SIZES: Sizes = Sizes {
        first: (460., 820.),
        smallest: (340., 420.),
    };
    const LAPTOP: Area = (0., 0., 1440., 900.);
    const BESIDE: Area = (1440., 0., 1920., 1080.);

    fn at(x: f32, y: f32, width: f32, height: f32) -> WindowState {
        WindowState {
            x,
            y,
            width,
            height,
            maximized: false,
            full_screen: false,
        }
    }

    #[test]
    fn a_window_comes_back_on_the_screen_it_was_on_while_it_is_there() {
        let saved = at(2000., 100., 500., 700.);
        let both = restored(SIZES, Some(&saved), &[LAPTOP, BESIDE], LAPTOP);
        assert_eq!(both, (Some((2000., 100.)), (500., 700.)));
        let unplugged = restored(SIZES, Some(&saved), &[LAPTOP], LAPTOP);
        assert_eq!(unplugged, (None, SIZES.first));
    }

    #[test]
    fn a_window_is_never_smaller_than_its_smallest() {
        let saved = at(10., 10., 50., 50.);
        let (_, size) = restored(SIZES, Some(&saved), &[LAPTOP], LAPTOP);
        assert_eq!(size, SIZES.smallest);
    }
}
