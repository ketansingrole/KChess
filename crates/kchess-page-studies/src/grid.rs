use kchess_ui::text;

use super::*;

#[derive(Default)]
pub(super) struct RowHeights {
    card_width: Pixels,
    pub(super) heights: Vec<Pixels>,
}

impl RowHeights {
    pub(super) fn fit(&mut self, card_width: Pixels, rows: usize) {
        if self.card_width != card_width {
            self.card_width = card_width;
            self.heights.clear();
        }
        self.heights.resize(rows, Pixels::ZERO);
    }

    pub(super) fn record(&mut self, row: usize, height: Pixels) -> bool {
        match self.heights.get_mut(row) {
            Some(kept) if *kept != height => {
                *kept = height;
                true
            }
            _ => false,
        }
    }
}

pub(super) fn estimated_row(card_width: Pixels) -> Pixels {
    card_width + px(150.)
}

pub(super) fn resolved_heights(measured: &[Pixels], estimate: Pixels) -> Vec<Pixels> {
    let usual = measured
        .iter()
        .copied()
        .find(|height| *height > Pixels::ZERO)
        .unwrap_or(estimate);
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

pub(super) fn view_span(
    viewport: Bounds<Pixels>,
    grid: Bounds<Pixels>,
    window: Pixels,
) -> (Pixels, Pixels) {
    let (top, bottom) = if viewport.size.height > Pixels::ZERO && grid.size.height > Pixels::ZERO {
        (viewport.top() - grid.top(), viewport.bottom() - grid.top())
    } else {
        (Pixels::ZERO, window)
    };
    let margin = (bottom - top).max(px(200.));
    (top - margin, bottom + margin)
}

pub(super) fn rows_in_view(
    heights: &[Pixels],
    gap: Pixels,
    top: Pixels,
    bottom: Pixels,
) -> (std::ops::Range<usize>, Pixels, Pixels) {
    let (mut first, mut last) = (heights.len(), 0);
    let (mut above, mut below) = (Pixels::ZERO, Pixels::ZERO);
    let mut y = Pixels::ZERO;
    for (row, height) in heights.iter().enumerate() {
        let space = if row > 0 { gap } else { Pixels::ZERO };
        let (start, end) = (y + space, y + space + *height);
        if end < top {
            above = end;
        } else if start <= bottom {
            first = first.min(row);
            last = row + 1;
        } else {
            below += space + *height;
        }
        y = end;
    }
    if first >= last {
        return (0..0, y, Pixels::ZERO);
    }
    (first..last, above, below)
}

impl StudiesPage {
    fn study_card(
        &mut self,
        study: &Study,
        card_width: Pixels,
        found: &[String],
        now: f64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (id, name) = (study.id.clone(), study.name.clone());
        let summary = self.summary(study);
        let board = summary
            .as_ref()
            .map(|summary| self.preview(&summary.fen, cx).into());
        let event = summary
            .as_ref()
            .map(|summary| summary.event.as_str())
            .filter(|event| *event != name);
        let players = summary.as_ref().map(|summary| summary.players.as_str());
        let description = [players, event]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let chapters = study.chapters.len();
        let cloud = study.cloud.as_ref();
        let location = format!(
            "{}{}",
            if cloud.is_none() {
                text::studies::ON_THIS_DEVICE
            } else {
                text::studies::OFFLINE_LICHESS
            },
            if chapters > 0 {
                format!(
                    " · {}",
                    text::studies::chapters_count(text::Count::of(chapters as f64))
                )
            } else {
                String::new()
            }
        );
        let upload_label = if cloud.is_some_and(|cloud| cloud.structure_changed) {
            text::studies::UPLOAD_AS_NEW_CLOUD_STUDY
        } else if cloud.is_none() {
            text::studies::UPLOAD_TO_LICHESS
        } else {
            text::studies::UPLOAD_CHANGES
        };
        let uploading = self.uploading.as_deref() == Some(id.as_str());
        let page = cx.entity().downgrade();
        let upload_id = id.clone();
        let open_id = id.clone();
        widgets::StudyCard {
            id: id.clone(),
            name,
            picture: board.map(widgets::CardPicture::Board),
            location,
            description: (!description.is_empty()).then_some(description),
            edited: Some(study.updated_at_ms())
                .filter(|at| *at > 0.)
                .map(|at| text::studies::edited(time_ago(at, now))),
            rows: 3,
            menu: Some(self.menu(study).into_any_element()),
            action: Button::new(SharedString::from(format!("upload-{id}")))
                .outline()
                .small()
                .w_full()
                .icon(icon("cloud-upload"))
                .label(upload_label)
                .loading(uploading)
                .disabled(self.uploading.is_some())
                .on_click(move |_, window, cx| {
                    page.update(cx, |page, cx| {
                        page.upload(upload_id.clone(), false, window, cx)
                    })
                    .ok();
                })
                .into_any_element(),
            width: card_width,
            on_open: std::rc::Rc::new(move |window, cx| Self::open(open_id.clone(), window, cx)),
            found: found.to_vec(),
        }
        .into_any_element()
    }

    pub(super) fn render_cards(
        &mut self,
        studies: Vec<&Study>,
        found: Vec<String>,
        width: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (count, card_width) = widgets::columns(width, CARD_MIN, CARD_GAP);
        let now = now_ms() as f64;
        let rows = studies.len().div_ceil(count);
        let heights = {
            let mut measured = self.row_heights.borrow_mut();
            measured.fit(card_width, rows);
            resolved_heights(&measured.heights, estimated_row(card_width))
        };
        let (top, bottom) = view_span(
            self.scroll.bounds(),
            self.grid.bounds(),
            window.viewport_size().height,
        );
        let (shown, above, below) = rows_in_view(&heights, CARD_GAP, top, bottom);
        let mut grid_rows: Vec<AnyElement> = Vec::new();
        for row in shown.clone() {
            let cards: Vec<AnyElement> = studies
                .iter()
                .skip(row * count)
                .take(count)
                .map(|study| self.study_card(study, card_width, &found, now, cx))
                .collect();
            let heights = std::rc::Rc::clone(&self.row_heights);
            let entity = cx.entity().downgrade();
            let probe = canvas(
                move |area, window, _| {
                    if heights.borrow_mut().record(row, area.size.height) {
                        let entity = entity.clone();
                        window.on_next_frame(move |_, cx| {
                            entity.update(cx, |_, cx| cx.notify()).ok();
                        });
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full();
            grid_rows.push(
                h_flex()
                    .relative()
                    .items_stretch()
                    .gap(CARD_GAP)
                    .when(row > 0, |line| line.mt(CARD_GAP))
                    .child(probe)
                    .children(cards)
                    .into_any_element(),
            );
        }
        v_flex()
            .relative()
            .child(self.grid.probe(cx))
            .child(div().h(above))
            .children(grid_rows)
            .child(div().h(below))
            .into_any_element()
    }
}
