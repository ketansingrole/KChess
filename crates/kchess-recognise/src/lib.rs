#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

use kchess_hack as _;

mod grid;
mod page;
mod picture;
mod position;
mod sprites;
mod squares;
mod texture;

use std::sync::{Arc, Mutex};

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;
use shakmaty::{Board, Color, Piece, Square};

pub use crate::page::{Area, find_boards};
use crate::picture::Picture;
use crate::squares::{Cell, Features};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unreadable,
    NoBoard,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Refusal::Unreadable => "That picture could not be read",
            Refusal::NoBoard => "No board found in the picture",
        })
    }
}

impl std::error::Error for Refusal {}

pub struct PieceSet {
    pub name: String,
    pub pieces: Vec<(Piece, Vec<u8>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recognised {
    pub board: Board,
    pub turn: Color,
    pub fen: String,
    pub white_at_bottom: bool,
    pub doubtful: Vec<Square>,
}

struct Art {
    piece: Piece,
    rgba: Vec<[f32; 4]>,
}

struct Reference {
    piece: Piece,
    features: Features,
}

const KEPT_SIZES: usize = 3;
const LARGEST_CELL: f32 = 72.;
const SMALLEST_CELL: f32 = 24.;
const BLACK_INK: f32 = 0.8;

pub struct Recogniser {
    sets: Vec<PieceSet>,
    drawn: Mutex<Vec<(usize, Arc<Vec<Art>>)>>,
}

impl Recogniser {
    pub fn new(sets: Vec<PieceSet>) -> Recogniser {
        Recogniser {
            sets,
            drawn: Mutex::new(Vec::new()),
        }
    }

    pub fn set_names(&self) -> impl Iterator<Item = &str> {
        self.sets.iter().map(|set| set.name.as_str())
    }

    pub fn read(&self, bytes: &[u8]) -> Result<Recognised, Refusal> {
        let picture = Picture::decode(bytes).ok_or(Refusal::Unreadable)?;
        self.read_picture(&picture)
    }

    pub fn read_image(&self, image: &image::DynamicImage) -> Result<Recognised, Refusal> {
        self.read_picture(&Picture::of(image))
    }

    fn read_picture(&self, original: &Picture) -> Result<Recognised, Refusal> {
        let Located {
            averaged,
            period,
            mut grid,
            colours,
        } = locate(original).ok_or(Refusal::NoBoard)?;
        let picture = averaged.as_ref().unwrap_or(original);
        grid.gap = grid::gap(picture, &grid, colours);
        let size = cell_size(&grid);
        let blur = period.map_or(0., |period| {
            period * size as f32 / ((grid.width + grid.height) / 2.)
        });
        let mut cells = squares::cells(picture, &grid, size, blur);
        let colours = if blur > 0. {
            squares::even_out(&mut cells, colours)
        } else {
            colours
        };
        let paper = (picture::luma(colours[0]) + picture::luma(colours[1])) / 2.;
        if blur > 0. {
            for (cell, drawn) in cells
                .iter_mut()
                .zip(squares::cells(original, &grid, size, 0.))
            {
                cell.crisp = drawn
                    .rgb
                    .iter()
                    .map(|&colour| picture::luma(colour))
                    .collect();
                cell.paper = paper;
            }
        }
        if blur == 0. {
            let overlays = squares::overlays(&cells, size);
            for cell in &mut cells {
                cell.overlays.clone_from(&overlays);
            }
        }
        let reads = self.read_squares(&cells, size, colours, blur, paper);
        let numbered = squares::ones_at_bottom(&cells, size)
            .or_else(|| squares::margin_ones_at_bottom(picture, &grid));
        Ok(position::assemble(&reads, blur > 0., numbered))
    }

    fn art(&self, size: usize) -> Arc<Vec<Art>> {
        if let Ok(drawn) = self.drawn.lock()
            && let Some((_, art)) = drawn.iter().find(|(at, _)| *at == size)
        {
            return art.clone();
        }
        let art: Arc<Vec<Art>> = Arc::new(
            self.sets
                .iter()
                .flat_map(|set| {
                    set.pieces.iter().filter_map(move |(piece, svg)| {
                        draw(svg, size).map(|rgba| Art {
                            piece: *piece,
                            rgba,
                        })
                    })
                })
                .collect(),
        );
        if let Ok(mut drawn) = self.drawn.lock() {
            drawn.retain(|(at, _)| *at != size);
            drawn.push((size, art.clone()));
            if drawn.len() > KEPT_SIZES {
                drawn.remove(0);
            }
        }
        art
    }

    fn references(&self, art: &[Art], size: usize, square: &Cell) -> Vec<Reference> {
        let Cell {
            background,
            spread,
            blur,
            paper,
            floor,
            ..
        } = *square;
        art.iter()
            .filter_map(|art| {
                let mut rgb: Vec<[f32; 3]> = art
                    .rgba
                    .iter()
                    .map(|&[r, g, b, a]| {
                        let under = 1. - a / 255.;
                        [
                            r + under * background[0],
                            g + under * background[1],
                            b + under * background[2],
                        ]
                    })
                    .collect();
                let mut crisp = Vec::new();
                if blur > 0. {
                    crisp = rgb.iter().map(|&c| picture::luma(c)).collect();
                    let drawn = picture::Picture {
                        width: size,
                        height: size,
                        rgb,
                    };
                    rgb = texture::smooth(&drawn, blur).rgb;
                }
                let cell = Cell {
                    rgb,
                    background,
                    spread,
                    blur,
                    crisp,
                    paper,
                    floor,
                    overlays: Vec::new(),
                };
                let shape = squares::silhouette(size, &cell, &[]).ok()?;
                Some(Reference {
                    piece: art.piece,
                    features: squares::features(&shape, &cell.rgb),
                })
            })
            .collect()
    }

    fn read_squares(
        &self,
        cells: &[Cell],
        size: usize,
        colours: [[f32; 3]; 2],
        blur: f32,
        paper: f32,
    ) -> Vec<position::Read> {
        let art = self.art(size);
        let mut palette: Vec<([f32; 3], f32, Vec<Reference>)> = colours
            .iter()
            .map(|&colour| {
                (
                    colour,
                    0.,
                    self.references(&art, size, &plain(colour, blur, paper)),
                )
            })
            .collect();
        let labels = squares::labels(cells, size);
        let mut reads = Vec::with_capacity(cells.len());
        let mut found = Vec::new();
        for cell in cells {
            let shape = match squares::silhouette(size, cell, &labels[reads.len()]) {
                Ok(shape) => shape,
                Err(mark) => {
                    reads.push(position::Read::Empty {
                        doubtful: mark >= squares::PIECE_AREA * 0.6,
                    });
                    continue;
                }
            };
            let features = squares::features(&shape, &cell.rgb);
            let nearest = palette
                .iter()
                .enumerate()
                .filter(|(_, (_, spread, _))| (spread - cell.spread).abs() <= 1.5)
                .map(|(index, (colour, ..))| (index, picture::distance(*colour, cell.background)))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let index = match nearest {
                Some((index, apart)) if apart <= 24. => index,
                _ => {
                    let references = self.references(&art, size, cell);
                    palette.push((cell.background, cell.spread, references));
                    palette.len() - 1
                }
            };
            let mut best = [f32::MAX; 12];
            for reference in &palette[index].2 {
                let slot = piece_index(reference.piece);
                best[slot] = best[slot].min(squares::unlike(&features, &reference.features));
            }
            if blur > 0. {
                let ink = squares::inkiness(&shape, cell);
                for apart in &mut best[6..] {
                    if *apart < f32::MAX {
                        *apart += ((BLACK_INK - ink) / 0.3).clamp(0., 1.);
                    }
                }
            }
            found.push((reads.len(), shape, features, best, cell));
            reads.push(position::Read::Empty { doubtful: true });
        }
        let mut seen: Vec<sprites::Seen> = found
            .iter()
            .map(|(index, shape, features, best, cell)| sprites::Seen {
                features,
                cell,
                shape,
                best: *best,
                home: matches!(index / 8, 0 | 7),
            })
            .collect();
        sprites::together(&mut seen, blur > 0.);
        for ((index, shape, ..), seen) in found.iter().zip(&seen) {
            let mut ranked: Vec<(Piece, f32)> = seen
                .best
                .iter()
                .enumerate()
                .filter(|(_, apart)| **apart < f32::MAX)
                .map(|(slot, apart)| (piece_of(slot), *apart))
                .collect();
            ranked.sort_by(|a, b| a.1.total_cmp(&b.1));
            if ranked.is_empty() {
                continue;
            }
            let doubtful =
                shape.area < squares::PIECE_AREA * 1.5 || position::doubtful_ranking(&ranked);
            reads[*index] = position::Read::Piece { ranked, doubtful };
        }
        reads
    }
}

fn plain(colour: [f32; 3], blur: f32, paper: f32) -> Cell {
    Cell {
        rgb: Vec::new(),
        background: colour,
        spread: 0.,
        blur,
        crisp: Vec::new(),
        paper,
        floor: 0.,
        overlays: Vec::new(),
    }
}

struct Located {
    averaged: Option<Picture>,
    period: Option<f32>,
    grid: grid::Grid,
    colours: [[f32; 3]; 2],
}

fn locate(original: &Picture) -> Option<Located> {
    if original.width < 8 * grid::MIN_SQUARE as usize
        || original.height < 8 * grid::MIN_SQUARE as usize
    {
        return None;
    }
    let period = texture::period(&original.luma(), original.width, original.height);
    let averaged = period.map(|period| texture::smooth(original, period));
    let picture = averaged.as_ref().unwrap_or(original);
    let skip = 1 + period.map_or(0, |period| (period / 2.) as usize);
    let flats = grid::flats_both_ways(picture);
    let first = |skip| -> Vec<grid::Grid> {
        grid::candidates(picture, &flats, skip, grid::CUT)
            .into_iter()
            .take(6)
            .collect()
    };
    let mut grids = first(skip);
    if period.is_none() {
        let wider = first(skip + 2);
        let best = |grids: &[grid::Grid]| grids.first().map_or(0., |grid| grid.score);
        if best(&wider) > 1.5 * best(&grids) {
            grids = wider;
        } else {
            grids.extend(wider);
        }
    }
    let (grid, colours) = grids.into_iter().find_map(|grid| {
        let probe = cell_size(&grid);
        let cells = squares::cells(picture, &grid, probe, 0.);
        squares::checkered(&cells).map(|colours| (grid, colours))
    })?;
    Some(Located {
        averaged,
        period,
        grid,
        colours,
    })
}

fn cell_size(grid: &grid::Grid) -> usize {
    ((grid.width + grid.height) / 2.)
        .clamp(SMALLEST_CELL, LARGEST_CELL)
        .round() as usize
}

fn draw(svg: &[u8], size: usize) -> Option<Vec<[f32; 4]>> {
    let tree =
        usvg::Tree::from_data(svg, &usvg::Options::default(), &usvg::Resolvers::default()).ok()?;
    let mut pixmap = Pixmap::new(size as u32, size as u32)?;
    let drawn = tree.size();
    resvg::render(
        &tree,
        Transform::from_scale(size as f32 / drawn.width(), size as f32 / drawn.height()),
        &mut pixmap.as_mut(),
    );
    Some(
        pixmap
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                [
                    f32::from(p[0]),
                    f32::from(p[1]),
                    f32::from(p[2]),
                    f32::from(p[3]),
                ]
            })
            .collect(),
    )
}

pub(crate) fn piece_of(index: usize) -> Piece {
    Piece {
        color: if index < 6 {
            Color::White
        } else {
            Color::Black
        },
        role: shakmaty::Role::ALL[index % 6],
    }
}

pub(crate) fn piece_index(piece: Piece) -> usize {
    let role = shakmaty::Role::ALL
        .iter()
        .position(|role| *role == piece.role)
        .unwrap_or(0);
    role + if piece.color == Color::White { 0 } else { 6 }
}

#[cfg(test)]
mod tests;
