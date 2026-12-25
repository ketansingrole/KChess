use crate::squares::{Cell, Features, Silhouette};

const ALIKE: f32 = 0.1;
const ONE_KIND: f32 = 0.12;
const OTHER_SIDE: f32 = 0.6;
const CLEAR: f32 = 0.3;
const KINGS: f32 = 2.;
const PAWNS: f32 = 1.;
const MORE: f32 = 1.;
const QUEENS: f32 = 0.5;
const PAWN_HOME: f32 = 1.;
const CROWN: f32 = 0.3;
const KNIGHTS: f32 = 0.15;
const LOPSIDED: (f32, f32) = (0.06, 0.12);
const SIDES_APART: f32 = 0.12;

pub(crate) struct Seen<'a> {
    pub cell: &'a Cell,
    pub shape: &'a Silhouette,
    pub features: &'a Features,
    pub best: [f32; 12],
    pub home: bool,
}

struct Sprite {
    members: Vec<usize>,
    cost: [f32; 12],
    tone: f32,
    points: Option<f32>,
    lopsided: Option<f32>,
}

pub(crate) fn together(seen: &mut [Seen], printed: bool) {
    let n = seen.len();
    if n == 0 {
        return;
    }
    let bits: Vec<Outline> = seen.iter().map(|seen| Outline::of(seen.shape)).collect();
    let outline: Vec<Vec<f32>> = (0..n)
        .map(|i| (0..n).map(|j| outline_apart(&bits[i], &bits[j])).collect())
        .collect();
    let mut drawn = vec![vec![0f32; n]; n];
    for i in 0..n {
        for j in i..n {
            let apart = drawn_apart((seen[i].cell, seen[i].shape), (seen[j].cell, seen[j].shape));
            drawn[i][j] = apart.max(outline[i][j] * ALIKE / ONE_KIND);
            drawn[j][i] = apart.max(outline[j][i] * ALIKE / ONE_KIND);
        }
    }
    let mut sprites: Vec<Sprite> = cluster(&drawn, ALIKE)
        .into_iter()
        .map(|members| {
            let mut cost = [0f32; 12];
            for (slot, value) in cost.iter_mut().enumerate() {
                *value = if members.iter().all(|&i| seen[i].best[slot] < f32::MAX) {
                    members.iter().map(|&i| seen[i].best[slot]).sum::<f32>() / members.len() as f32
                } else {
                    f32::MAX
                };
            }
            let tone =
                members.iter().map(|&i| tone(seen[i].features)).sum::<f32>() / members.len() as f32;
            if members.iter().any(|&i| seen[i].home) {
                for slot in [0, 6] {
                    if cost[slot] < f32::MAX {
                        cost[slot] += PAWN_HOME;
                    }
                }
            }
            let points = (!printed).then(|| mean_points_across_top(seen, &members));
            let lopsided = (!printed).then(|| {
                members
                    .iter()
                    .map(|&i| lopsided(seen[i].shape))
                    .sum::<f32>()
                    / members.len() as f32
            });
            Sprite {
                members,
                cost,
                tone,
                points,
                lopsided,
            }
        })
        .collect();
    if let Some(white) = sides(&sprites) {
        for (sprite, white) in sprites.iter_mut().zip(white) {
            let nearest = |side: std::ops::Range<usize>| {
                sprite.cost[side].iter().copied().fold(f32::MAX, f32::min)
            };
            let leaning = nearest(6..12) - nearest(0..6);
            if (if white { -leaning } else { leaning }) > CLEAR {
                continue;
            }
            let other = if white { 6..12 } else { 0..6 };
            for slot in other {
                if sprite.cost[slot] < f32::MAX {
                    sprite.cost[slot] += OTHER_SIDE;
                }
            }
        }
    }
    let mean_outlines: Vec<Vec<f32>> = sprites
        .iter()
        .map(|a| {
            sprites
                .iter()
                .map(|b| {
                    let mut sum = 0.;
                    for &i in &a.members {
                        for &j in &b.members {
                            sum += outline[i][j];
                        }
                    }
                    sum / (a.members.len() * b.members.len()) as f32
                })
                .collect()
        })
        .collect();
    let chosen = assign(&sprites, &mean_outlines);
    for (sprite, piece) in sprites.iter().zip(chosen) {
        let mut cost = sprite.cost;
        let nearest = cost.iter().copied().fold(f32::MAX, f32::min);
        if cost[piece] > nearest {
            cost[piece] = nearest - 1e-4;
        }
        for &i in &sprite.members {
            seen[i].best = cost;
        }
    }
}

fn mean_points_across_top(seen: &[Seen<'_>], members: &[usize]) -> f32 {
    members
        .iter()
        .map(|&i| points_across_top(seen[i].shape))
        .sum::<f32>()
        / members.len() as f32
}

fn points_across_top(shape: &Silhouette) -> f32 {
    let size = shape.size;
    let [_, top, _, bottom] = shape.bounds;
    let height = (bottom - top) as f32;
    [0.04f32, 0.08]
        .iter()
        .map(|part| {
            let row = &shape.inside[(top + (height * part) as usize) * size..][..size];
            (0..size)
                .filter(|&x| row[x] && (x == 0 || !row[x - 1]))
                .count() as f32
        })
        .sum()
}

fn lopsided(shape: &Silhouette) -> f32 {
    let size = shape.size;
    let [left, top, right, bottom] = shape.bounds;
    let mut nearest = 1f32;
    for shift in [0, -1, 1] {
        let (mut both, mut either) = (0usize, 0usize);
        for y in top..bottom {
            let row = &shape.inside[y * size..][..size];
            for x in left..right {
                let mirror = (left + right - 1 - x).checked_add_signed(shift);
                let (a, b) = (row[x], mirror.is_some_and(|m| m < size && row[m]));
                both += usize::from(a && b);
                either += usize::from(a || b);
            }
        }
        if either > 0 {
            nearest = nearest.min(1. - both as f32 / either as f32);
        }
    }
    nearest
}

fn tone(features: &Features) -> f32 {
    let covered: f32 = features.shape.iter().sum();
    let light: f32 = features
        .shape
        .iter()
        .zip(&features.brightness)
        .map(|(s, b)| s * b)
        .sum();
    light / covered.max(1e-6)
}

fn cluster(apart: &[Vec<f32>], within: f32) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = (0..apart.len()).map(|i| vec![i]).collect();
    loop {
        let mut join: Option<(usize, usize, f32)> = None;
        for a in 0..groups.len() {
            for b in a + 1..groups.len() {
                let furthest = groups[a]
                    .iter()
                    .flat_map(|&i| groups[b].iter().map(move |&j| apart[i][j]))
                    .fold(0f32, f32::max);
                if furthest < within && join.is_none_or(|(_, _, best)| furthest < best) {
                    join = Some((a, b, furthest));
                }
            }
        }
        let Some((a, b, _)) = join else {
            return groups;
        };
        let moved = groups.remove(b);
        groups[a].extend(moved);
    }
}

fn sides(sprites: &[Sprite]) -> Option<Vec<bool>> {
    if sprites.len() < 2 {
        return None;
    }
    let mut order: Vec<usize> = (0..sprites.len()).collect();
    order.sort_by(|&a, &b| sprites[a].tone.total_cmp(&sprites[b].tone));
    let weight = |k: usize| sprites[k].members.len() as f32;
    let mut best: Option<(usize, f32, f32)> = None;
    for split in 1..order.len() {
        let (dark, light) = order.split_at(split);
        let total = |side: &[usize]| side.iter().map(|&k| weight(k)).sum::<f32>();
        let mean = |side: &[usize]| {
            side.iter()
                .map(|&k| weight(k) * sprites[k].tone)
                .sum::<f32>()
                / total(side)
        };
        let gap = mean(light) - mean(dark);
        let between = total(dark) * total(light) * gap * gap;
        if best.is_none_or(|(_, score, _)| between > score) {
            best = Some((split, between, gap));
        }
    }
    let (split, _, gap) = best?;
    let nearest_sprites_gap = sprites[order[split]].tone - sprites[order[split - 1]].tone;
    if gap < SIDES_APART * 2. || nearest_sprites_gap < SIDES_APART {
        return None;
    }
    let mut white = vec![false; sprites.len()];
    for &k in &order[split..] {
        white[k] = true;
    }
    Some(white)
}

fn assign(sprites: &[Sprite], outlines: &[Vec<f32>]) -> Vec<usize> {
    let mut chosen: Vec<usize> = sprites
        .iter()
        .map(|sprite| {
            (0..12)
                .min_by(|&a, &b| sprite.cost[a].total_cmp(&sprite.cost[b]))
                .unwrap_or(0)
        })
        .collect();
    let mut cost = total_cost(sprites, &chosen);
    loop {
        let improved = improve_singly(sprites, &mut chosen, &mut cost)
            || improve_by_kind(sprites, outlines, &mut chosen, &mut cost)
            || improve_in_pairs(sprites, &mut chosen, &mut cost);
        if !improved {
            return chosen;
        }
    }
}

fn total_cost(sprites: &[Sprite], chosen: &[usize]) -> f32 {
    let mut sum = 0.;
    let mut kings = [0usize; 2];
    let mut counts = [[0usize; 6]; 2];
    for (k, sprite) in sprites.iter().enumerate() {
        let piece = chosen[k];
        let members = sprite.members.len();
        sum += sprite.cost[piece].min(1e6) * members as f32;
        if let Some(lopsided) = sprite.lopsided {
            let (even, uneven) = LOPSIDED;
            let off = if piece % 6 == 1 {
                (uneven - lopsided) / (uneven - even)
            } else {
                (lopsided - uneven) / (uneven - even)
            };
            sum += KNIGHTS * off.clamp(0., 1.) * members as f32;
        }
        if piece % 6 == 5 {
            kings[piece / 6] += members;
        }
        counts[piece / 6][piece % 6] += members;
    }
    for (k, king) in sprites.iter().enumerate() {
        for (q, queen) in sprites.iter().enumerate() {
            if chosen[k] % 6 == 5
                && chosen[q] == chosen[k] - 1
                && let (Some(king), Some(queen)) = (king.points, queen.points)
                && king > queen + 0.5
            {
                sum += CROWN;
            }
        }
    }
    for side in 0..2 {
        sum += KINGS * kings[side].abs_diff(1) as f32;
        let [pawns, knights, bishops, rooks, queens, _] = counts[side];
        sum += PAWNS * pawns.saturating_sub(8) as f32;
        sum += MORE
            * (knights.saturating_sub(2) + bishops.saturating_sub(2) + rooks.saturating_sub(2))
                as f32;
        sum += QUEENS * queens.saturating_sub(1) as f32;
    }
    sum
}

fn allowed(sprites: &[Sprite], k: usize, piece: usize) -> bool {
    sprites[k].cost[piece] < f32::MAX
}

fn improve_singly(sprites: &[Sprite], chosen: &mut [usize], cost: &mut f32) -> bool {
    let mut improved = false;
    for k in 0..sprites.len() {
        for piece in 0..12 {
            if !allowed(sprites, k, piece) || piece == chosen[k] {
                continue;
            }
            let was = chosen[k];
            chosen[k] = piece;
            let now = total_cost(sprites, chosen);
            if now < *cost - 1e-4 {
                *cost = now;
                improved = true;
            } else {
                chosen[k] = was;
            }
        }
    }
    improved
}

fn improve_by_kind(
    sprites: &[Sprite],
    outlines: &[Vec<f32>],
    chosen: &mut Vec<usize>,
    cost: &mut f32,
) -> bool {
    let n = sprites.len();
    let mut improved = false;
    for near in outlines {
        let kind: Vec<usize> = (0..n).filter(|&l| near[l] < ONE_KIND).collect();
        for role in 0..6 {
            let was = chosen.clone();
            let mut fits = true;
            for &l in &kind {
                let piece = chosen[l] / 6 * 6 + role;
                fits &= allowed(sprites, l, piece);
                chosen[l] = piece;
            }
            let now = total_cost(sprites, chosen);
            if fits && now < *cost - 1e-4 {
                *cost = now;
                improved = true;
            } else {
                *chosen = was;
            }
        }
    }
    improved
}

fn improve_in_pairs(sprites: &[Sprite], chosen: &mut [usize], cost: &mut f32) -> bool {
    let n = sprites.len();
    let mut improved = false;
    for k in 0..n {
        for l in k + 1..n {
            for pk in 0..12 {
                for pl in 0..12 {
                    if !allowed(sprites, k, pk) || !allowed(sprites, l, pl) {
                        continue;
                    }
                    let (wk, wl) = (chosen[k], chosen[l]);
                    chosen[k] = pk;
                    chosen[l] = pl;
                    let now = total_cost(sprites, chosen);
                    if now < *cost - 1e-4 {
                        *cost = now;
                        improved = true;
                    } else {
                        chosen[k] = wk;
                        chosen[l] = wl;
                    }
                }
            }
        }
    }
    improved
}

fn drawn_apart(a: (&Cell, &Silhouette), b: (&Cell, &Silhouette)) -> f32 {
    let ((a, sa), (b, sb)) = (a, b);
    let size = sa.size;
    let between = [
        a.background[0] - b.background[0],
        a.background[1] - b.background[1],
        a.background[2] - b.background[2],
    ];
    let across = between.iter().map(|c| c * c).sum::<f32>();
    let mut nearest = f32::MAX;
    for (dx, dy) in SHIFTS {
        let (mut left, mut shown) = (0f32, 0f32);
        for y in 0..size {
            for x in 0..size {
                let Some(j) = shifted(size, x, y, dx, dy) else {
                    continue;
                };
                let i = y * size + x;
                if !sa.inside[i] && !sb.inside[j] {
                    continue;
                }
                let (pa, pb) = (a.rgb[i], b.rgb[j]);
                shown += crate::picture::distance(pa, a.background)
                    .max(crate::picture::distance(pb, b.background));
                let differ = [pa[0] - pb[0], pa[1] - pb[1], pa[2] - pb[2]];
                let through = if across > 1. {
                    (differ.iter().zip(&between).map(|(d, e)| d * e).sum::<f32>() / across)
                        .clamp(0., 1.)
                } else {
                    0.
                };
                left += differ
                    .iter()
                    .zip(&between)
                    .map(|(d, e)| (d - through * e).powi(2))
                    .sum::<f32>()
                    .sqrt();
            }
        }
        if shown > 0. {
            nearest = nearest.min(left / shown);
        }
    }
    nearest.min(1.)
}

struct Outline {
    rows: Vec<u128>,
}

impl Outline {
    fn of(shape: &Silhouette) -> Outline {
        assert!(shape.size < 128, "a row of {} pixels", shape.size);
        let rows = shape
            .inside
            .chunks(shape.size.max(1))
            .map(|row| {
                row.iter()
                    .enumerate()
                    .fold(0u128, |bits, (x, &on)| bits | (u128::from(on) << x))
            })
            .collect();
        Outline { rows }
    }
}

fn outline_apart(a: &Outline, b: &Outline) -> f32 {
    let size = a.rows.len();
    let square = (1u128 << size) - 1;
    let mut nearest = 1f32;
    for (dx, dy) in SHIFTS {
        let (mut both, mut either) = (0u32, 0u32);
        for (y, &row) in a.rows.iter().enumerate() {
            let under = y
                .checked_add_signed(dy)
                .and_then(|y| b.rows.get(y))
                .map_or(0, |&row| match dx {
                    1 => row >> 1,
                    -1 => (row << 1) & square,
                    _ => row,
                });
            both += (row & under).count_ones();
            either += (row | under).count_ones();
        }
        if either > 0 {
            nearest = nearest.min(1. - both as f32 / either as f32);
        }
    }
    nearest
}

const SHIFTS: [(isize, isize); 5] = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)];

fn shifted(size: usize, x: usize, y: usize, dx: isize, dy: isize) -> Option<usize> {
    let (x, y) = (x.checked_add_signed(dx)?, y.checked_add_signed(dy)?);
    (x < size && y < size).then_some(y * size + x)
}
