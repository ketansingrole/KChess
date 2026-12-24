use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::v_flex;
use gpui_kit::*;
use kchess_ui::direction::h_flex;

use kchess_ui_app::board_size;

use crate::page::PageTab;
use crate::widgets;

pub const PAGE_TOP: Pixels = px(24.);
pub const PAGE_BOTTOM: Pixels = px(40.);
pub const PANEL_MIN: Pixels = px(300.);
pub const PANEL_MAX: Pixels = px(560.);
pub const PANEL_ZEN: Pixels = px(340.);
pub const LAYOUT_GAP: Pixels = px(24.);

pub fn panel_style(height: Pixels, max_width: Pixels) -> StyleRefinement {
    let mut style = StyleRefinement {
        flex_grow: Some(1.),
        flex_shrink: Some(1.),
        flex_basis: Some(relative(0.).into()),
        ..Default::default()
    };
    style.min_size.width = Some(PANEL_MIN.into());
    style.max_size.width = Some(max_width.into());
    style.size.height = Some(height.into());
    style
}

pub fn side_padding(window: &Window) -> Pixels {
    (window.viewport_size().width * 0.026)
        .max(px(14.))
        .min(px(36.))
}

fn whole_squares(side: Pixels, scale: f32) -> Pixels {
    let square = (side.as_f32() * scale / 8.).floor().max(1.);
    px(square * 8. / scale)
}

thread_local! {
    static PAGE_AREAS: RefCell<HashMap<WindowId, Size<Pixels>>> = RefCell::default();
}

pub fn page_area_probe() -> impl IntoElement {
    canvas(
        |area, window, _| {
            let id = window.window_handle().window_id();
            PAGE_AREAS.with_borrow_mut(|areas| areas.insert(id, area.size));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

pub fn page_area(window: &Window) -> Option<Size<Pixels>> {
    let id = window.window_handle().window_id();
    PAGE_AREAS.with_borrow(|areas| areas.get(&id).copied())
}

pub fn column_width(window: &Window, max: Pixels, measured: Pixels) -> Pixels {
    let page = page_area(window).map(|area| area.width - side_padding(window) * 2.);
    let width = match page {
        Some(width) => width,
        None if measured > px(0.) => measured,
        None => window.viewport_size().width - side_padding(window) * 2.,
    };
    width.min(max)
}

pub(crate) type Above = fn(&Window) -> Pixels;

#[derive(Default)]
pub struct Measured {
    bounds: Rc<Cell<Bounds<Pixels>>>,
    page: Rc<Cell<Option<Size<Pixels>>>>,
    above: Option<Above>,
    above_then: Rc<Cell<Pixels>>,
}

impl Measured {
    pub(crate) fn under(above: Above) -> Measured {
        Measured {
            above: Some(above),
            ..Measured::default()
        }
    }

    fn above(&self, window: &Window) -> Pixels {
        self.above.map_or(px(0.), |above| above(window))
    }

    pub fn size(&self) -> Size<Pixels> {
        self.bounds.get().size
    }

    pub fn size_in(&self, window: &Window) -> Size<Pixels> {
        let measured = self.size();
        match (self.page.get(), page_area(window)) {
            (Some(then), Some(now)) if measured.width > px(0.) => {
                let grown = self.above(window) - self.above_then.get();
                size(
                    (measured.width + now.width - then.width).max(px(0.)),
                    (measured.height + now.height - then.height - grown).max(px(0.)),
                )
            }
            _ => measured,
        }
    }

    pub fn bounds(&self) -> Bounds<Pixels> {
        self.bounds.get()
    }

    pub fn probe<V: 'static>(&self, cx: &mut Context<V>) -> impl IntoElement + use<V> {
        self.probe_then(cx, |_, _| {})
    }

    pub fn probe_then<V: 'static>(
        &self,
        cx: &mut Context<V>,
        changed: fn(&mut V, &mut Context<V>),
    ) -> impl IntoElement + use<V> {
        let bounds = Rc::clone(&self.bounds);
        let page = Rc::clone(&self.page);
        let above = self.above;
        let above_then = Rc::clone(&self.above_then);
        let entity = cx.entity().downgrade();
        canvas(
            move |area, window, _| {
                page.set(page_area(window));
                above_then.set(above.map_or(px(0.), |above| above(window)));
                if bounds.get() != area {
                    bounds.set(area);
                    let entity = entity.clone();
                    window.on_next_frame(move |_, cx| {
                        entity
                            .update(cx, |view, cx| {
                                changed(view, cx);
                                cx.notify();
                            })
                            .ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }
}

fn tab_rows<T: PageTab<V>, V>(window: &Window) -> widgets::PillRows {
    let page = page_area(window).map_or(window.viewport_size().width, |area| area.width);
    widgets::PillRows::new(&T::pills(), page - side_padding(window) * 2., window)
}

pub fn tab_bar_height<T: PageTab<V>, V>(window: &Window) -> Pixels {
    PAGE_TOP + tab_rows::<T, V>(window).height()
}

pub fn tab_bar<T: PageTab<V>, V: 'static>(
    id: &'static str,
    window: &Window,
    cx: &App,
) -> impl IntoElement + use<T, V> {
    let palette = cx.global::<kchess_ui::theme::Palette>();
    div()
        .flex_none()
        .px(side_padding(window))
        .pt(PAGE_TOP)
        .child(widgets::pill_bar(
            id,
            T::pills(),
            &tab_rows::<T, V>(window),
            T::stored(cx).index(),
            |index, window, cx| {
                T::ALL[index].store(cx);
                window.refresh();
            },
            palette,
        ))
}

const STACKED_ROOM_BELOW_BOARD: f32 = 260.;
const STACKED_BOARD_MAX: f32 = 760.;

pub struct PlayLayout {
    area: Measured,
    stacked: Cell<Option<Pixels>>,
}

impl PlayLayout {
    pub fn under<V: 'static>(above: Above, cx: &mut Context<V>) -> PlayLayout {
        board_size::observe(cx);
        PlayLayout {
            area: Measured::under(above),
            stacked: Cell::default(),
        }
    }

    pub fn new<V: 'static>(cx: &mut Context<V>) -> PlayLayout {
        board_size::observe(cx);
        PlayLayout {
            area: Measured::default(),
            stacked: Cell::default(),
        }
    }

    pub fn board_size(&self, window: &Window, cx: &App) -> Pixels {
        self.board_size_beside(px(0.), window, cx)
    }

    pub fn probe<V: 'static>(&self, cx: &mut Context<V>) -> impl IntoElement + use<V> {
        self.area.probe(cx)
    }

    fn area(&self, window: &Window) -> Size<Pixels> {
        let area = self.area.size_in(window);
        if area.width > px(0.) {
            return area;
        }
        match page_area(window) {
            Some(page) => size(
                page.width,
                (page.height - self.area.above(window)).max(px(0.)),
            ),
            None => area,
        }
    }

    pub fn width(&self, window: &Window) -> Pixels {
        let page = self.area(window);
        if page.width > px(0.) {
            page.width
        } else {
            window.viewport_size().width
        }
    }

    pub fn panel_width(&self, column: Pixels, max: Pixels, window: &Window) -> Pixels {
        let inside = self.width(window) - side_padding(window) * 2.;
        let room = match self.stacked.get() {
            Some(stacked) => stacked.min(inside),
            None => inside - column - LAYOUT_GAP,
        };
        room.min(max).max(PANEL_MIN)
    }

    pub(crate) fn board_size_beside(&self, extra: Pixels, window: &Window, cx: &App) -> Pixels {
        self.board_size_in(extra, px(0.), window, cx)
    }

    pub fn board_size_with_list(
        &self,
        list: Pixels,
        header: Pixels,
        window: &Window,
        cx: &App,
    ) -> Pixels {
        let inside = self.width(window) - side_padding(window) * 2.;
        if inside >= list + LAYOUT_GAP * 2. + PANEL_MIN + px(260.) {
            return self.board_size_in(list + LAYOUT_GAP, header, window, cx);
        }
        self.stacked_board(inside, px(0.), px(260.), window, cx)
    }

    fn stacked_board(
        &self,
        inside: Pixels,
        extra: Pixels,
        floor: Pixels,
        window: &Window,
        cx: &App,
    ) -> Pixels {
        let fit = inside
            .min((window.viewport_size().height - px(STACKED_ROOM_BELOW_BOARD)).max(floor))
            .min(px(STACKED_BOARD_MAX))
            .max(px(160.));
        let board = whole_squares(board_size::fitted(fit, window, cx), window.scale_factor());
        self.stacked.set(Some(board + extra));
        board
    }

    pub fn board_size_in(
        &self,
        extra_width: Pixels,
        extra_height: Pixels,
        window: &Window,
        cx: &App,
    ) -> Pixels {
        self.board_size_around(
            extra_width,
            extra_height,
            widgets::PLAYER_LINE * 2. + widgets::STACK_GAP * 2.,
            window,
            cx,
        )
    }

    pub fn board_size_around(
        &self,
        extra_width: Pixels,
        extra_height: Pixels,
        around: Pixels,
        window: &Window,
        cx: &App,
    ) -> Pixels {
        self.board_size_with_panel(px(344.), extra_width, extra_height, around, window, cx)
    }

    pub fn board_size_alone(
        &self,
        extra_width: Pixels,
        extra_height: Pixels,
        around: Pixels,
        window: &Window,
        cx: &App,
    ) -> Pixels {
        self.board_size_with_panel(px(0.), extra_width, extra_height, around, window, cx)
    }

    fn board_size_with_panel(
        &self,
        panel: Pixels,
        extra_width: Pixels,
        extra_height: Pixels,
        around: Pixels,
        window: &Window,
        cx: &App,
    ) -> Pixels {
        let page = self.area(window);
        let page_width = self.width(window);
        let width = page_width - extra_width;
        let height = if page.height > px(0.) {
            page.height
        } else {
            window.viewport_size().height - crate::shell::TOPBAR_HEIGHT
        } - extra_height;
        let viewport = window.viewport_size();
        let portrait = viewport.height > viewport.width;
        let class = crate::size_class::SizeClass::of(page_width);
        if class.is_compact() || (portrait && !class.is_expanded_or_larger()) {
            let floor = if portrait { px(260.) } else { px(0.) };
            return self.stacked_board(
                width - side_padding(window) * 2.,
                extra_width,
                floor,
                window,
                cx,
            );
        }
        self.stacked.set(None);
        let chrome = PAGE_TOP + PAGE_BOTTOM + around;
        let by_height = height - chrome;
        let by_width = width - side_padding(window) * 2. - panel;
        let fit = by_height.min(by_width).max(px(260.)).min(px(1200.));
        whole_squares(board_size::fitted(fit, window, cx), window.scale_factor())
    }

    pub fn is_stacked(&self) -> bool {
        self.stacked.get().is_some()
    }

    pub fn panel_height(&self, board: Pixels) -> Length {
        self.fixed(self.panel_height_px(board))
    }

    pub fn board_and_panel(&self, around: Pixels, window: &Window, cx: &App) -> (Pixels, Length) {
        self.board_and_panel_beside(px(0.), around, window, cx)
    }

    pub fn board_and_panel_beside(
        &self,
        extra_width: Pixels,
        around: Pixels,
        window: &Window,
        cx: &App,
    ) -> (Pixels, Length) {
        let side = self.board_size_around(extra_width, px(0.), around, window, cx);
        (side, self.fixed(side + around))
    }

    pub fn fixed(&self, height: Pixels) -> Length {
        if self.is_stacked() {
            Length::Auto
        } else {
            height.into()
        }
    }

    pub fn panel_height_px(&self, board: Pixels) -> Pixels {
        board + widgets::PLAYER_LINE * 2. + widgets::STACK_GAP * 2.
    }

    fn row(
        &self,
        board_column: impl IntoElement,
        panel: Option<AnyElement>,
        window: &Window,
    ) -> Div {
        match self.stacked.get() {
            Some(column) => v_flex()
                .items_center()
                .gap(LAYOUT_GAP)
                .px(side_padding(window))
                .child(board_column)
                .children(panel.map(|panel| div().w(column).max_w_full().child(panel))),
            None => h_flex()
                .items_start()
                .justify_center()
                .gap(LAYOUT_GAP)
                .px(side_padding(window))
                .child(board_column)
                .children(panel),
        }
    }

    pub fn render_under<V: 'static>(
        &self,
        id: &'static str,
        header: impl IntoElement,
        board_column: impl IntoElement,
        panel: Option<AnyElement>,
        window: &Window,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .size_full()
            .relative()
            .overflow_y_scroll()
            .child(self.area.probe(cx))
            .child(div().pt(PAGE_TOP).px(side_padding(window)).child(header))
            .child(self.row(board_column, panel, window).pb(PAGE_BOTTOM))
    }

    pub fn render<V: 'static>(
        &self,
        id: &'static str,
        board_column: impl IntoElement,
        panel: impl IntoElement,
        window: &Window,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .size_full()
            .relative()
            .overflow_y_scroll()
            .child(self.area.probe(cx))
            .child(
                self.row(board_column, Some(panel.into_any_element()), window)
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM),
            )
    }
}
