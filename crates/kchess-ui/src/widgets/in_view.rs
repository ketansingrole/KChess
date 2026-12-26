use gpui_kit::{Bounds, Pixels, px};

pub fn view_span(
    viewport: Bounds<Pixels>,
    rows: Bounds<Pixels>,
    window: Pixels,
) -> (Pixels, Pixels) {
    let (top, bottom) = if viewport.size.height > Pixels::ZERO && rows.size.height > Pixels::ZERO {
        (viewport.top() - rows.top(), viewport.bottom() - rows.top())
    } else {
        (Pixels::ZERO, window)
    };
    let margin = (bottom - top).max(px(200.));
    (top - margin, bottom + margin)
}

pub fn rows_in_view(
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
