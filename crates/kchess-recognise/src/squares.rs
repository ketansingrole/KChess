mod margins;

use crate::grid::Grid;
use crate::picture::{Picture, distance, luma, median, median_colour};
pub(crate) use margins::{margin_ones_at_bottom, ones_at_bottom};

pub(crate) const FEATURE: usize = 24;
pub(crate) const PIECE_AREA: f32 = 0.03;
const MARK_AREA: f32 = 0.012;
const DIFFERENT: f32 = 24.;

pub(crate) struct Cell {
    pub rgb: Vec<[f32; 3]>,
    pub background: [f32; 3],
    pub spread: f32,
    pub blur: f32,
    pub crisp: Vec<f32>,
    pub paper: f32,
    pub floor: f32,
    pub overlays: Vec<Overlay>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Overlay {
    pub alpha: f32,
    pub colour: [f32; 3],
}

fn inset(size: usize, blur: f32) -> usize {
    ((size as f32 * 0.03).round() as usize).max(1) + (blur / 2.) as usize
}

fn band(size: usize, blur: f32) -> impl Fn(usize) -> bool + Copy {
    let inset = inset(size, blur);
    let width = ((size as f32 * 0.06).round() as usize).max(2);
    move |index| (inset..inset + width).contains(&from_edge(size, index))
}

pub(crate) fn cells(picture: &Picture, grid: &Grid, size: usize, blur: f32) -> Vec<Cell> {
    let mut cells = Vec::with_capacity(64);
    let samples = ((grid.width.max(grid.height) / size as f32).ceil() as usize).clamp(1, 4);
    let pixel = |x: f32, y: f32| {
        let x = (x.floor().max(0.) as usize).min(picture.width - 1);
        let y = (y.floor().max(0.) as usize).min(picture.height - 1);
        picture.rgb[y * picture.width + x]
    };
    for row in 0..8 {
        for column in 0..8 {
            let left = grid.x + column as f32 * grid.width + grid.gap / 2.;
            let top = grid.y + row as f32 * grid.height + grid.gap / 2.;
            let (step_x, step_y) = (
                (grid.width - grid.gap) / size as f32,
                (grid.height - grid.gap) / size as f32,
            );
            let mut rgb = Vec::with_capacity(size * size);
            for j in 0..size {
                for i in 0..size {
                    let mut sum = [0f32; 3];
                    for sy in 0..samples {
                        for sx in 0..samples {
                            let x = left + (i as f32 + (sx as f32 + 0.5) / samples as f32) * step_x;
                            let y = top + (j as f32 + (sy as f32 + 0.5) / samples as f32) * step_y;
                            let colour = pixel(x, y);
                            for c in 0..3 {
                                sum[c] += colour[c];
                            }
                        }
                    }
                    let n = (samples * samples) as f32;
                    rgb.push([sum[0] / n, sum[1] / n, sum[2] / n]);
                }
            }
            cells.push(Cell::new(size, rgb, blur));
        }
    }
    cells
}

impl Cell {
    pub(crate) fn new(size: usize, rgb: Vec<[f32; 3]>, blur: f32) -> Cell {
        let in_band = band(size, blur);
        let ring = || {
            rgb.iter()
                .enumerate()
                .filter(|(index, _)| in_band(*index))
                .map(|(_, &colour)| colour)
        };
        let background = median_colour(ring()).unwrap_or([255.; 3]);
        let mut strays: Vec<f32> = ring().map(|colour| distance(colour, background)).collect();
        strays.sort_by(f32::total_cmp);
        let spread = strays
            .get(strays.len() * 6 / 10)
            .copied()
            .unwrap_or_default();
        Cell {
            rgb,
            background,
            spread,
            blur,
            crisp: Vec::new(),
            paper: 0.,
            floor: 0.,
            overlays: Vec::new(),
        }
    }
}

pub(crate) fn checkered(cells: &[Cell]) -> Option<[[f32; 3]; 2]> {
    let class = |parity: usize| {
        median_colour(
            cells
                .iter()
                .enumerate()
                .filter(move |(index, _)| (index / 8 + index % 8) % 2 == parity)
                .map(|(_, cell)| cell.background),
        )
    };
    let (even, odd) = (class(0)?, class(1)?);
    let contrast = distance(even, odd);
    if contrast < 16. {
        return None;
    }
    let mut stray = Vec::new();
    let mut agree = 0;
    for (index, cell) in cells.iter().enumerate() {
        let (own, other) = if (index / 8 + index % 8) % 2 == 0 {
            (even, odd)
        } else {
            (odd, even)
        };
        let off = distance(cell.background, own);
        stray.push(off);
        if off < distance(cell.background, other) {
            agree += 1;
        }
    }
    let typical = median(&mut stray)?;
    (agree >= 58 && typical < 0.3 * contrast).then(|| {
        if luma(even) >= luma(odd) {
            [even, odd]
        } else {
            [odd, even]
        }
    })
}

pub(crate) fn even_out(cells: &mut [Cell], colours: [[f32; 3]; 2]) -> [[f32; 3]; 2] {
    let mut evened = colours;
    for parity in 0..2 {
        let of_parity = |index: &usize| (index / 8 + index % 8) % 2 == parity;
        let Some(typical) = median_colour(
            (0..cells.len())
                .filter(of_parity)
                .map(|index| cells[index].background),
        ) else {
            continue;
        };
        let colour = typical;
        let nearest = usize::from(distance(typical, colours[1]) < distance(typical, colours[0]));
        evened[nearest] = typical;
        let mut strays: Vec<f32> = (0..cells.len())
            .filter(of_parity)
            .flat_map(|index| {
                let cell = &cells[index];
                let in_band = band(cell.rgb.len().isqrt(), cell.blur);
                cell.rgb
                    .iter()
                    .enumerate()
                    .filter(move |(at, _)| in_band(*at))
                    .map(move |(_, &c)| distance(c, colour))
            })
            .collect();
        strays.sort_by(f32::total_cmp);
        let grain = strays
            .get(strays.len() * 6 / 10)
            .copied()
            .unwrap_or_default();
        let mut shades: Vec<f32> = (0..cells.len())
            .filter(of_parity)
            .flat_map(|index| {
                let cell = &cells[index];
                let in_band = band(cell.rgb.len().isqrt(), cell.blur);
                cell.rgb
                    .iter()
                    .enumerate()
                    .filter(move |(at, _)| in_band(*at))
                    .map(|(_, &c)| luma(c))
            })
            .collect();
        shades.sort_by(f32::total_cmp);
        let floor = shades.get(shades.len() / 20).copied().unwrap_or_default();
        for index in (0..cells.len()).filter(of_parity) {
            cells[index].background = colour;
            cells[index].spread = grain;
            cells[index].floor = floor;
        }
    }
    evened
}

pub(crate) struct Silhouette {
    pub size: usize,
    pub inside: Vec<bool>,
    pub area: f32,
    pub bounds: [usize; 4],
}

pub(crate) type Bounds = [usize; 4];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Label {
    pub bounds: Bounds,
    pub colour: [f32; 3],
}

fn off_the_way(colour: [f32; 3], from: [f32; 3], to: [f32; 3]) -> f32 {
    let way = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let length = way.iter().map(|v| v * v).sum::<f32>();
    let along = if length > 0. {
        ((0..3).map(|c| (colour[c] - from[c]) * way[c]).sum::<f32>() / length).clamp(0., 1.)
    } else {
        0.
    };
    distance(
        colour,
        [
            from[0] + along * way[0],
            from[1] + along * way[1],
            from[2] + along * way[2],
        ],
    )
}

fn beneath(colour: [f32; 3], background: [f32; 3], overlay: &Overlay) -> f32 {
    let to = [0, 1, 2].map(|c| overlay.alpha * (overlay.colour[c] - background[c]));
    let along = [0, 1, 2].map(|c| colour[c] - background[c]);
    let length = to.iter().map(|v| v * v).sum::<f32>();
    if length < 1. {
        return f32::MAX;
    }
    let share = (along.iter().zip(&to).map(|(a, t)| a * t).sum::<f32>() / length)
        .clamp(0., 2. - overlay.alpha);
    along
        .iter()
        .zip(&to)
        .map(|(a, t)| (a - share * t).powi(2))
        .sum::<f32>()
        .sqrt()
}

const OVERLAID: f32 = 15.;

pub(crate) fn overlays(cells: &[Cell], size: usize) -> Vec<Overlay> {
    if cells.len() != 64 {
        return Vec::new();
    }
    let inset = inset(size, 0.);
    let mut found: Vec<Overlay> = Vec::new();
    for index in 0..64 {
        let (row, column) = (index / 8, index % 8);
        let right = (column < 7).then(|| (index + 1, true));
        let below = (row < 7).then(|| (index + 8, false));
        for (next, across) in [right, below].into_iter().flatten() {
            let (a, b) = (&cells[index], &cells[next]);
            let between = [0, 1, 2].map(|c| a.background[c] - b.background[c]);
            let apart = between.iter().map(|v| v * v).sum::<f32>();
            if apart < 400. {
                continue;
            }
            let mut along = Vec::new();
            for t in inset..size - inset {
                let (ia, ib) = if across {
                    (t * size + size - 1 - inset, t * size + inset)
                } else {
                    ((size - 1 - inset) * size + t, inset * size + t)
                };
                let (pa, pb) = (a.rgb[ia], b.rgb[ib]);
                if distance(pa, a.background) <= DIFFERENT
                    || distance(pb, b.background) <= DIFFERENT
                {
                    along.push(None);
                    continue;
                }
                let differ = [0, 1, 2].map(|c| pa[c] - pb[c]);
                let through = differ.iter().zip(&between).map(|(d, e)| d * e).sum::<f32>() / apart;
                let alpha = 1. - through;
                let unexplained = differ
                    .iter()
                    .zip(&between)
                    .map(|(d, e)| (d - through * e).powi(2))
                    .sum::<f32>()
                    .sqrt();
                if !(0.15..0.95).contains(&alpha) || unexplained > OVERLAID {
                    along.push(None);
                    continue;
                }
                let colour = [0, 1, 2].map(|c| {
                    ((pa[c] - through * a.background[c]) + (pb[c] - through * b.background[c]))
                        / 2.
                        / alpha
                });
                along.push(Some(Overlay { alpha, colour }));
            }
            let even = |a: &Option<Overlay>, b: &Option<Overlay>| {
                a.zip(*b).is_some_and(|(a, b)| {
                    (a.alpha - b.alpha).abs() < 0.05 && distance(a.colour, b.colour) < 20.
                })
            };
            for run in along.chunk_by(even) {
                if run.len() >= BAND {
                    found.extend(run.iter().flatten());
                }
            }
        }
    }
    let near = |a: &Overlay, b: &Overlay| {
        (a.alpha - b.alpha).abs() < 0.1 && distance(a.colour, b.colour) < 40.
    };
    let mut kept = Vec::new();
    while kept.len() < MOST_OVERLAYS {
        let Some(best) = found
            .iter()
            .max_by_key(|a| found.iter().filter(|b| near(a, b)).count())
            .copied()
        else {
            break;
        };
        let agree: Vec<Overlay> = found.iter().filter(|b| near(&best, b)).copied().collect();
        if (agree.len() as f32) < AGREEING * size as f32 {
            break;
        }
        let mut alphas: Vec<f32> = agree.iter().map(|overlay| overlay.alpha).collect();
        alphas.sort_by(f32::total_cmp);
        let colour =
            median_colour(agree.iter().map(|overlay| overlay.colour)).unwrap_or(best.colour);
        kept.push(Overlay {
            alpha: alphas[alphas.len() / 2],
            colour,
        });
        found.retain(|b| !near(&best, b));
    }
    kept
}

const BAND: usize = 3;

const AGREEING: f32 = 0.15;

const MOST_OVERLAYS: usize = 4;

fn differing(size: usize, cell: &Cell, labels: &[Label]) -> Vec<bool> {
    let Cell {
        background, blur, ..
    } = *cell;
    let threshold = DIFFERENT.max(cell.spread * 3. + 10.);
    let inset = inset(size, blur);
    let enclosed = enclosed(size, cell, inset);
    let differs: Vec<bool> = cell
        .rgb
        .iter()
        .enumerate()
        .map(|(index, &colour)| {
            if from_edge(size, index) < inset {
                return false;
            }
            let (x, y) = (index % size, index / size);
            let label = labels.iter().any(|label| {
                let [left, top, right, bottom] = label.bounds;
                (left..right).contains(&x)
                    && (top..bottom).contains(&y)
                    && off_the_way(colour, background, label.colour) < 28.
            });
            let apart = if blur > 0. {
                luma(background) - luma(colour)
            } else {
                distance(colour, background)
            };
            let darker = luma(colour) < cell.floor - DIFFERENT;
            let overlaid = cell.overlays.iter().any(|overlay| {
                beneath(colour, background, overlay) < OVERLAID
                    || cell.overlays.iter().any(|under| {
                        let laid = [0, 1, 2].map(|c| {
                            background[c] + under.alpha * (under.colour[c] - background[c])
                        });
                        under != overlay && beneath(colour, laid, overlay) < OVERLAID
                    })
            });
            !label && !overlaid && (apart > threshold || darker || enclosed[index])
        })
        .collect();
    (0..size * size)
        .map(|index| {
            let (x, y) = (index % size, index / size);
            differs[index]
                && [
                    (x > 0).then(|| index - 1),
                    (x + 1 < size).then(|| index + 1),
                    (y > 0).then(|| index - size),
                    (y + 1 < size).then(|| index + size),
                ]
                .into_iter()
                .flatten()
                .any(|neighbour| differs[neighbour])
        })
        .collect()
}

fn enclosed(size: usize, cell: &Cell, inset: usize) -> Vec<bool> {
    let mut found = vec![false; size * size];
    if cell.crisp.len() != size * size {
        return found;
    }
    let paper: Vec<bool> = cell.crisp.iter().map(|&v| v >= cell.paper).collect();
    let mut open: Vec<bool> = (0..size * size)
        .map(|index| from_edge(size, index) < inset)
        .collect();
    let mut stack: Vec<usize> = (0..size * size).filter(|&index| open[index]).collect();
    while let Some(index) = stack.pop() {
        for next in around(size, index, 1) {
            if paper[next] && !open[next] {
                open[next] = true;
                stack.push(next);
            }
        }
    }
    let shut: Vec<bool> = (0..size * size).map(|i| paper[i] && !open[i]).collect();
    let least = (size * size).div_ceil(200);
    let outline = outline_width(size);
    let mut seen = vec![usize::MAX; size * size];
    for (part, (pixels, _)) in parts(size, &shut).into_iter().enumerate() {
        if pixels.len() < least {
            continue;
        }
        for &index in &pixels {
            seen[index] = part;
        }
        let mut ring = Vec::new();
        for &index in &pixels {
            for near in around(size, index, outline) {
                if seen[near] != part {
                    seen[near] = part;
                    ring.push(near);
                }
            }
        }
        let shade = ring.iter().map(|&i| cell.crisp[i]).sum::<f32>() / ring.len().max(1) as f32;
        if shade > luma(cell.background) - DIFFERENT {
            continue;
        }
        for index in pixels.into_iter().chain(ring) {
            if !paper[index] || shut[index] {
                found[index] = true;
            }
        }
    }
    found
}

fn outline_width(size: usize) -> usize {
    ((size as f32 * 0.04).round() as usize).max(1)
}

fn from_edge(size: usize, index: usize) -> usize {
    let (x, y) = (index % size, index / size);
    x.min(y).min(size - 1 - x).min(size - 1 - y)
}

fn around(size: usize, index: usize, reach: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (index % size, index / size);
    (y.saturating_sub(reach)..(y + reach + 1).min(size)).flat_map(move |ny| {
        (x.saturating_sub(reach)..(x + reach + 1).min(size)).map(move |nx| ny * size + nx)
    })
}

fn parts(size: usize, on: &[bool]) -> Vec<(Vec<usize>, Bounds)> {
    let mut seen = vec![false; size * size];
    let mut parts = Vec::new();
    for start in 0..size * size {
        if !on[start] || seen[start] {
            continue;
        }
        let mut pixels = vec![start];
        seen[start] = true;
        let mut next = 0;
        let mut bounds = [size, size, 0, 0];
        while let Some(&index) = pixels.get(next) {
            next += 1;
            let (x, y) = (index % size, index / size);
            bounds = [
                bounds[0].min(x),
                bounds[1].min(y),
                bounds[2].max(x + 1),
                bounds[3].max(y + 1),
            ];
            let neighbours = [
                (x > 0).then(|| index - 1),
                (x + 1 < size).then(|| index + 1),
                (y > 0).then(|| index - size),
                (y + 1 < size).then(|| index + size),
            ];
            for neighbour in neighbours.into_iter().flatten() {
                if on[neighbour] && !seen[neighbour] {
                    seen[neighbour] = true;
                    pixels.push(neighbour);
                }
            }
        }
        parts.push((pixels, bounds));
    }
    parts
}

fn corner_of(size: usize, [left, top, right, bottom]: Bounds) -> Option<usize> {
    let corner = size as f32 * 0.36;
    let side = |low: usize, high: usize| {
        if high as f32 <= corner {
            Some(0)
        } else if low as f32 >= size as f32 - corner {
            Some(1)
        } else {
            None
        }
    };
    Some(side(top, bottom)? * 2 + side(left, right)?)
}

pub(crate) fn labels(cells: &[Cell], size: usize) -> Vec<Vec<Label>> {
    let marks: Vec<Vec<(usize, Bounds, [f32; 3])>> = cells
        .iter()
        .map(|cell| {
            let on = differing(size, cell, &[]);
            parts(size, &on)
                .into_iter()
                .filter(|(pixels, _)| pixels.len() * 300 >= size * size)
                .filter_map(|(pixels, bounds)| {
                    let corner = corner_of(size, bounds)?;
                    let colour = median_colour(pixels.iter().map(|&index| cell.rgb[index]))?;
                    Some((corner, bounds, colour))
                })
                .collect()
        })
        .collect();
    let edges: [Vec<usize>; 4] = [
        (0..8).collect(),
        (56..64).collect(),
        (0..8).map(|row| row * 8).collect(),
        (0..8).map(|row| row * 8 + 7).collect(),
    ];
    let groups = || {
        edges
            .iter()
            .flat_map(|edge| (0..4).map(move |corner| (edge, corner)))
    };
    let alone = |edge: &Vec<usize>, corner: usize| -> Vec<(Bounds, [f32; 3])> {
        edge.iter()
            .flat_map(|&cell| marks.get(cell).into_iter().flatten())
            .filter(|(at, ..)| *at == corner)
            .map(|(_, bounds, colour)| (*bounds, *colour))
            .collect()
    };
    let known: Vec<[f32; 3]> = groups()
        .map(|(edge, corner)| alone(edge, corner))
        .filter(|found| found.len() >= 3)
        .flat_map(|found| found.into_iter().map(|(_, colour)| colour))
        .collect();
    let mut erase = vec![Vec::new(); cells.len()];
    if known.is_empty() {
        return erase;
    }
    for (edge, corner) in groups() {
        let mut found = alone(edge, corner);
        if found.len() < 3 {
            found = edge
                .iter()
                .filter_map(|&cell| labelled_pixels(cells.get(cell)?, size, corner, &known))
                .collect();
        }
        if found.len() < 3 {
            continue;
        }
        let [left, top, right, bottom] = found.iter().fold([size, size, 0, 0], |all, (b, _)| {
            [
                all[0].min(b[0]),
                all[1].min(b[1]),
                all[2].max(b[2]),
                all[3].max(b[3]),
            ]
        });
        let bounds = [
            left.saturating_sub(1),
            top.saturating_sub(1),
            (right + 1).min(size),
            (bottom + 1).min(size),
        ];
        for &cell in edge {
            let Some(own) = cells.get(cell) else {
                continue;
            };
            let apart = |colour: &[f32; 3]| distance(*colour, own.background);
            let colour = known
                .iter()
                .copied()
                .max_by(|a, b| apart(a).total_cmp(&apart(b)));
            if let (Some(colour), Some(cell)) = (colour, erase.get_mut(cell)) {
                cell.push(Label { bounds, colour });
            }
        }
    }
    erase
}

fn labelled_pixels(
    cell: &Cell,
    size: usize,
    corner: usize,
    known: &[[f32; 3]],
) -> Option<(Bounds, [f32; 3])> {
    let zone = (size as f32 * 0.36) as usize;
    let (xs, ys) = match corner {
        0 => (0..zone, 0..zone),
        1 => (size - zone..size, 0..zone),
        2 => (0..zone, size - zone..size),
        _ => (size - zone..size, size - zone..size),
    };
    let on = differing(size, cell, &[]);
    let mut bounds = [size, size, 0, 0];
    let mut colours = Vec::new();
    for y in ys {
        for x in xs.clone() {
            let index = y * size + x;
            let colour = cell.rgb[index];
            let label = known.iter().any(|&label| distance(colour, label) < 20.);
            if on[index] && label {
                bounds = [
                    bounds[0].min(x),
                    bounds[1].min(y),
                    bounds[2].max(x + 1),
                    bounds[3].max(y + 1),
                ];
                colours.push(colour);
            }
        }
    }
    (colours.len() * 300 >= size * size)
        .then(|| median_colour(colours.into_iter()).map(|colour| (bounds, colour)))
        .flatten()
}

fn trimmed_bounds(size: usize, inside: &[bool]) -> Bounds {
    let mut rows = vec![0usize; size];
    let mut columns = vec![0usize; size];
    for (index, _) in inside.iter().enumerate().filter(|(_, on)| **on) {
        rows[index / size] += 1;
        columns[index % size] += 1;
    }
    let allowed = inside.iter().filter(|on| **on).count() * 15 / 1000;
    let span = |counts: &[usize]| {
        let (mut low, mut high) = (0, counts.len());
        while low < high && counts[low] == 0 {
            low += 1;
        }
        while high > low && counts[high - 1] == 0 {
            high -= 1;
        }
        let mut removed = 0;
        while low + 1 < high && removed + counts[low] <= allowed {
            removed += counts[low];
            low += 1;
        }
        let mut removed = 0;
        while high > low + 1 && removed + counts[high - 1] <= allowed {
            removed += counts[high - 1];
            high -= 1;
        }
        (low, high)
    };
    let ((left, right), (top, bottom)) = (span(&columns), span(&rows));
    [left, top, right, bottom]
}

fn reached_from_edges(size: usize, different: &[bool]) -> Vec<bool> {
    let mut outside = vec![false; size * size];
    let mut stack: Vec<usize> = (0..size * size)
        .filter(|&index| from_edge(size, index) == 0 && !different[index])
        .collect();
    for &index in &stack {
        outside[index] = true;
    }
    while let Some(index) = stack.pop() {
        let (x, y) = (index % size, index / size);
        let mut visit = |next: usize| {
            if !outside[next] && !different[next] {
                outside[next] = true;
                stack.push(next);
            }
        };
        if x > 0 {
            visit(index - 1);
        }
        if x + 1 < size {
            visit(index + 1);
        }
        if y > 0 {
            visit(index - size);
        }
        if y + 1 < size {
            visit(index + size);
        }
    }
    outside
}

pub(crate) fn silhouette(size: usize, cell: &Cell, labels: &[Label]) -> Result<Silhouette, f32> {
    let blur = cell.blur;
    let different = differing(size, cell, labels);
    let inner: Vec<bool> = reached_from_edges(size, &different)
        .iter()
        .map(|out| !out)
        .collect();
    let mut parts = parts(size, &inner);
    if blur > 0. {
        let reach = (blur / 2.).ceil() as usize;
        let mut owner = vec![usize::MAX; size * size];
        for (part, (pixels, _)) in parts.iter().enumerate() {
            for &index in pixels {
                owner[index] = part;
            }
        }
        let mut part = 0;
        parts.retain(|(pixels, _)| {
            let wide = pixels
                .iter()
                .any(|&index| around(size, index, reach).all(|near| owner[near] == part));
            part += 1;
            wide
        });
    }
    let whole = (size * size) as f32;
    let strip = |[left, top, right, bottom]: Bounds| {
        let (thin, near) = (size as f32 * 0.1, size as f32 * 0.15);
        let flat = ((bottom - top) as f32) < thin
            && ((top as f32) < near || (bottom as f32) > size as f32 - near);
        let tall = ((right - left) as f32) < thin
            && ((left as f32) < near || (right as f32) > size as f32 - near);
        flat || tall
    };
    let mark = |pixels: &Vec<usize>, bounds: Bounds| {
        (pixels.len() as f32) < MARK_AREA * whole
            || corner_of(size, bounds).is_some()
            || strip(bounds)
    };
    let largest = parts
        .iter()
        .map(|(pixels, _)| pixels.len())
        .max()
        .unwrap_or(0);
    let kept: Vec<&(Vec<usize>, Bounds)> = parts
        .iter()
        .filter(|(pixels, bounds)| !mark(pixels, *bounds) && pixels.len() * 5 >= largest)
        .collect();
    let area = kept.iter().map(|(pixels, _)| pixels.len()).sum::<usize>() as f32 / whole;
    if area < PIECE_AREA {
        return Err(largest as f32 / whole);
    }
    let mut inside = vec![false; size * size];
    for (pixels, _) in kept {
        for &index in pixels {
            inside[index] = true;
        }
    }
    let bounds = trimmed_bounds(size, &inside);
    Ok(Silhouette {
        size,
        inside,
        area,
        bounds,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shade {
    Outside,
    Ink,
    Light,
}

pub(crate) fn inkiness(silhouette: &Silhouette, cell: &Cell) -> f32 {
    let size = silhouette.size;
    let value = |index: usize| {
        if cell.crisp.is_empty() {
            luma(cell.rgb[index])
        } else {
            cell.crisp[index]
        }
    };
    let mut inside: Vec<f32> = (0..size * size)
        .filter(|&index| silhouette.inside[index])
        .map(value)
        .collect();
    inside.sort_by(f32::total_cmp);
    let Some(&darkest) = inside.get(inside.len() / 20) else {
        return 0.5;
    };
    let square = luma(cell.background);
    let threshold = (darkest + square.max(darkest + 2. * DIFFERENT)) / 2.;
    let kind: Vec<Shade> = (0..size * size)
        .map(|index| match silhouette.inside[index] {
            false => Shade::Outside,
            true if value(index) < threshold => Shade::Ink,
            true => Shade::Light,
        })
        .collect();
    let reach = outline_width(size);
    let (mut ink, mut light) = (0usize, 0usize);
    for index in 0..size * size {
        let own = kind[index];
        if own != Shade::Outside && around(size, index, reach).all(|near| kind[near] == own) {
            if own == Shade::Ink {
                ink += 1;
            } else {
                light += 1;
            }
        }
    }
    if ink + light == 0 {
        return 0.5;
    }
    ink as f32 / (ink + light) as f32
}

pub(crate) struct Features {
    pub shape: Vec<f32>,
    pub brightness: Vec<f32>,
    pub height: f32,
    pub width: f32,
}

pub(crate) fn features(silhouette: &Silhouette, rgb: &[[f32; 3]]) -> Features {
    const SAMPLES: usize = 3;
    let size = silhouette.size;
    let [left, top, right, bottom] = silhouette.bounds;
    let (wide, high) = ((right - left) as f32, (bottom - top) as f32);
    let scale = FEATURE as f32 / wide.max(high);
    let (offset_x, offset_y) = (
        (FEATURE as f32 - wide * scale) / 2.,
        (FEATURE as f32 - high * scale) / 2.,
    );
    let mut shape = vec![0.; FEATURE * FEATURE];
    let mut brightness = vec![0.; FEATURE * FEATURE];
    for gy in 0..FEATURE {
        for gx in 0..FEATURE {
            let (mut covered, mut light) = (0usize, 0f32);
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let fx = gx as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    let fy = gy as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                    let x = left as f32 + (fx - offset_x) / scale;
                    let y = top as f32 + (fy - offset_y) / scale;
                    if x < left as f32 || y < top as f32 || x >= right as f32 || y >= bottom as f32
                    {
                        continue;
                    }
                    let index = (y as usize).min(size - 1) * size + (x as usize).min(size - 1);
                    if silhouette.inside[index] {
                        covered += 1;
                        light += luma(rgb[index]);
                    }
                }
            }
            let at = gy * FEATURE + gx;
            shape[at] = covered as f32 / (SAMPLES * SAMPLES) as f32;
            if covered > 0 {
                brightness[at] = light / covered as f32 / 255.;
            }
        }
    }
    Features {
        shape,
        brightness,
        height: high / size as f32,
        width: wide / size as f32,
    }
}

pub(crate) fn unlike(a: &Features, b: &Features) -> f32 {
    let (mut apart, mut either, mut both, mut shade) = (0., 0., 0., 0.);
    for at in 0..FEATURE * FEATURE {
        let (sa, sb) = (a.shape[at], b.shape[at]);
        apart += (sa - sb).abs();
        either += sa.max(sb);
        let common = sa.min(sb);
        both += common;
        shade += common * (a.brightness[at] - b.brightness[at]).abs();
    }
    let shape = if either > 0. { apart / either } else { 1. };
    let brightness = if both > 0. { shade / both } else { 1. };
    shape + 1.5 * brightness + 1.5 * ((a.height - b.height).abs() + (a.width - b.width).abs())
}

const GLYPH_INK: f32 = 60.;
