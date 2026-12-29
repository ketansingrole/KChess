mod animation;

use kchess_ui::text;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};

use image::{Frame, ImageEncoder as _, RgbaImage};
use resvg::tiny_skia::{Color as Paint, IntSize, Pixmap, PixmapPaint, Rect, Transform};
use resvg::usvg;
use resvg::usvg::fontdb;
use shakmaty::{Board, ByColor, ByRole, Color, Piece, Position as _, Role, Square};

use crate::board::{LICHESS_POCKET_ORDER, looks};
use animation::Animation;

const NAME_BAR: u32 = 28;
const MAX_GIF_FRAMES: usize = 600;
const POCKET_PIECE: u32 = NAME_BAR - 4;
const MAX_POCKET_COUNT: u8 = 30;

struct Shown {
    board: Board,
    last: Option<String>,
    pockets: Option<ByColor<ByRole<u8>>>,
}

#[derive(Clone)]
#[doc(hidden)]
pub struct ImageOptions {
    pub setup: kchess_domain::variant::Setup,
    pub moves: Vec<String>,
    pub orientation: Color,
    pub board: looks::BoardLook,
    pub pieces: looks::Pieces,
    pub white: String,
    pub black: String,
    pub size: u32,
}

const SANS_SERIF_FAMILIES: [fontdb::Family<'static>; 5] = [
    fontdb::Family::Name("Arial"),
    fontdb::Family::Name("Helvetica"),
    fontdb::Family::Name("DejaVu Sans"),
    fontdb::Family::Name("Liberation Sans"),
    fontdb::Family::Name("Noto Sans"),
];
const SERIF_FAMILIES: [fontdb::Family<'static>; 4] = [
    fontdb::Family::Name("Times New Roman"),
    fontdb::Family::Name("DejaVu Serif"),
    fontdb::Family::Name("Liberation Serif"),
    fontdb::Family::Name("Noto Serif"),
];

static SYSTEM_FONTS: LazyLock<usvg::FontdbResolver> = LazyLock::new(|| {
    usvg::FontdbResolver::new(|| {
        let mut fonts = fontdb::Database::new();
        fonts.load_system_fonts();
        name_generic_families(&mut fonts);
        fonts
    })
});

fn name_generic_families(fonts: &mut fontdb::Database) {
    let present = |wanted: &[fontdb::Family]| {
        wanted
            .iter()
            .map(|family| fonts.family_name(family))
            .find(|name| {
                fonts
                    .faces()
                    .any(|face| face.families.iter().any(|(family, _)| family == name))
            })
            .map(ToString::to_string)
    };
    let any = fonts
        .faces()
        .find_map(|face| face.families.first())
        .map(|(family, _)| family.clone());
    let Some(sans_serif) = present(&SANS_SERIF_FAMILIES).or(any) else {
        return;
    };
    let serif = present(&SERIF_FAMILIES).unwrap_or_else(|| sans_serif.clone());
    fonts.set_sans_serif_family(sans_serif);
    fonts.set_serif_family(serif);
}

pub(crate) fn escape(text: &str) -> String {
    let mut safe = String::new();
    for c in text.chars().filter(|c| !c.is_control()) {
        match c {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            c => safe.push(c),
        }
    }
    safe
}

fn short(text: &str) -> String {
    escape(&text.chars().take(48).collect::<String>())
}

pub(crate) fn svg_tree(svg: &[u8]) -> Result<usvg::Tree, String> {
    let resolvers = usvg::Resolvers {
        font: &*SYSTEM_FONTS,
        ..usvg::Resolvers::default()
    };
    usvg::Tree::from_data(svg, &usvg::Options::default(), &resolvers)
        .map_err(|cause| cause.to_string())
}

fn rasterize(svg: &[u8], width: u32, height: u32) -> Result<Pixmap, String> {
    let tree = svg_tree(svg)?;
    let mut pixmap =
        Pixmap::new(width, height).ok_or(text::board::THE_IMAGE_COULD_NOT_BE_MADE.as_str())?;
    let scale = tree.size();
    resvg::render(
        &tree,
        Transform::from_scale(width as f32 / scale.width(), height as f32 / scale.height()),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

struct Painter {
    base: Pixmap,
    pieces: HashMap<Piece, Pixmap>,
    pocket_pieces: HashMap<Piece, Pixmap>,
    counts: HashMap<u8, Pixmap>,
    square: u32,
    flipped: bool,
}

fn count_image(count: u8) -> Result<Pixmap, String> {
    let font = NAME_BAR / 2;
    let width = font * 3 / 2;
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{NAME_BAR}'>\
         <text x='0' y='{}' font-family='Helvetica, Arial, sans-serif' font-weight='600' \
         font-size='{font}' fill='#e8e6e3'>{count}</text></svg>",
        NAME_BAR / 2 + font * 7 / 20,
    );
    rasterize(svg.as_bytes(), width, NAME_BAR)
}

fn board_pixmap(surface: &looks::Surface, size: u32) -> Result<Pixmap, String> {
    let made = || text::board::THE_IMAGE_COULD_NOT_BE_MADE.to_string();
    let image = match surface {
        looks::Surface::Colors { light, dark } => {
            let mut board = Pixmap::new(size, size).ok_or_else(made)?;
            let paint = |color: u32| paint_of(kchess_ui::theme::data_color(color));
            board.fill(paint(*light));
            fill_dark_squares(&mut board, paint(*dark)).ok_or_else(made)?;
            return Ok(board);
        }
        looks::Surface::Image(_) | looks::Surface::Own { .. } => surface
            .image_path()
            .and_then(|path| crate::assets::shared(&path)),
    }
    .ok_or(text::board::NO_BOARD_IMAGE_IS_AVAILABLE.as_str())?;
    let board = image::load_from_memory(&image)
        .map_err(|_| text::board::AN_IMAGE_FOR_THE_EXPORT_COULD.as_str())?
        .resize_exact(size, size, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let mut board = Pixmap::from_vec(
        board.into_raw(),
        IntSize::from_wh(size, size).ok_or_else(made)?,
    )
    .ok_or_else(made)?;
    if matches!(surface, looks::Surface::Own { squares: true, .. }) {
        let shade = paint_of(kchess_ui::theme::chess::square_shade());
        fill_dark_squares(&mut board, shade).ok_or_else(made)?;
    }
    Ok(board)
}

fn fill_dark_squares(board: &mut Pixmap, color: Paint) -> Option<()> {
    let square = (board.width() / 8) as f32;
    let mut fill = resvg::tiny_skia::Paint::default();
    fill.set_color(color);
    for (column, row, _) in looks::dark_squares(gpui_kit::Corners::default()) {
        let rect = Rect::from_xywh(column as f32 * square, row as f32 * square, square, square)?;
        board.fill_rect(rect, &fill, Transform::identity(), None);
    }
    Some(())
}

fn piece_pixmap(art: &[u8], side: u32) -> Result<Pixmap, String> {
    if image::guess_format(art).is_err() {
        return rasterize(art, side, side);
    }
    let made = || text::board::THE_IMAGE_COULD_NOT_BE_MADE.to_string();
    let mut piece = image::load_from_memory(art)
        .map_err(|_| text::board::AN_IMAGE_FOR_THE_EXPORT_COULD.as_str())?
        .resize_exact(side, side, image::imageops::FilterType::Triangle)
        .into_rgba8();
    for pixel in piece.pixels_mut() {
        let [red, green, blue, alpha] = pixel.0;
        let clear = resvg::tiny_skia::ColorU8::from_rgba(red, green, blue, alpha).premultiply();
        pixel.0 = [clear.red(), clear.green(), clear.blue(), clear.alpha()];
    }
    IntSize::from_wh(side, side)
        .and_then(|size| Pixmap::from_vec(piece.into_raw(), size))
        .ok_or_else(made)
}

fn painter(options: &ImageOptions) -> Result<Painter, String> {
    let size = (options.size / 8).max(8) * 8;
    let square = size / 8;
    let board = board_pixmap(&options.board.surface, size)?;
    let flipped = options.orientation == Color::Black;
    let (top, bottom) = if flipped {
        (&options.white, &options.black)
    } else {
        (&options.black, &options.white)
    };
    let height = size + 2 * NAME_BAR;
    let font = NAME_BAR / 2;
    let baseline = |bar_top: u32| bar_top + NAME_BAR / 2 + font * 7 / 20;
    let names = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{height}'>\
         <rect width='{size}' height='{height}' fill='#262421'/>\
         <g font-family='Helvetica, Arial, sans-serif' font-weight='600' font-size='{font}' fill='#e8e6e3'>\
         <text x='8' y='{}'>{}</text><text x='8' y='{}'>{}</text></g></svg>",
        baseline(0),
        short(top),
        baseline(size + NAME_BAR),
        short(bottom),
    );
    let mut base = rasterize(names.as_bytes(), size, height)?;
    base.draw_pixmap(
        0,
        NAME_BAR as i32,
        board.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    let crazyhouse = options.setup.variant == kchess_domain::variant::Variant::Crazyhouse;
    let (mut pieces, mut pocket_pieces, mut counts) =
        (HashMap::new(), HashMap::new(), HashMap::new());
    for color in Color::ALL {
        for role in shakmaty::Role::ALL {
            let piece = Piece { color, role };
            let svg = crate::assets::shared(&options.pieces.path(piece))
                .ok_or(text::board::AN_IMAGE_FOR_THE_EXPORT_COULD.as_str())?;
            pieces.insert(piece, piece_pixmap(&svg, square)?);
            if crazyhouse && role != Role::King {
                pocket_pieces.insert(piece, piece_pixmap(&svg, POCKET_PIECE)?);
            }
        }
    }
    if crazyhouse {
        for count in 2..=MAX_POCKET_COUNT {
            counts.insert(count, count_image(count)?);
        }
    }
    Ok(Painter {
        base,
        pieces,
        pocket_pieces,
        counts,
        square,
        flipped,
    })
}

impl Painter {
    fn at(&self, square: Square) -> (u32, u32) {
        let (file, rank) = (u32::from(square.file()), u32::from(square.rank()));
        if self.flipped {
            ((7 - file) * self.square, rank * self.square + NAME_BAR)
        } else {
            (file * self.square, (7 - rank) * self.square + NAME_BAR)
        }
    }

    fn draw_pockets(&self, frame: &mut Pixmap, pockets: &ByColor<ByRole<u8>>) {
        let width = frame.width();
        let mut light_tile = resvg::tiny_skia::Paint::default();
        light_tile.set_color(paint_of(kchess_ui::theme::chess::pocket_tile()));
        for color in Color::ALL {
            let top = (color == Color::White) == self.flipped;
            let bar_top = if top { 0 } else { NAME_BAR + 8 * self.square };
            let y = (bar_top + (NAME_BAR - POCKET_PIECE) / 2) as i32;
            let mut x = width.saturating_sub(4) as i32;
            for role in LICHESS_POCKET_ORDER.into_iter().rev() {
                let held = *pockets.get(color).get(role);
                if held == 0 {
                    continue;
                }
                if let Some(count) = self.counts.get(&held.min(MAX_POCKET_COUNT)) {
                    x -= count.width() as i32;
                    frame.draw_pixmap(
                        x,
                        bar_top as i32,
                        count.as_ref(),
                        &PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                }
                if let Some(image) = self.pocket_pieces.get(&Piece { color, role }) {
                    x -= POCKET_PIECE as i32;
                    if let Some(tile) = Rect::from_xywh(
                        x as f32,
                        y as f32,
                        POCKET_PIECE as f32,
                        POCKET_PIECE as f32,
                    ) {
                        frame.fill_rect(tile, &light_tile, Transform::identity(), None);
                    }
                    frame.draw_pixmap(
                        x,
                        y,
                        image.as_ref(),
                        &PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                }
                x -= 4;
            }
        }
    }

    fn draw(&self, shown: &Shown) -> Pixmap {
        let (board, last_move) = (&shown.board, shown.last.as_deref());
        let mut frame = self.base.clone();
        if let Some(pockets) = &shown.pockets {
            self.draw_pockets(&mut frame, pockets);
        }
        let squares = last_move
            .into_iter()
            .flat_map(|uci| [uci.get(0..2), uci.get(2..4)])
            .flatten()
            .filter_map(|name| name.parse::<Square>().ok());
        let mut highlight = resvg::tiny_skia::Paint::default();
        highlight.set_color(paint_of(kchess_ui::theme::chess::last_move()));
        for square in squares {
            let (x, y) = self.at(square);
            if let Some(rect) =
                Rect::from_xywh(x as f32, y as f32, self.square as f32, self.square as f32)
            {
                frame.fill_rect(rect, &highlight, Transform::identity(), None);
            }
        }
        for (square, piece) in board.clone() {
            let (x, y) = self.at(square);
            if let Some(image) = self.pieces.get(&piece) {
                frame.draw_pixmap(
                    x as i32,
                    y as i32,
                    image.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
        }
        frame
    }
}

fn positions(options: &ImageOptions, up_to: usize) -> Result<Vec<Shown>, String> {
    let mut position = options
        .setup
        .position()
        .ok_or(text::board::THAT_GAME_CANNOT_BE_REPLAYED.as_str())?;
    let mut list = vec![Shown {
        board: position.board().clone(),
        last: None,
        pockets: position.pockets().copied(),
    }];
    for uci in options.moves.iter().take(up_to) {
        let Some(chosen) = kchess_domain::rules::parse_uci(uci.trim())
            .and_then(|parsed| kchess_domain::rules::legal_move(&position, parsed))
        else {
            break;
        };
        position.play_unchecked(chosen);
        list.push(Shown {
            board: position.board().clone(),
            last: Some(uci.clone()),
            pockets: position.pockets().copied(),
        });
    }
    Ok(list)
}

fn paint_of(color: gpui_kit::Hsla) -> Paint {
    let color = color.to_rgb();
    Paint::from_rgba(color.r, color.g, color.b, color.a).unwrap_or(Paint::BLACK)
}

fn rgba_image(frame: Pixmap) -> Result<RgbaImage, String> {
    let (width, height) = (frame.width(), frame.height());
    RgbaImage::from_raw(width, height, frame.take())
        .ok_or_else(|| text::board::THE_IMAGE_COULD_NOT_BE_MADE.into())
}

pub struct TextLine {
    pub text: String,
    pub size: f32,
    pub bold: bool,
    pub opacity: f32,
}

pub fn rotated_text_image(
    lines: &[TextLine],
    color: &str,
    rotation: u16,
    scale: f32,
) -> Result<Arc<gpui_kit::RenderImage>, String> {
    render_image(rotated_text(lines, color, rotation, scale)?)
}

fn render_image(pixmap: Pixmap) -> Result<Arc<gpui_kit::RenderImage>, String> {
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut pixels = pixmap.take();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        gpui_kit::swap_rgba_pa_to_bgra(pixel);
    }
    let buffer = image::RgbaImage::from_raw(width, height, pixels)
        .ok_or(text::board::THE_IMAGE_COULD_NOT_BE_MADE.as_str())?;
    Ok(Arc::new(gpui_kit::RenderImage::new(vec![Frame::new(
        buffer,
    )])))
}

fn rotated_text(
    lines: &[TextLine],
    color: &str,
    rotation: u16,
    scale: f32,
) -> Result<Pixmap, String> {
    const GAP: f32 = 12.;
    const WIDTH: f32 = 560.;
    let height: f32 = lines.iter().map(|line| line.size).sum::<f32>()
        + GAP * lines.len().saturating_sub(1) as f32;
    let sideways = rotation % 180 == 90;
    let (outer_w, outer_h) = if sideways {
        (height, WIDTH)
    } else {
        (WIDTH, height)
    };
    let mut y = 0.;
    let mut body = String::new();
    for line in lines {
        y += line.size;
        body.push_str(&format!(
            "<text x='{x}' y='{y}' font-size='{size}' font-weight='{weight}' opacity='{opacity}' text-anchor='middle'>{text}</text>",
            x = WIDTH / 2.,
            y = y - line.size * 0.18,
            size = line.size,
            weight = if line.bold { 700 } else { 500 },
            opacity = line.opacity,
            text = short(&line.text),
        ));
        y += GAP;
    }
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{outer_w}' height='{outer_h}'>\
         <g font-family='-apple-system, Segoe UI, Helvetica, Arial, sans-serif' fill='{color}' \
         transform='translate({cx} {cy}) rotate({rotation}) translate({bx} {by})'>{body}</g></svg>",
        cx = outer_w / 2.,
        cy = outer_h / 2.,
        bx = -WIDTH / 2.,
        by = -height / 2.,
    );
    rasterize(
        svg.as_bytes(),
        (outer_w * scale).round() as u32,
        (outer_h * scale).round() as u32,
    )
}

#[doc(hidden)]
pub fn position_image(options: &ImageOptions, ply: usize) -> Result<RgbaImage, String> {
    let paint = painter(options)?;
    let shown = positions(options, ply)?
        .pop()
        .ok_or(text::board::THAT_GAME_CANNOT_BE_REPLAYED.as_str())?;
    rgba_image(paint.draw(&shown))
}

#[doc(hidden)]
pub fn position_png(options: &ImageOptions, ply: usize) -> Result<Vec<u8>, String> {
    let frame = position_image(options, ply)?;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(
            frame.as_raw(),
            frame.width(),
            frame.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| text::board::THE_IMAGE_COULD_NOT_BE_MADE.as_str())?;
    Ok(out)
}

pub(crate) fn game_gif(
    options: &ImageOptions,
    hundredths_per_move: u16,
    cancel: &AtomicBool,
    progress: impl Fn(usize, usize),
) -> Result<Vec<u8>, String> {
    let paint = painter(options)?;
    let list = positions(options, options.moves.len())?;
    if list.len() > MAX_GIF_FRAMES {
        return Err(text::board::THAT_GAME_IS_TOO_LONG_FOR.into());
    }
    let mut animation = Animation::new(paint.base.width(), paint.base.height())?;
    let count = list.len();
    for (index, shown) in list.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(text::board::CANCELLED.into());
        }
        let hundredths = if index == 0 {
            hundredths_per_move * 2
        } else if index == count - 1 {
            300
        } else {
            hundredths_per_move
        };
        animation.show(rgba_image(paint.draw(shown))?, hundredths)?;
        progress(index + 1, count);
    }
    animation.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inked(pixmap: &Pixmap) -> usize {
        pixmap
            .pixels()
            .iter()
            .filter(|pixel| pixel.alpha() > 0)
            .count()
    }

    #[test]
    fn rotated_text_draws_with_the_system_fonts() {
        let lines = [TextLine {
            text: "5:00".into(),
            size: 48.,
            bold: true,
            opacity: 1.,
        }];
        let pixmap = rotated_text(&lines, "#000000", 90, 1.).unwrap();
        assert!(inked(&pixmap) > 0);
    }

    #[test]
    fn a_control_character_in_a_name_does_not_stop_the_picture() {
        let lines = [TextLine {
            text: "A\u{1}nn & \"Bo\" <3".into(),
            size: 48.,
            bold: false,
            opacity: 1.,
        }];
        assert!(rotated_text(&lines, "#000000", 0, 1.).is_ok());
    }

    #[test]
    fn generic_families_name_a_face_the_machine_has() {
        let mut fonts = fontdb::Database::new();
        fonts.load_font_data(
            include_bytes!("../../../vendor/gpui/test_fonts/GpuiTestColor.ttf").to_vec(),
        );
        name_generic_families(&mut fonts);
        for family in [fontdb::Family::SansSerif, fontdb::Family::Serif] {
            let query = fontdb::Query {
                families: &[family],
                ..fontdb::Query::default()
            };
            assert!(fonts.query(&query).is_some());
        }
    }
}
