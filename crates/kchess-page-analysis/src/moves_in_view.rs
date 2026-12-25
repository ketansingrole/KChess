use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use super::move_rows::{Amount, RowKey, Rows};
use super::*;

const REVEAL_ROOM: Pixels = px(8.);
const LINE: Pixels = px(24.);
const USUAL_MOVE: Pixels = px(50.);
const USUAL_LETTER: Pixels = px(6.5);

#[derive(Clone, Copy)]
struct Measured {
    amount: Amount,
    height: Pixels,
}

struct TopRow {
    path: String,
    piece: Option<usize>,
    y: Pixels,
}

struct View {
    top: Pixels,
    bottom: Pixels,
    drawn: std::ops::Range<usize>,
}

#[derive(Default)]
pub(super) struct MovesInView {
    pub(super) scroll: ScrollHandle,
    pub(super) reveal_focused: Rc<Cell<bool>>,
    width: Cell<Pixels>,
    lead: Cell<Pixels>,
    measured_at: Cell<(Pixels, f32)>,
    measured: RefCell<HashMap<String, Vec<Option<Measured>>>>,
    top: RefCell<Option<TopRow>>,
    focused: RefCell<Option<SharedString>>,
    focus: RefCell<HashMap<SharedString, FocusHandle>>,
    focus_before: RefCell<HashMap<SharedString, FocusHandle>>,
}

fn estimated(amount: Amount, width: Pixels) -> Pixels {
    let lines = |length: Pixels| (length / width.max(USUAL_MOVE)).ceil();
    LINE * (lines(USUAL_MOVE * amount.moves as f32) + lines(USUAL_LETTER * amount.letters as f32))
}

fn seen(scroll: &ScrollHandle, window: &Window) -> (Bounds<Pixels>, Pixels) {
    let whole = Bounds::new(Point::default(), window.viewport_size());
    let list = scroll.bounds();
    if list.size.height > Pixels::ZERO {
        (list.intersect(&whole), list.top())
    } else {
        (whole, Pixels::ZERO)
    }
}

impl MovesInView {
    pub(super) fn focused(&self, window: &Window) -> Option<SharedString> {
        let now = self
            .focus
            .borrow()
            .iter()
            .find(|(_, handle)| handle.is_focused(window))
            .map(|(id, _)| id.clone());
        if *self.focused.borrow() != now {
            self.reveal_focused.set(now.is_some());
            self.focused.replace(now.clone());
        }
        self.focus_before.replace(self.focus.take());
        now
    }

    pub(super) fn focus_of(&self, id: &SharedString, cx: &App) -> FocusHandle {
        self.focus
            .borrow_mut()
            .entry(id.clone())
            .or_insert_with(|| {
                self.focus_before
                    .borrow_mut()
                    .remove(id)
                    .unwrap_or_else(|| cx.focus_handle().tab_index(0).tab_stop(true))
            })
            .clone()
    }

    pub(super) fn place(
        &self,
        rows: &Rows<'_>,
        reveal: Option<usize>,
        window: &mut Window,
        mut measure: impl FnMut(usize, Pixels, &mut Window) -> Pixels,
    ) -> (Vec<Pixels>, std::ops::Range<usize>) {
        let (width, scale) = (self.width.get(), window.scale_factor());
        if self.measured_at.replace((width, scale)) != (width, scale) {
            self.measured.borrow_mut().clear();
        }
        let mut heights: Vec<Pixels> = (0..rows.len())
            .map(|row| match rows.amount(row) {
                None => widgets::SHEET_ROW,
                Some(amount) => self
                    .measured(rows, row, amount)
                    .unwrap_or_else(|| estimated(amount, width)),
            })
            .collect();
        let mut jumped = false;
        loop {
            self.hold_still(rows, &heights);
            let mut view = self.view(&heights, window);
            if let Some(row) = reveal.filter(|row| jumped || !view.drawn.contains(row))
                && self.jump_to(row, &heights, &view)
            {
                jumped = true;
                view = self.view(&heights, window);
            }
            self.remember_top(rows, &heights, view.top);
            let unknown: Vec<(usize, Amount)> = view
                .drawn
                .clone()
                .filter_map(|row| Some((row, rows.amount(row)?)))
                .filter(|(row, amount)| self.measured(rows, *row, *amount).is_none())
                .collect();
            if width <= Pixels::ZERO || unknown.is_empty() {
                return (heights, view.drawn);
            }
            for (row, amount) in unknown {
                let height = measure(row, width, window);
                self.record(rows.key(row), amount, height);
                heights[row] = height;
            }
        }
    }

    fn measured(&self, rows: &Rows<'_>, row: usize, amount: Amount) -> Option<Pixels> {
        let RowKey { path, piece } = rows.key(row)?;
        let measured = self.measured.borrow();
        let known = (*measured.get(path)?.get(piece?)?)?;
        (known.amount == amount).then_some(known.height)
    }

    fn record(&self, key: Option<RowKey<'_>>, amount: Amount, height: Pixels) -> bool {
        let Some(RowKey {
            path,
            piece: Some(piece),
        }) = key
        else {
            return false;
        };
        let mut measured = self.measured.borrow_mut();
        let pieces = measured.entry(path.to_string()).or_default();
        if pieces.len() <= piece {
            pieces.resize(piece + 1, None);
        }
        let before = pieces[piece].replace(Measured { amount, height });
        before.is_none_or(|before| before.height != height)
    }

    fn view(&self, heights: &[Pixels], window: &Window) -> View {
        let (seen, list_top) = seen(&self.scroll, window);
        let total = heights.iter().copied().sum::<Pixels>();
        let sheet = Bounds::new(
            point(
                seen.left(),
                list_top + self.scroll.offset().y + self.lead.get(),
            ),
            size(seen.size.width, total),
        );
        let (from, to) = widgets::view_span(seen, sheet, window.viewport_size().height);
        View {
            top: seen.top() - sheet.top(),
            bottom: seen.bottom() - sheet.top(),
            drawn: widgets::rows_in_view(heights, Pixels::ZERO, from, to).0,
        }
    }

    fn jump_to(&self, row: usize, heights: &[Pixels], view: &View) -> bool {
        let list = self.scroll.bounds().size.height;
        if list > heights.iter().copied().sum::<Pixels>() + self.lead.get() {
            return false;
        }
        let from = heights[..row].iter().copied().sum::<Pixels>();
        let to = from + heights[row];
        let mut offset = self.scroll.offset();
        if to + REVEAL_ROOM > view.bottom {
            offset.y -= to + REVEAL_ROOM - view.bottom;
        } else if from - REVEAL_ROOM < view.top {
            offset.y += view.top - (from - REVEAL_ROOM);
        }
        offset.y = offset.y.min(Pixels::ZERO);
        self.scroll.set_offset(offset);
        true
    }

    fn remember_top(&self, rows: &Rows<'_>, heights: &[Pixels], top: Pixels) {
        let mut y = Pixels::ZERO;
        let row = heights.iter().position(|height| {
            let below = y + *height > top;
            if !below {
                y += *height;
            }
            below
        });
        let key = row.and_then(|row| rows.key(row));
        self.top.replace(key.map(|key| TopRow {
            path: key.path.to_string(),
            piece: key.piece,
            y,
        }));
    }

    fn hold_still(&self, rows: &Rows<'_>, heights: &[Pixels]) {
        let mut top = self.top.borrow_mut();
        let Some(top) = top.as_mut() else { return };
        let key = RowKey {
            path: &top.path,
            piece: top.piece,
        };
        let Some(row) = (0..rows.len()).find(|row| rows.key(*row) == Some(key)) else {
            return;
        };
        let y = heights[..row].iter().copied().sum::<Pixels>();
        if y != top.y && self.scroll.max_offset().y > Pixels::ZERO {
            let mut offset = self.scroll.offset();
            offset.y = (offset.y - (y - top.y)).min(Pixels::ZERO);
            self.scroll.set_offset(offset);
            top.y = y;
        }
    }

    pub(super) fn sheet_probe(
        self: &Rc<Self>,
        page: WeakEntity<AnalysisPage>,
        left_out: Vec<(Pixels, Pixels)>,
    ) -> impl IntoElement + use<> {
        let this = self.clone();
        canvas(
            move |area, window, _| {
                let (seen, list_top) = seen(&this.scroll, window);
                this.lead
                    .set(area.top() - list_top - this.scroll.offset().y);
                let resized = this.width.replace(area.size.width) != area.size.width;
                let blank = seen.size.height > Pixels::ZERO
                    && left_out.iter().any(|(from, to)| {
                        area.top() + *from < seen.bottom() && area.top() + *to > seen.top()
                    });
                if resized || blank {
                    draw_again(&page, window);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    pub(super) fn row_probe(
        self: &Rc<Self>,
        page: WeakEntity<AnalysisPage>,
        rows: &Rows<'_>,
        row: usize,
    ) -> Option<impl IntoElement + use<>> {
        let amount = rows.amount(row)?;
        let key = rows.key(row)?;
        let (path, piece) = (key.path.to_string(), key.piece);
        let this = self.clone();
        Some(
            canvas(
                move |area, window, _| {
                    let key = RowKey { path: &path, piece };
                    if this.record(Some(key), amount, area.size.height) {
                        draw_again(&page, window);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
    }
}

fn draw_again(page: &WeakEntity<AnalysisPage>, window: &mut Window) {
    let page = page.clone();
    window.on_next_frame(move |_, cx| {
        page.update(cx, |_, cx| cx.notify()).ok();
    });
}
