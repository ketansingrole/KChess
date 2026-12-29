use super::*;
use kchess_ui::theme::chess;

const DEST_DOT_SHARE: f32 = 0.195 * std::f32::consts::SQRT_2;

pub(super) struct Frame {
    pub(super) state: BoardState,
    pub(super) pieces: Board,
    pub(super) selected: Option<Square>,
    pub(super) lifted: Option<Square>,
    pub(super) hovered: Option<Square>,
    pub(super) show_dests: bool,
    pub(super) set: looks::Pieces,
    pub(super) queued: Vec<(Square, Square)>,
    pub(super) premove_dests: Vec<Square>,
    pub(super) drop_dests: Vec<Square>,
    pub(super) sliding: Vec<Square>,
}

fn paint_dot(window: &mut Window, cell: Bounds<Pixels>, side: Pixels, color: Hsla) {
    let diameter = side * DEST_DOT_SHARE;
    let dot = Bounds::new(
        point(
            cell.center().x - diameter / 2.,
            cell.center().y - diameter / 2.,
        ),
        size(diameter, diameter),
    );
    window.paint_quad(gpui_kit::fill(dot, color).corner_radii(diameter / 2.));
}

pub(super) fn paint_frame(frame: Frame, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let side = bounds.size.width / 8.;
    let place = |square: Square| cell_at(frame.state.orientation, square);
    let corners = looks::capped(&frame.state.corners, side);
    let rounded = |square: Square| looks::square_corners(place(square), &corners);
    let at = |square: Square| -> Bounds<Pixels> {
        let (column, row) = place(square);
        Bounds::new(
            point(
                bounds.origin.x + side * column as f32,
                bounds.origin.y + side * row as f32,
            ),
            size(side, side),
        )
    };
    let fill = |window: &mut Window, square: Square, color: Hsla| {
        window.paint_quad(gpui_kit::fill(at(square), color).corner_radii(rounded(square)));
    };
    if let Some((from, to)) = frame.state.last_move {
        fill(window, from, chess::last_move());
        fill(window, to, chess::last_move());
    }
    if let Some(selected) = frame.selected {
        fill(window, selected, chess::selected());
        if frame.show_dests {
            for &to in frame.state.dests.get(&selected).into_iter().flatten() {
                let cell = at(to);
                if frame.hovered == Some(to) {
                    fill(window, to, chess::destination_hover());
                } else if frame.pieces.piece_at(to).is_some() {
                    paint_corners(window, cell, rounded(to), chess::destination_corner());
                } else {
                    paint_dot(window, cell, side, chess::destination());
                }
            }
        }
    }
    if frame.show_dests {
        for &to in &frame.drop_dests {
            if frame.hovered == Some(to) {
                fill(window, to, chess::destination_hover());
                continue;
            }
            let cell = at(to);
            paint_dot(window, cell, side, chess::destination());
        }
    }
    for &(from, to) in &frame.queued {
        fill(window, from, chess::premove());
        fill(window, to, chess::premove());
    }
    if frame.show_dests {
        for &to in &frame.premove_dests {
            let cell = at(to);
            if frame.hovered == Some(to) {
                fill(window, to, chess::premove_hover());
                continue;
            }
            if frame.pieces.piece_at(to).is_some() {
                paint_corners(window, cell, rounded(to), chess::premove_hover());
                continue;
            }
            paint_dot(window, cell, side, chess::premove());
        }
    }
    if let Some(square) = frame.state.hint {
        paint_hint(at(square), window);
    }
    if !frame.state.blindfold {
        paint_pieces(&frame, side, &at, window, cx);
    }
    for circle in &frame.state.circles {
        paint_circle(circle, at(circle.square), window);
    }
    for arrow in &frame.state.arrows {
        paint_arrow(
            arrow,
            side,
            at(arrow.from).center(),
            at(arrow.to).center(),
            window,
        );
    }
}

fn paint_pieces(
    frame: &Frame,
    side: Pixels,
    at: &dyn Fn(Square) -> Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let pixels = (side.as_f32() * window.scale_factor()).round() as u32;
    let viewer = window.current_view();
    for square in frame.pieces.occupied() {
        if Some(square) == frame.lifted || frame.sliding.contains(&square) {
            continue;
        }
        let Some(piece) = frame.pieces.piece_at(square) else {
            continue;
        };
        if let Some(image) = looks::piece_image(&frame.set, piece, pixels, viewer, cx) {
            let cell = at(square);
            let _ = window.paint_image(cell, cell, Corners::default(), image, 0, false);
        }
    }
}

const SHAPE_OPACITY: f32 = 0.6;

fn paint_circle(circle: &Circle, cell: Bounds<Pixels>, window: &mut Window) {
    let side = cell.size.width;
    let width = side * (4. / 64.);
    let outer = side * (0.5 - 2. / 64.) + width / 2.;
    let center = cell.center();
    window.paint_quad(
        gpui_kit::fill(
            Bounds::new(
                point(center.x - outer, center.y - outer),
                size(outer * 2., outer * 2.),
            ),
            Hsla::transparent_black(),
        )
        .corner_radii(outer)
        .border_widths(width)
        .border_color(circle.color.opacity(SHAPE_OPACITY)),
    );
}

fn paint_hint(cell: Bounds<Pixels>, window: &mut Window) {
    let unit = cell.size.width / 100.;
    let center = cell.center();
    let ring = |radius: f32, width: f32, fill_color: Hsla, border: Hsla, window: &mut Window| {
        let outer = unit * (radius + width / 2.);
        let bounds = Bounds::new(
            point(center.x - outer, center.y - outer),
            size(outer * 2., outer * 2.),
        );
        window.paint_quad(
            gpui_kit::fill(bounds, fill_color)
                .corner_radii(outer)
                .border_widths(unit * width)
                .border_color(border),
        );
    };
    let green = chess::hint();
    let tint = green.opacity(kchess_ui::theme::Tint::Soft.share());
    let disc = unit * 42.;
    window.paint_quad(
        gpui_kit::fill(
            Bounds::new(
                point(center.x - disc, center.y - disc),
                size(disc * 2., disc * 2.),
            ),
            tint,
        )
        .corner_radii(disc),
    );
    ring(
        42.,
        14.,
        Hsla::transparent_black(),
        chess::hint_halo(),
        window,
    );
    ring(42., 9., Hsla::transparent_black(), green, window);
}

fn paint_arrow(
    arrow: &Arrow,
    side: Pixels,
    from: Point<Pixels>,
    to: Point<Pixels>,
    window: &mut Window,
) {
    let side = side.as_f32();
    let width = arrow.width / 64. * side;
    let (dx, dy) = (
        to.x.as_f32() - from.x.as_f32(),
        to.y.as_f32() - from.y.as_f32(),
    );
    let length = (dx * dx + dy * dy).sqrt();
    if length <= f32::EPSILON {
        return;
    }
    let (ux, uy) = (dx / length, dy / length);
    let (left_x, left_y) = (-uy, ux);
    let end = (
        to.x.as_f32() - ux * 10. / 64. * side,
        to.y.as_f32() - uy * 10. / 64. * side,
    );
    let base = (end.0 - ux * 2.05 * width, end.1 - uy * 2.05 * width);
    let tip = (end.0 + ux * 0.95 * width, end.1 + uy * 0.95 * width);
    let at =
        |(x, y): (f32, f32), offset: f32| point(px(x + left_x * offset), px(y + left_y * offset));
    let start = (from.x.as_f32(), from.y.as_f32());
    let half = width / 2.;
    let mut path = PathBuilder::fill();
    path.move_to(at(start, half));
    path.line_to(at(base, half));
    path.line_to(at(base, 2. * width));
    path.line_to(at(tip, 0.));
    path.line_to(at(base, -2. * width));
    path.line_to(at(base, -half));
    path.line_to(at(start, -half));
    path.arc_to(
        point(px(half), px(half)),
        px(0.),
        false,
        false,
        at(start, half),
    );
    path.close();
    if let Ok(path) = path.build() {
        let color = arrow.color.opacity(arrow.opacity * SHAPE_OPACITY);
        window.paint_path(path, color);
    }
}

const CAPTURE_CIRCLE_RADIUS: f32 = 0.5657;

fn paint_corners(window: &mut Window, cell: Bounds<Pixels>, board: Corners<Pixels>, color: Hsla) {
    let side = cell.size.width;
    let radius = side * CAPTURE_CIRCLE_RADIUS;
    let cut = side * (0.5 - (CAPTURE_CIRCLE_RADIUS.powi(2) - 0.25).sqrt());
    let corners = [
        (cell.origin, 1., 1., board.top_left),
        (
            point(cell.origin.x + side, cell.origin.y),
            -1.,
            1.,
            board.top_right,
        ),
        (
            point(cell.origin.x + side, cell.origin.y + side),
            -1.,
            -1.,
            board.bottom_right,
        ),
        (
            point(cell.origin.x, cell.origin.y + side),
            1.,
            -1.,
            board.bottom_left,
        ),
    ];
    for (corner, dx, dy, rounded) in corners {
        if rounded > px(0.) {
            continue;
        }
        let mut path = PathBuilder::fill();
        path.move_to(corner);
        path.line_to(point(corner.x + cut * dx, corner.y));
        path.arc_to(
            point(radius, radius),
            px(0.),
            false,
            (dx * dy) < 0.,
            point(corner.x, corner.y + cut * dy),
        );
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

pub(super) fn check_rings(side: Pixels) -> Vec<(Pixels, Hsla)> {
    const BANDS: usize = 28;
    let glow = chess::check_glow();
    let reach = side * std::f32::consts::FRAC_1_SQRT_2;
    let (solid, gone) = (reach * 0.25, reach * 0.89);
    let mut rings = Vec::with_capacity(BANDS + 1);
    let mut below = 0f32;
    for band in 0..BANDS {
        let outer = gone - (gone - solid) * (band as f32 / BANDS as f32);
        let middle = gone - (gone - solid) * ((band as f32 + 0.5) / BANDS as f32);
        let wanted = (gone - middle) / (gone - solid);
        let alpha = 1. - (1. - wanted) / (1. - below);
        below = wanted;
        let mut color = red_between(glow.rim, glow.body, wanted);
        color.a = alpha.clamp(0., 1.);
        rings.push((outer, color));
    }
    const CORE: usize = 6;
    for step in 0..CORE {
        let share = step as f32 / CORE as f32;
        rings.push((
            solid * (1. - share),
            red_between(glow.body, glow.core, share),
        ));
    }
    rings
}

fn red_between(from: Hsla, to: Hsla, share: f32) -> Hsla {
    let (from, to) = (from.to_rgb(), to.to_rgb());
    Rgba {
        r: from.r + (to.r - from.r) * share,
        g: from.g + (to.g - from.g) * share,
        b: from.b + (to.b - from.b) * share,
        a: 1.,
    }
    .into()
}
