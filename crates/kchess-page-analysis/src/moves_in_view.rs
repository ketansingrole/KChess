use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use super::move_rows::{Block, Rows, SMALL_TREE};
use super::*;

const SAME_HEIGHT: Pixels = px(0.5);

pub(super) struct MovesInView {
    pub(super) scroll: ScrollHandle,
    pub(super) drawn_whole_up_to: Cell<usize>,
    width: Cell<Pixels>,
    lead: Cell<Pixels>,
    measured_at: Cell<(Pixels, f32, bool)>,
    measured: RefCell<HashMap<Block, Pixels>>,
    focus: RefCell<HashMap<SharedString, FocusHandle>>,
    focus_before: RefCell<HashMap<SharedString, FocusHandle>>,
}

impl Default for MovesInView {
    fn default() -> Self {
        MovesInView {
            scroll: ScrollHandle::default(),
            drawn_whole_up_to: Cell::new(SMALL_TREE),
            width: Cell::default(),
            lead: Cell::default(),
            measured_at: Cell::default(),
            measured: RefCell::default(),
            focus: RefCell::default(),
            focus_before: RefCell::default(),
        }
    }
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

    pub(super) fn heights(
        &self,
        rows: &Rows<'_>,
        current: Option<(usize, &str)>,
        figurines: bool,
        window: &mut Window,
        mut measure: impl FnMut(usize, Pixels, &mut Window) -> Pixels,
    ) -> Option<Vec<Pixels>> {
        let width = self.width.get();
        let drawn_as = (width, window.scale_factor(), figurines);
        if width <= Pixels::ZERO {
            return None;
        }
        let known = self.measured.take();
        let same_place = self.measured_at.replace(drawn_as) == drawn_as;
        let mut measured = HashMap::new();
        let mut of_moves = None;
        let heights = (0..rows.len())
            .map(|row| {
                let Some(block) = rows.block(row, current) else {
                    return *of_moves.get_or_insert_with(|| measure(row, width, window));
                };
                let height = known
                    .get(&block)
                    .filter(|_| same_place)
                    .copied()
                    .unwrap_or_else(|| measure(row, width, window));
                measured.insert(block, height);
                height
            })
            .collect();
        self.measured.replace(measured);
        Some(heights)
    }

    pub(super) fn drawn(
        &self,
        heights: &[Pixels],
        beside: impl IntoIterator<Item = usize>,
        window: &Window,
    ) -> BTreeSet<usize> {
        let (seen, list_top) = seen(&self.scroll, window);
        let sheet = Bounds::new(
            point(
                seen.left(),
                list_top + self.scroll.offset().y + self.lead.get(),
            ),
            size(seen.size.width, heights.iter().copied().sum::<Pixels>()),
        );
        let (from, to) = widgets::view_span(seen, sheet, window.viewport_size().height);
        widgets::rows_in_view(heights, Pixels::ZERO, from, to)
            .0
            .chain(beside)
            .collect()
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

    pub(super) fn block_probe(
        self: &Rc<Self>,
        page: WeakEntity<AnalysisPage>,
        block: Block,
    ) -> impl IntoElement + use<> {
        let this = self.clone();
        canvas(
            move |area, window, _| {
                let before = this.measured.borrow().get(&block).copied();
                if before.is_some_and(|before| (before - area.size.height).abs() > SAME_HEIGHT) {
                    this.measured.borrow_mut().insert(block, area.size.height);
                    draw_again(&page, window);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }
}

fn draw_again(page: &WeakEntity<AnalysisPage>, window: &mut Window) {
    let page = page.clone();
    window.on_next_frame(move |_, cx| {
        page.update(cx, |_, cx| cx.notify()).ok();
    });
}
