use super::*;

pub(crate) fn ones_at_bottom(cells: &[Cell], size: usize) -> Option<bool> {
    let marks: Vec<Vec<(usize, usize, usize)>> = cells
        .iter()
        .map(|cell| {
            let on = differing(size, cell, &[]);
            parts(size, &on)
                .into_iter()
                .filter(|(pixels, _)| pixels.len() * 300 >= size * size)
                .filter_map(|(pixels, bounds)| {
                    let corner = corner_of(size, bounds)?;
                    Some((corner, bounds[2] - bounds[0], holes(size, &pixels, bounds)))
                })
                .collect()
        })
        .collect();
    let mark = |cell: usize, corner: usize| {
        marks
            .get(cell)
            .and_then(|marks| marks.iter().find(|(at, ..)| *at == corner))
            .map(|&(_, wide, holes)| (wide, holes))
    };
    let mut votes = 0i32;
    for corner in 0..4 {
        for column in [0, 7] {
            let ranks: Vec<Option<(usize, usize)>> =
                (0..8).map(|row| mark(row * 8 + column, corner)).collect();
            votes += ranks_vote(&ranks);
        }
        for row in [0, 7] {
            let files: Vec<Option<(usize, usize)>> = (0..8)
                .map(|column| mark(row * 8 + column, corner))
                .collect();
            votes += files_vote(&files);
        }
    }
    (votes != 0).then_some(votes > 0)
}

pub(super) fn ranks_vote(ranks: &[Option<(usize, usize)>]) -> i32 {
    if ranks.iter().flatten().count() < 4 {
        return 0;
    }
    let mut votes = 0;
    let eight = |row: usize| ranks[row].is_some_and(|(_, holes)| holes == 2);
    if eight(0) && !eight(7) {
        votes += 1;
    } else if eight(7) && !eight(0) {
        votes -= 1;
    }
    let mut widths: Vec<(usize, usize)> = ranks
        .iter()
        .enumerate()
        .filter_map(|(row, mark)| mark.map(|(wide, _)| (wide, row)))
        .collect();
    widths.sort_unstable();
    if let [(narrowest, row), (next, _), ..] = widths[..]
        && narrowest + 2 <= next
        && narrowest as f32 <= 0.75 * next as f32
    {
        votes += match row {
            7 => 1,
            0 => -1,
            _ => 0,
        };
    }
    votes
}

pub(super) fn files_vote(files: &[Option<(usize, usize)>]) -> i32 {
    if files.iter().flatten().count() < 4 {
        return 0;
    }
    let holes = |column: usize| files[column].map(|(_, holes)| holes);
    match (holes(0), holes(7)) {
        (Some(1), Some(0)) => 1,
        (Some(0), Some(1)) => -1,
        _ => 0,
    }
}

pub(crate) fn margin_ones_at_bottom(picture: &Picture, grid: &Grid) -> Option<bool> {
    let reach = grid.width.min(grid.height) * 0.6;
    let (right, bottom) = (grid.x + 8. * grid.width, grid.y + 8. * grid.height);
    let row = |row: usize| {
        (
            grid.y + row as f32 * grid.height,
            grid.y + (row + 1) as f32 * grid.height,
        )
    };
    let column = |column: usize| {
        (
            grid.x + column as f32 * grid.width,
            grid.x + (column + 1) as f32 * grid.width,
        )
    };
    let mut votes = 0;
    for (from, to) in [(grid.x - reach, grid.x), (right, right + reach)] {
        let ranks: Vec<Option<(usize, usize)>> = (0..8)
            .map(|at| {
                let (top, bottom) = row(at);
                glyph(picture, [from, top, to, bottom])
            })
            .collect();
        votes += ranks_vote(&ranks);
    }
    for (from, to) in [(grid.y - reach, grid.y), (bottom, bottom + reach)] {
        let files: Vec<Option<(usize, usize)>> = (0..8)
            .map(|at| {
                let (left, right) = column(at);
                glyph(picture, [left, from, right, to])
            })
            .collect();
        votes += files_vote(&files);
    }
    (votes != 0).then_some(votes > 0)
}

pub(super) fn glyph(
    picture: &Picture,
    [left, top, right, bottom]: [f32; 4],
) -> Option<(usize, usize)> {
    let (left, top) = (left.max(0.).ceil() as usize, top.max(0.).ceil() as usize);
    let right = right.min(picture.width as f32).floor() as usize;
    let bottom = bottom.min(picture.height as f32).floor() as usize;
    if right < left + 3 || bottom < top + 5 {
        return None;
    }
    let (width, height) = (right - left, bottom - top);
    let at = |x: usize, y: usize| picture.rgb[(top + y) * picture.width + left + x];
    let background =
        median_colour((0..width * height).map(|index| at(index % width, index / width)))?;
    let side = width.max(height);
    let ink: Vec<bool> = (0..side * side)
        .map(|index| {
            let (x, y) = (index % side, index / side);
            x < width && y < height && distance(at(x, y), background) > GLYPH_INK
        })
        .collect();
    let (pixels, bounds) = parts(side, &ink)
        .into_iter()
        .filter(|(pixels, [left, top, right, bottom])| {
            pixels.len() >= 4
                && *left > 0
                && *top > 0
                && *right < width
                && *bottom < height
                && (bottom - top) as f32 >= 0.15 * height as f32
        })
        .max_by_key(|(pixels, _)| pixels.len())?;
    Some((bounds[2] - bounds[0], holes(side, &pixels, bounds)))
}

pub(super) fn holes(size: usize, pixels: &[usize], [left, top, right, bottom]: Bounds) -> usize {
    let side = (right - left).max(bottom - top) + 2;
    let mut open = vec![true; side * side];
    for &index in pixels {
        let (x, y) = (index % size - left + 1, index / size - top + 1);
        open[y * side + x] = false;
    }
    parts(side, &open)
        .iter()
        .filter(|(part, _)| !part.contains(&0))
        .count()
}
