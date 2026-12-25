use std::ops::Range;

use crate::picture::{Picture, distance, median_colour};

const SPAN: usize = 3;
const FLAT_RANGE: f32 = 18.;
const LEAST_STEP: f32 = 8.;
pub(crate) const MIN_SQUARE: f32 = 7.;
pub(crate) const CUT: f32 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lines {
    pub start: f32,
    pub step: f32,
    pub score: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grid {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub score: f32,
    pub gap: f32,
}

pub(crate) fn flats(luma: &[f32], width: usize) -> Vec<f32> {
    let mut flats = Vec::with_capacity(luma.len());
    for row in luma.chunks_exact(width.max(1)) {
        let start = flats.len();
        flats.extend(row.array_windows::<SPAN>().map(|stretch| {
            let (low, high) = stretch
                .iter()
                .fold((f32::MAX, f32::MIN), |(low, high), &v| {
                    (low.min(v), high.max(v))
                });
            if high - low <= FLAT_RANGE {
                stretch.iter().sum::<f32>() / SPAN as f32
            } else {
                f32::NAN
            }
        }));
        flats.resize(start + width, f32::NAN);
    }
    flats
}

pub(crate) fn flats_both_ways(picture: &Picture) -> [Vec<f32>; 2] {
    let (width, height) = (picture.width, picture.height);
    let luma = picture.luma();
    let turned = transpose(&luma, width, height);
    [flats(&luma, width), flats(&turned, height)]
}

pub(crate) fn edges(flats: &[f32], width: usize, rows: Range<usize>, skip: usize) -> Vec<f32> {
    let mut rise = vec![0f32; width + 1];
    let mut fall = vec![0f32; width + 1];
    let margin = SPAN + skip;
    if width < 2 * margin {
        return rise;
    }
    let boundaries = margin..width - margin + 1;
    for y in rows {
        let Some(row) = flats.get(y * width..(y + 1) * width) else {
            break;
        };
        let sums = rise[boundaries.clone()]
            .iter_mut()
            .zip(&mut fall[boundaries.clone()]);
        for ((rise, fall), (left, right)) in sums.zip(row.iter().zip(&row[margin + skip..])) {
            let step = right - left;
            *rise += if step >= LEAST_STEP { step } else { 0. };
            *fall -= if step <= -LEAST_STEP { step } else { 0. };
        }
    }
    rise.iter().zip(&fall).map(|(r, f)| r.min(*f)).collect()
}

pub(crate) fn transpose(luma: &[f32], width: usize, height: usize) -> Vec<f32> {
    let mut turned = vec![0.; luma.len()];
    for y in 0..height {
        for x in 0..width {
            turned[x * height + y] = luma[y * width + x];
        }
    }
    turned
}

pub(crate) fn search(
    edges: &[f32],
    steps: (f32, f32),
    increment: f32,
    keep: usize,
    cut: f32,
) -> Vec<Lines> {
    let len = edges.len().saturating_sub(1) as f32;
    let near: Vec<f32> = (0..edges.len())
        .map(|at| {
            edges[at.saturating_sub(1)..(at + 2).min(edges.len())]
                .iter()
                .fold(0f32, |a, &b| a.max(b))
                .sqrt()
        })
        .collect();
    let strength = |at: f32| near.get(at.round() as usize).copied().unwrap_or(0.);
    let mut found = Vec::new();
    let mut step = steps.0.max(MIN_SQUARE);
    while step <= steps.1 && 8. * step <= len + 2. * (step * cut).max(1.) {
        let reach = (step * cut).max(1.);
        let mut best = Lines {
            start: 0.,
            step,
            score: 0.,
        };
        let mut start = -reach.ceil();
        while start + 8. * step <= len + reach {
            let score: f32 = (1..8).map(|k| strength(start + k as f32 * step)).sum();
            if score > best.score {
                best = Lines { start, step, score };
            }
            start += 1.;
        }
        if best.score > 0. {
            found.push(best);
        }
        step += increment;
    }
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Lines> = Vec::new();
    for lines in found {
        let differs = |other: &Lines| {
            (lines.step - other.step).abs() > 0.06 * other.step
                || (lines.start - other.start).abs() > 0.3 * other.step
        };
        if kept.iter().all(differs) {
            kept.push(lines);
            if kept.len() == keep {
                break;
            }
        }
    }
    kept
}

pub(crate) fn refine(edges: &[f32], lines: Lines) -> Lines {
    let mut points = Vec::new();
    let radius = (lines.step * 0.15).max(2.);
    for k in 1..8 {
        let guess = lines.start + k as f32 * lines.step;
        let low = (guess - radius).floor().max(0.) as usize;
        let high = ((guess + radius).ceil() as usize).min(edges.len().saturating_sub(1));
        let near = |at: usize| {
            let off = (at as f32 - guess) / (radius + 1.);
            edges[at] * (1. - off * off)
        };
        let Some(peak_at) = (low..=high).max_by(|&a, &b| near(a).total_cmp(&near(b))) else {
            continue;
        };
        let peak = edges[peak_at];
        if peak <= 0. {
            continue;
        }
        let (mut weight, mut sum) = (0., 0.);
        let from = peak_at.saturating_sub(2);
        let around = edges
            .get(from..=(peak_at + 2).min(edges.len() - 1))
            .unwrap_or_default();
        for (at, &edge) in (from..).zip(around) {
            if edge >= 0.5 * peak {
                weight += edge;
                sum += edge * at as f32;
            }
        }
        points.push((k as f32, sum / weight, peak.sqrt()));
    }
    let Some((start, step)) = least_squares_line(&points) else {
        return lines;
    };
    let tolerance = (lines.step * 0.03).max(1.5);
    let close: Vec<_> = points
        .iter()
        .copied()
        .filter(|&(k, x, _)| (x - start - k * step).abs() <= tolerance)
        .collect();
    let (start, step) = if close.len() < points.len() {
        match least_squares_line(&close) {
            Some(fitted) => fitted,
            None => return lines,
        }
    } else {
        (start, step)
    };
    if (step - lines.step).abs() > 0.1 * lines.step {
        return lines;
    }
    Lines {
        step,
        start,
        ..lines
    }
}

fn least_squares_line(points: &[(f32, f32, f32)]) -> Option<(f32, f32)> {
    if points.len() < 4 {
        return None;
    }
    let (mut w, mut sk, mut sx, mut skk, mut skx) = (0., 0., 0., 0., 0.);
    for &(k, x, weight) in points {
        w += weight;
        sk += weight * k;
        sx += weight * x;
        skk += weight * k * k;
        skx += weight * k * x;
    }
    let denominator = w * skk - sk * sk;
    if denominator.abs() < f32::EPSILON {
        return None;
    }
    let step = (w * skx - sk * sx) / denominator;
    Some(((sx - step * sk) / w, step))
}

fn span(lines: Lines, len: usize) -> Range<usize> {
    let start = lines.start.max(0.) as usize;
    let end = ((lines.start + 8. * lines.step).ceil().max(0.) as usize).min(len);
    start.min(end)..end
}

struct Axes<'a> {
    along: &'a [f32],
    across: &'a [f32],
    width: usize,
    height: usize,
    skip: usize,
    cut: f32,
}

fn follow(axes: &Axes, first: Lines) -> Vec<(Lines, Lines)> {
    let mut found = Vec::new();
    let across = edges(axes.across, axes.height, span(first, axes.width), axes.skip);
    for second in search(
        &across,
        (first.step * 0.92, first.step * 1.08),
        0.25,
        2,
        axes.cut,
    ) {
        let second = refine(&across, second);
        let along = edges(axes.along, axes.width, span(second, axes.height), axes.skip);
        if let Some(&again) = search(
            &along,
            (second.step * 0.95, second.step * 1.05),
            0.25,
            1,
            axes.cut,
        )
        .first()
        {
            let again = refine(&along, again);
            found.push((
                again,
                Lines {
                    score: second.score,
                    ..second
                },
            ));
        }
    }
    found
}

pub(crate) fn candidates(
    picture: &Picture,
    [level, turned]: &[Vec<f32>; 2],
    skip: usize,
    cut: f32,
) -> Vec<Grid> {
    let (width, height) = (picture.width, picture.height);
    let largest = width.min(height) as f32 / (8. - 2. * cut);
    let mut grids = Vec::new();
    let columns = Axes {
        along: level,
        across: turned,
        width,
        height,
        skip,
        cut,
    };
    let rows = Axes {
        along: turned,
        across: level,
        width: height,
        height: width,
        skip,
        cut,
    };
    for first in search(
        &edges(level, width, 0..height, skip),
        (MIN_SQUARE, largest),
        0.5,
        3,
        cut,
    ) {
        for (x, y) in follow(&columns, first) {
            grids.push(Grid {
                x: x.start,
                y: y.start,
                width: x.step,
                height: y.step,
                score: x.score + y.score,
                gap: 0.,
            });
        }
    }
    for first in search(
        &edges(turned, height, 0..width, skip),
        (MIN_SQUARE, largest),
        0.5,
        3,
        cut,
    ) {
        for (y, x) in follow(&rows, first) {
            grids.push(Grid {
                x: x.start,
                y: y.start,
                width: x.step,
                height: y.step,
                score: x.score + y.score,
                gap: 0.,
            });
        }
    }
    grids.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut distinct: Vec<Grid> = Vec::new();
    for grid in grids {
        let same = |other: &Grid| {
            (grid.x - other.x).abs() < 0.25 * other.width
                && (grid.y - other.y).abs() < 0.25 * other.height
                && (grid.width - other.width).abs() < 0.05 * other.width
        };
        let square = (grid.width / grid.height - 1.).abs() < 0.08;
        if square && !distinct.iter().any(same) {
            distinct.push(grid);
        }
    }
    distinct
}

pub(crate) fn gap(picture: &Picture, grid: &Grid, colours: [[f32; 3]; 2]) -> f32 {
    let (width, height) = (picture.width, picture.height);
    let is_drawn_line = |at: f32, down: bool| -> bool {
        let (start, step, len, across_len) = if down {
            (grid.y, grid.height, height, width)
        } else {
            (grid.x, grid.width, width, height)
        };
        if at < 0. || at as usize >= across_len {
            return false;
        }
        let pixels: Vec<[f32; 3]> = (0..(8. * step) as usize)
            .map(|k| start + k as f32)
            .filter(|&along| along >= 0. && (along as usize) < len)
            .map(|along| {
                let (x, y) = if down {
                    (at as usize, along as usize)
                } else {
                    (along as usize, at as usize)
                };
                picture.rgb[y * width + x]
            })
            .collect();
        let Some(colour) = median_colour(pixels.iter().copied()) else {
            return false;
        };
        let alike = pixels
            .iter()
            .filter(|&&p| distance(p, colour) <= 20.)
            .count();
        alike * 10 >= pixels.len() * 8 && distance_from_blends(colour, colours) > 24.
    };
    let mut widths = Vec::new();
    for down in [true, false] {
        let (start, step) = if down {
            (grid.x, grid.width)
        } else {
            (grid.y, grid.height)
        };
        let reach = (step * 0.1).ceil() as isize;
        for k in 1..8 {
            let edge = start + k as f32 * step;
            let lined: Vec<bool> = (-reach..=reach)
                .map(|offset| is_drawn_line((edge + offset as f32).floor(), down))
                .collect();
            let at_edge = reach as usize;
            let Some(centre) = [at_edge, at_edge - 1, at_edge + 1]
                .into_iter()
                .find(|&at| lined.get(at) == Some(&true))
            else {
                widths.push(0.);
                continue;
            };
            let before = lined[..centre].iter().rev().take_while(|l| **l).count();
            let after = lined[centre + 1..].iter().take_while(|l| **l).count();
            widths.push((before + after + 1) as f32);
        }
    }
    widths.sort_by(f32::total_cmp);
    widths[widths.len() / 2]
}

fn distance_from_blends(colour: [f32; 3], [a, b]: [[f32; 3]; 2]) -> f32 {
    let along = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let length = along.iter().map(|c| c * c).sum::<f32>();
    let share = if length > 0. {
        ((0..3).map(|c| (colour[c] - a[c]) * along[c]).sum::<f32>() / length).clamp(0., 1.)
    } else {
        0.
    };
    distance(colour, [0, 1, 2].map(|c| a[c] + share * along[c]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edges_one_row_at_a_time(
        luma: &[f32],
        width: usize,
        rows: Range<usize>,
        skip: usize,
    ) -> Vec<f32> {
        let mut rise = vec![0f32; width + 1];
        let mut fall = vec![0f32; width + 1];
        if width < 2 * (SPAN + skip) {
            return rise;
        }
        let flat = |stretch: &[f32]| {
            let (low, high) = stretch
                .iter()
                .fold((f32::MAX, f32::MIN), |(low, high), &v| {
                    (low.min(v), high.max(v))
                });
            (high - low <= FLAT_RANGE).then(|| stretch.iter().sum::<f32>() / stretch.len() as f32)
        };
        let mut flats = Vec::with_capacity(width);
        for y in rows {
            let Some(row) = luma.get(y * width..(y + 1) * width) else {
                break;
            };
            flats.clear();
            flats.extend(row.windows(SPAN).map(flat));
            for boundary in SPAN + skip..=width - SPAN - skip {
                let (Some(left), Some(right)) =
                    (flats[boundary - skip - SPAN], flats[boundary + skip])
                else {
                    continue;
                };
                let step = right - left;
                if step >= LEAST_STEP {
                    rise[boundary] += step;
                } else if step <= -LEAST_STEP {
                    fall[boundary] -= step;
                }
            }
        }
        rise.iter().zip(&fall).map(|(r, f)| r.min(*f)).collect()
    }

    #[test]
    fn edges_from_shared_flats_match_edges_worked_out_one_row_at_a_time() {
        let mut seed = 7u32;
        let mut random = |below: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) % below
        };
        let mut scored = 0;
        for width in (0..24).chain([64, 97]) {
            for height in [0, 1, 40] {
                for (square, levels, scale) in [(1, 256, 1.), (5, 40, 1.), (8, 5, 2.), (9, 60, 0.7)]
                {
                    let shades: Vec<f32> = (0..200)
                        .map(|_| 100. + random(levels) as f32 * scale)
                        .collect();
                    let mut luma: Vec<f32> = (0..width * height)
                        .map(|at| shades[at / width / square * 13 % 100 + at % width / square])
                        .collect();
                    for _ in 0..luma.len() / 20 {
                        let at = random(luma.len() as u32) as usize;
                        luma[at] += [18., -18., 8., -8., 0.1][random(5) as usize];
                    }
                    luma.extend(std::iter::repeat_n(200., width / 2));
                    let flats = flats(&luma, width);
                    let past_the_last_stretch = width.saturating_sub(SPAN - 1);
                    assert!(
                        flats
                            .chunks_exact(width.max(1))
                            .all(|row| row[past_the_last_stretch..].iter().all(|v| v.is_nan())),
                        "width {width}, height {height}"
                    );
                    for skip in [0, 1, 3, 6] {
                        for rows in [0..height, height / 3..height / 2, 0..height + 3, 2..2] {
                            let plain = edges_one_row_at_a_time(&luma, width, rows.clone(), skip);
                            let shared = edges(&flats, width, rows.clone(), skip);
                            assert_eq!(
                                shared.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                                plain.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                                "width {width}, height {height}, rows {rows:?}, skip {skip}"
                            );
                            scored += plain.iter().filter(|&&v| v > 0.).count();
                        }
                    }
                }
            }
        }
        assert!(scored > 1000, "only {scored} boundaries scored");
    }

    #[test]
    fn a_stronger_step_beside_an_edge_does_not_move_the_lines() {
        let mut edges = vec![0.; 700];
        for k in 1..8 {
            edges[27 + 80 * k..30 + 80 * k].fill(17_000.);
        }
        edges[572..574].fill(18_000.);
        let lines = Lines {
            start: 30.,
            step: 79.39,
            score: 1.,
        };
        let refined = refine(&edges, lines);
        assert!((refined.start - 28.).abs() < 0.1, "{refined:?}");
        assert!((refined.step - 80.).abs() < 0.01, "{refined:?}");
    }
}
