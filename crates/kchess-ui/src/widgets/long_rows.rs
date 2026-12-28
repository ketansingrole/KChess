use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{rows_in_view, view_span};

const SAME_HEIGHT: Pixels = px(0.5);

#[derive(Default)]
struct Sheet {
    lead: Cell<Pixels>,
    size: Cell<Size<Pixels>>,
    scale: Cell<f32>,
    measured: RefCell<Vec<Pixels>>,
    laid: RefCell<Vec<Pixels>>,
    made: RefCell<BTreeSet<usize>>,
}

fn space(row: usize, gap: Pixels) -> Pixels {
    if row > 0 { gap } else { Pixels::ZERO }
}

fn top_of(row: usize, heights: &[Pixels], gap: Pixels) -> Pixels {
    let above: Pixels = heights[..row].iter().copied().sum();
    above + gap * row as f32
}

fn row_at(y: Pixels, heights: &[Pixels], gap: Pixels) -> Option<usize> {
    let mut bottom = Pixels::ZERO;
    heights.iter().enumerate().position(|(row, height)| {
        bottom += space(row, gap) + *height;
        bottom > y
    })
}

fn first_and_last(count: usize) -> impl Iterator<Item = usize> {
    [0, count.saturating_sub(1)]
        .into_iter()
        .filter(move |row| *row < count)
}

fn reaching_the_rows((from, to): (Pixels, Pixels), all: Pixels) -> (Pixels, Pixels) {
    let seen_and_one_side = (to - from) * (2. / 3.);
    (from.min(all - seen_and_one_side), to.max(seen_and_one_side))
}

impl Sheet {
    fn heights(&self, count: usize, estimate: Pixels, scale: f32) -> Vec<Pixels> {
        let mut measured = self.measured.borrow_mut();
        if self.scale.replace(scale) != scale {
            measured.clear();
        }
        measured.resize(count, Pixels::ZERO);
        let known = || measured.iter().filter(|height| **height > Pixels::ZERO);
        let usual = match known().count() {
            0 => estimate,
            rows => known().copied().sum::<Pixels>() / rows as f32,
        };
        measured
            .iter()
            .map(|height| {
                if *height > Pixels::ZERO {
                    *height
                } else {
                    usual
                }
            })
            .collect()
    }

    fn laid_out(&self, area: Bounds<Pixels>, scroll: &ScrollHandle) -> bool {
        self.lead
            .set(area.top() - scroll.bounds().top() - scroll.offset().y);
        let resized = self.size.replace(area.size).width != area.size.width;
        if resized {
            self.measured.borrow_mut().fill(Pixels::ZERO);
            self.made.take();
        }
        resized
    }
}

#[derive(Default)]
pub struct LongRows {
    scroll: ScrollHandle,
    sheet: Rc<Sheet>,
    focus: RefCell<HashMap<(usize, &'static str), FocusHandle>>,
}

impl LongRows {
    pub fn scroll(&self) -> &ScrollHandle {
        &self.scroll
    }

    pub fn to_top(&self) {
        self.scroll.set_offset(Point::default());
    }

    pub fn focus_of(&self, row: usize, control: &'static str, cx: &App) -> FocusHandle {
        self.focus
            .borrow_mut()
            .entry((row, control))
            .or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
            .clone()
    }

    fn drawn(&self, heights: &[Pixels], gap: Pixels, window: &Window) -> BTreeSet<usize> {
        let viewport = self.scroll.bounds();
        let top = viewport.top() + self.scroll.offset().y + self.sheet.lead.get();
        let sheet = Bounds::new(point(viewport.left(), top), self.sheet.size.get());
        let span = view_span(viewport, sheet, window.viewport_size().height);
        let (from, to) = reaching_the_rows(span, top_of(heights.len(), heights, gap));
        let focused = self
            .focus
            .borrow()
            .iter()
            .find(|(_, handle)| handle.is_focused(window))
            .map(|((row, _), _)| *row);
        let beside = focused.map(|row| row.saturating_sub(1)..heights.len().min(row + 2));
        rows_in_view(heights, gap, from, to)
            .0
            .chain(beside.into_iter().flatten())
            .chain(first_and_last(heights.len()))
            .collect()
    }

    fn hold_the_row_at_the_top(&self, heights: &[Pixels], gap: Pixels) {
        let laid = self.sheet.laid.borrow();
        let offset = self.scroll.offset();
        let seen_from = -(offset.y + self.sheet.lead.get());
        let held = Some(seen_from)
            .filter(|from| *from > Pixels::ZERO)
            .and_then(|from| row_at(from, &laid, gap))
            .filter(|row| *row < heights.len());
        if let Some(row) = held {
            let moved = top_of(row, heights, gap) - top_of(row, &laid, gap);
            self.scroll.set_offset(point(offset.x, offset.y - moved));
        }
    }

    fn laid_heights<V: 'static>(
        &self,
        count: usize,
        (gap, estimate): (Pixels, Pixels),
        window: &mut Window,
        cx: &mut Context<V>,
        row: &mut impl FnMut(usize, &mut Context<V>) -> AnyElement,
    ) -> Vec<Pixels> {
        let scale = window.scale_factor();
        let mut heights = self.sheet.heights(count, estimate, scale);
        let width = self.sheet.size.get().width;
        if width > Pixels::ZERO {
            let room = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
            for index in self.drawn(&heights, gap, window) {
                if !self.sheet.made.borrow().contains(&index) {
                    let line = v_flex().w(width).child(row(index, cx));
                    let height = line
                        .into_any_element()
                        .layout_as_root(room, window, cx)
                        .height;
                    self.sheet.measured.borrow_mut()[index] = height;
                }
            }
            heights = self.sheet.heights(count, estimate, scale);
            self.hold_the_row_at_the_top(&heights, gap);
        }
        heights
    }

    pub fn draw<V: 'static>(
        &self,
        count: usize,
        (gap, estimate): (Pixels, Pixels),
        window: &mut Window,
        cx: &mut Context<V>,
        mut row: impl FnMut(usize, &mut Context<V>) -> AnyElement,
    ) -> Div {
        let heights = self.laid_heights(count, (gap, estimate), window, cx, &mut row);
        let drawn = self.drawn(&heights, gap, window);
        self.focus
            .borrow_mut()
            .retain(|(row, _), _| drawn.contains(row));
        let whole = drawn.len() == count;
        let mut lines: Vec<AnyElement> = Vec::new();
        let mut left_out = Vec::new();
        let mut next = 0;
        for index in drawn.iter().copied().chain([count]) {
            if index > next {
                let from = top_of(next, &heights, gap);
                let to = top_of(index - 1, &heights, gap) + heights[index - 1];
                let skipped = to - from + space(next, gap);
                left_out.push((from, to));
                lines.push(div().h(skipped).flex_none().into_any_element());
            }
            if let Some(height) = heights.get(index) {
                let line = row(index, cx);
                lines.push(
                    v_flex()
                        .relative()
                        .flex_none()
                        .when(index > 0, |line| line.mt(gap))
                        .child(self.row_probe(index, *height, whole, cx))
                        .child(line)
                        .into_any_element(),
                );
            }
            next = index + 1;
        }
        self.sheet.laid.replace(heights);
        self.sheet.made.replace(drawn);
        v_flex()
            .relative()
            .child(self.sheet_probe(left_out, cx))
            .children(lines)
    }

    fn sheet_probe<V: 'static>(
        &self,
        left_out: Vec<(Pixels, Pixels)>,
        cx: &mut Context<V>,
    ) -> impl IntoElement + use<V> {
        let (sheet, scroll) = (Rc::clone(&self.sheet), self.scroll.clone());
        let page = cx.entity().downgrade();
        canvas(
            move |area, window, _| {
                let resized = sheet.laid_out(area, &scroll);
                let seen = scroll.bounds();
                let blank = seen.size.height > Pixels::ZERO
                    && left_out.iter().any(|(from, to)| {
                        area.top() + *from < seen.bottom() && area.top() + *to > seen.top()
                    });
                if blank || (resized && !left_out.is_empty()) {
                    draw_again(&page, window);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    fn row_probe<V: 'static>(
        &self,
        row: usize,
        taken_as: Pixels,
        whole: bool,
        cx: &mut Context<V>,
    ) -> impl IntoElement + use<V> {
        let sheet = Rc::clone(&self.sheet);
        let page = cx.entity().downgrade();
        canvas(
            move |area, window, _| {
                let height = area.size.height;
                if let Some(measured) = sheet.measured.borrow_mut().get_mut(row) {
                    *measured = height;
                }
                if !whole && (height - taken_as).abs() > SAME_HEIGHT {
                    draw_again(&page, window);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }
}

fn draw_again<V: 'static>(page: &WeakEntity<V>, window: &mut Window) {
    let page = page.clone();
    window.on_next_frame(move |_, cx| {
        page.update(cx, |_, cx| cx.notify()).ok();
    });
}
