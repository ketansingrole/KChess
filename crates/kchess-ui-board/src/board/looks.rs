use kchess_ui::text;
use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock};

use gpui_kit::{
    App, AppContext as _, DevicePixels, EntityId, Global, RenderImage, SharedString, SvgRenderer,
    SvgSize, size,
};
use kchess_contracts::types::{FrontendPreferences, PictureSquares};
use kchess_domain::looks::{OWN_COLOURS, OWN_PICTURE};
use kchess_domain::theme::Rgb;
use serde::Deserialize;
use shakmaty::{ByColor, ByRole, Color, Piece, Role};

const LOOKS_JSON: &str = include_str!("../../data/looks.json");

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardLook {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub surface: Surface,
    pub coord_white: String,
    pub coord_black: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Surface {
    Colors {
        #[serde(deserialize_with = "hex")]
        light: u32,
        #[serde(deserialize_with = "hex")]
        dark: u32,
    },
    Image(String),
    #[serde(skip)]
    Own {
        path: SharedString,
        squares: bool,
    },
}

fn hex<'de, D: serde::Deserializer<'de>>(from: D) -> Result<u32, D::Error> {
    let text = String::deserialize(from)?;
    text.strip_prefix('#')
        .filter(|digits| digits.len() == 6)
        .and_then(|digits| u32::from_str_radix(digits, 16).ok())
        .ok_or_else(|| serde::de::Error::custom(text::board::is_not_rrggbb(&text)))
}

impl Surface {
    pub(crate) fn image_path(&self) -> Option<String> {
        match self {
            Self::Image(image) => Some(format!("boards/{image}")),
            Self::Own { path, .. } => Some(path.to_string()),
            Self::Colors { .. } => None,
        }
    }
}

#[doc(hidden)]
pub fn dark_square(column: u32, row: u32) -> bool {
    (column + row) % 2 == 1
}

pub(crate) fn paint_squares(
    bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
    light: u32,
    dark: u32,
    corners: gpui_kit::Corners<gpui_kit::Pixels>,
    window: &mut gpui_kit::Window,
) {
    use kchess_ui::theme::data_color;
    let light_corners = capped(&corners, bounds.size.width / 8.);
    window.paint_quad(gpui_kit::fill(bounds, data_color(light)).corner_radii(light_corners));
    paint_dark_squares(bounds, data_color(dark), corners, window);
}

fn paint_dark_squares(
    bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
    dark: gpui_kit::Hsla,
    corners: gpui_kit::Corners<gpui_kit::Pixels>,
    window: &mut gpui_kit::Window,
) {
    use gpui_kit::{fill, point, px};
    let corners = capped(&corners, bounds.size.width / 8.);
    let scale = window.scale_factor();
    let snap = |at: gpui_kit::Pixels| px((f32::from(at) * scale).round() / scale);
    let edge = |origin: gpui_kit::Pixels, extent: gpui_kit::Pixels, index: u32| {
        snap(origin + extent * (index as f32 / 8.))
    };
    for (column, row, rounded) in dark_squares(corners) {
        let (left, right) = (
            edge(bounds.origin.x, bounds.size.width, column),
            edge(bounds.origin.x, bounds.size.width, column + 1),
        );
        let (top, bottom) = (
            edge(bounds.origin.y, bounds.size.height, row),
            edge(bounds.origin.y, bounds.size.height, row + 1),
        );
        let square = gpui_kit::Bounds::from_corners(point(left, top), point(right, bottom));
        window.paint_quad(fill(square, dark).corner_radii(rounded));
    }
}

pub fn surface(
    surface: &Surface,
    corners: gpui_kit::Corners<gpui_kit::Pixels>,
) -> gpui_kit::AnyElement {
    draw_surface(surface, corners, str::to_owned)
}

pub fn surface_preview(
    surface: &Surface,
    corners: gpui_kit::Corners<gpui_kit::Pixels>,
) -> gpui_kit::AnyElement {
    draw_surface(surface, corners, crate::assets::preview)
}

fn draw_surface(
    surface: &Surface,
    corners: gpui_kit::Corners<gpui_kit::Pixels>,
    path: impl FnOnce(&str) -> String,
) -> gpui_kit::AnyElement {
    use gpui_kit::{
        IntoElement as _, ObjectFit, ParentElement as _, Styled as _, StyledImage as _, canvas,
        div, img,
    };
    let stretched = |path: SharedString| {
        img(path)
            .absolute()
            .size_full()
            .object_fit(ObjectFit::Fill)
            .rounded_tl(corners.top_left)
            .rounded_tr(corners.top_right)
            .rounded_br(corners.bottom_right)
            .rounded_bl(corners.bottom_left)
    };
    match *surface {
        Surface::Colors { light, dark } => canvas(
            |_, _, _| {},
            move |bounds, (), window, _| paint_squares(bounds, light, dark, corners, window),
        )
        .absolute()
        .size_full()
        .into_any_element(),
        Surface::Image(ref image) => {
            stretched(path(&format!("boards/{image}")).into()).into_any_element()
        }
        Surface::Own { ref path, squares } => div()
            .absolute()
            .size_full()
            .child(stretched(path.clone()))
            .children(squares.then(|| {
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| {
                        let shade = kchess_ui::theme::chess::square_shade();
                        paint_dark_squares(bounds, shade, corners, window);
                    },
                )
                .absolute()
                .size_full()
            }))
            .into_any_element(),
    }
}

pub(super) fn capped(
    board: &gpui_kit::Corners<gpui_kit::Pixels>,
    side: gpui_kit::Pixels,
) -> gpui_kit::Corners<gpui_kit::Pixels> {
    board.map(|&radius| radius.min(side))
}

pub(super) fn square_corners(
    (column, row): (u32, u32),
    board: &gpui_kit::Corners<gpui_kit::Pixels>,
) -> gpui_kit::Corners<gpui_kit::Pixels> {
    let corner = |at: bool, radius| if at { radius } else { gpui_kit::px(0.) };
    gpui_kit::Corners {
        top_left: corner(column == 0 && row == 0, board.top_left),
        top_right: corner(column == 7 && row == 0, board.top_right),
        bottom_right: corner(column == 7 && row == 7, board.bottom_right),
        bottom_left: corner(column == 0 && row == 7, board.bottom_left),
    }
}

pub(crate) fn dark_squares(
    board: gpui_kit::Corners<gpui_kit::Pixels>,
) -> impl Iterator<Item = (u32, u32, gpui_kit::Corners<gpui_kit::Pixels>)> {
    (0..8u32).flat_map(move |row| {
        (0..8u32)
            .filter(move |&column| dark_square(column, row))
            .map(move |column| (column, row, square_corners((column, row), &board)))
    })
}

#[derive(Deserialize)]
pub struct PieceSet {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Looks {
    boards: Vec<BoardLook>,
    piece_sets: Vec<PieceSet>,
    default_piece_set: String,
    default_board: String,
    animation_ms: std::collections::HashMap<String, f64>,
}

static LOOKS: LazyLock<Looks> = LazyLock::new(|| match serde_json::from_str(LOOKS_JSON) {
    Ok(looks) => looks,
    Err(cause) => panic!("looks.json does not decode: {cause}"),
});

pub(crate) fn animation_ms(choice: &str) -> f64 {
    LOOKS.animation_ms.get(choice).copied().unwrap_or(250.)
}

pub fn boards() -> &'static [BoardLook] {
    &LOOKS.boards
}

pub fn piece_sets() -> &'static [PieceSet] {
    &LOOKS.piece_sets
}

#[doc(hidden)]
pub fn board(id: &str) -> &'static BoardLook {
    LOOKS
        .boards
        .iter()
        .find(|board| board.id == id)
        .or_else(|| {
            LOOKS
                .boards
                .iter()
                .find(|board| board.id == LOOKS.default_board)
        })
        .unwrap_or(&LOOKS.boards[0])
}

fn own_board(id: &str, surface: Surface, squares: ByColor<u32>) -> BoardLook {
    let label = |on: u32, other: u32| format!("#{:06x}", readable(on, other));
    BoardLook {
        id: id.into(),
        name: String::new(),
        surface,
        coord_white: label(squares.black, squares.white),
        coord_black: label(squares.white, squares.black),
    }
}

const LABEL_CONTRAST: f64 = 3.;

fn readable(on: u32, wanted: u32) -> u32 {
    let contrast = |label: u32| rgb_of(label).contrast(rgb_of(on));
    if contrast(wanted) >= LABEL_CONTRAST {
        return wanted;
    }
    let (white, black) = (0xffffff, 0x000000);
    if contrast(white) >= contrast(black) {
        white
    } else {
        black
    }
}

fn rgb_of(color: u32) -> Rgb {
    let channel = |shift: u32| f64::from((color >> shift) & 0xff);
    Rgb(channel(16), channel(8), channel(0))
}

fn shaded(color: u32) -> u32 {
    let left = 1. - kchess_ui::theme::chess::square_shade().a;
    [16, 8, 0].into_iter().fold(0, |shade, shift| {
        let channel = ((color >> shift) & 0xff) as f32 * left;
        shade | ((channel.round() as u32) << shift)
    })
}

fn color_of(hex: &str) -> Option<u32> {
    let digits = hex.strip_prefix('#')?;
    u32::from_str_radix(digits, 16).ok()
}

pub fn own_colours(frontend: &FrontendPreferences) -> BoardLook {
    let colour = |hex: &str| color_of(hex).unwrap_or_default();
    let (light, dark) = (
        colour(&frontend.own_board_light),
        colour(&frontend.own_board_dark),
    );
    own_board(
        OWN_COLOURS,
        Surface::Colors { light, dark },
        ByColor {
            white: light,
            black: dark,
        },
    )
}

pub fn own_picture(frontend: &FrontendPreferences) -> Option<BoardLook> {
    let PictureSquares { light, dark, .. } =
        crate::own_pictures::squares(&frontend.own_board_picture)?;
    let (light, dark) = (color_of(&light)?, color_of(&dark)?);
    let squares = frontend.own_board_squares;
    Some(own_board(
        OWN_PICTURE,
        Surface::Own {
            path: crate::own_pictures::path(&frontend.own_board_picture)?,
            squares,
        },
        ByColor {
            white: light,
            black: if squares { shaded(dark) } else { dark },
        },
    ))
}

pub fn chosen_board(frontend: &FrontendPreferences) -> Cow<'static, BoardLook> {
    let own = match frontend.board_theme.as_str() {
        OWN_COLOURS => Some(own_colours(frontend)),
        OWN_PICTURE => own_picture(frontend),
        _ => None,
    };
    own.map_or_else(|| Cow::Borrowed(board(&frontend.board_theme)), Cow::Owned)
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pieces(Arc<ByColor<ByRole<SharedString>>>);

impl Pieces {
    pub fn of_set(set: &str) -> Pieces {
        Pieces::each(|piece| piece_path(set, piece).into())
    }

    pub fn chosen(frontend: &FrontendPreferences, yours: Color) -> Pieces {
        Pieces::each(|piece| {
            frontend
                .own_pieces
                .for_piece(frontend.pieces_by, piece, yours)
                .and_then(|choice| choice_path(choice, piece))
                .unwrap_or_else(|| piece_path(&frontend.piece_set, piece).into())
        })
    }

    fn each(path: impl Fn(Piece) -> SharedString) -> Pieces {
        Pieces(Arc::new(ByColor::new_with(|color| {
            ByRole::new_with(|role| path(Piece { color, role }))
        })))
    }

    pub fn path(&self, piece: Piece) -> SharedString {
        self.0.get(piece.color).get(piece.role).clone()
    }

    fn paths(&self) -> impl Iterator<Item = SharedString> {
        self.0
            .iter()
            .flat_map(|roles| roles.iter())
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
    }
}

pub fn choice_path(choice: &str, piece: Piece) -> Option<SharedString> {
    if kchess_domain::looks::is_picture(choice) {
        return crate::own_pictures::path(choice);
    }
    let set = LOOKS.piece_sets.iter().find(|set| set.id == choice)?;
    Some(piece_path(&set.id, piece).into())
}

pub fn piece_set(id: &str) -> &'static str {
    LOOKS
        .piece_sets
        .iter()
        .find(|set| set.id == id)
        .map_or(LOOKS.default_piece_set.as_str(), |set| set.id.as_str())
}

pub fn piece_path(set: &str, piece: Piece) -> String {
    let color = match piece.color {
        Color::White => 'w',
        Color::Black => 'b',
    };
    let role = match piece.role {
        Role::Pawn => 'P',
        Role::Knight => 'N',
        Role::Bishop => 'B',
        Role::Rook => 'R',
        Role::Queen => 'Q',
        Role::King => 'K',
    };
    format!("pieces/{}/{color}{role}.svg", piece_set(set))
}

#[derive(Default)]
struct PieceImages {
    images: HashMap<(SharedString, u32), Arc<RenderImage>>,
    order: VecDeque<(SharedString, u32)>,
    pending: HashMap<(Pieces, u32), Vec<EntityId>>,
    deferred: Vec<EntityId>,
}

impl Global for PieceImages {}

impl PieceImages {
    #[must_use]
    fn keep(&mut self, key: (SharedString, u32), image: Arc<RenderImage>) -> Vec<Arc<RenderImage>> {
        let mut dropped = Vec::new();
        if let Some(replaced) = self.images.insert(key.clone(), image) {
            dropped.push(replaced);
        } else {
            self.order.push_back(key);
        }
        while self.order.len() > MAX_IMAGES {
            if let Some(old) = self.order.pop_front()
                && let Some(image) = self.images.remove(&old)
            {
                dropped.push(image);
            }
        }
        dropped
    }
}

fn release(dropped: Vec<Arc<RenderImage>>, cx: &mut App) {
    if dropped.is_empty() {
        return;
    }
    cx.defer(move |cx| {
        for image in dropped {
            cx.drop_image(image, None);
        }
    });
}

const PIECES_IN_A_SET: usize = 12;

const SETS_KEPT: usize = 2;

const SIZES_KEPT_PER_SET: usize = 4;

const MAX_IMAGES: usize = PIECES_IN_A_SET * SETS_KEPT * SIZES_KEPT_PER_SET;

const MOST_PENDING: usize = 2;

pub(crate) fn piece_image(
    pieces: &Pieces,
    piece: Piece,
    pixels: u32,
    viewer: EntityId,
    cx: &mut App,
) -> Option<Arc<RenderImage>> {
    let path = pieces.path(piece);
    let pixels = pixels.max(1);
    let images = cx.default_global::<PieceImages>();
    if let Some(image) = images.images.get(&(path.clone(), pixels)) {
        return Some(Arc::clone(image));
    }
    let nearest = images
        .images
        .iter()
        .filter(|((drawn, _), _)| *drawn == path)
        .min_by_key(|((_, size), _)| size.abs_diff(pixels))
        .map(|(_, image)| Arc::clone(image));
    let Some(nearest) = nearest else {
        let image = rasterize(&path, pixels, &cx.svg_renderer())?;
        let dropped = cx
            .default_global::<PieceImages>()
            .keep((path, pixels), Arc::clone(&image));
        release(dropped, cx);
        return Some(image);
    };
    rasterize_later(pieces, pixels, viewer, cx);
    Some(nearest)
}

fn rasterize(path: &str, pixels: u32, renderer: &SvgRenderer) -> Option<Arc<RenderImage>> {
    let bytes = crate::assets::shared(path)?;
    if crate::own_pictures::is_path(path) {
        return resized(&bytes, pixels);
    }
    let parsed = renderer.parse_svg(&bytes).ok()?;
    let side = DevicePixels(pixels as i32);
    renderer
        .render_parsed(&parsed, SvgSize::ExactSize(size(side, side)))
        .ok()
}

fn resized(bytes: &[u8], pixels: u32) -> Option<Arc<RenderImage>> {
    use image::imageops::FilterType;
    let mut picture = image::load_from_memory(bytes)
        .ok()?
        .resize_exact(pixels, pixels, FilterType::Triangle)
        .into_rgba8();
    for pixel in picture.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([image::Frame::new(picture)])))
}

fn rasterize_later(pieces: &Pieces, pixels: u32, viewer: EntityId, cx: &mut App) {
    let key = (pieces.clone(), pixels);
    let images = cx.default_global::<PieceImages>();
    if let Some(waiting) = images.pending.get_mut(&key) {
        if !waiting.contains(&viewer) {
            waiting.push(viewer);
        }
        return;
    }
    if images.pending.len() >= MOST_PENDING {
        if !images.deferred.contains(&viewer) {
            images.deferred.push(viewer);
        }
        return;
    }
    images.pending.insert(key.clone(), vec![viewer]);
    let paths: Vec<SharedString> = pieces.paths().collect();
    let renderer = cx.svg_renderer();
    let rasterized = cx.background_spawn(async move {
        paths
            .into_iter()
            .filter_map(|path| Some((path.clone(), rasterize(&path, pixels, &renderer)?)))
            .collect::<Vec<_>>()
    });
    cx.spawn(async move |cx| {
        let rasterized = rasterized.await;
        cx.update(|cx| {
            let images = cx.default_global::<PieceImages>();
            let mut dropped = Vec::new();
            for (path, image) in rasterized {
                dropped.extend(images.keep((path, pixels), image));
            }
            let mut waiting = images.pending.remove(&key).unwrap_or_default();
            waiting.append(&mut images.deferred);
            release(dropped, cx);
            for view in waiting {
                cx.notify(view);
            }
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_board_and_piece_choice_has_its_bundled_art() {
        for board in boards() {
            if let Some(path) = board.surface.image_path() {
                assert!(crate::assets::shared(&path).is_some(), "{path}");
            }
        }
        for set in piece_sets() {
            for color in Color::ALL {
                for role in Role::ALL {
                    let path = piece_path(&set.id, Piece { color, role });
                    assert!(crate::assets::shared(&path).is_some(), "{path}");
                }
            }
        }
    }

    #[test]
    fn a_bishop_differs_by_side_whichever_colour_you_play_and_a_lost_picture_is_the_sets() {
        use kchess_domain::looks::{PiecesBy, Whose};
        let mut frontend = kchess_contracts::defaults::default_settings()
            .frontend
            .clone();
        frontend.pieces_by = PiecesBy::Side;
        let mut choose = |whose, role, choice: &str| {
            let choice = Some(choice.to_owned());
            frontend.own_pieces.choose(whose, role, choice);
        };
        choose(Whose::Yours, Role::Bishop, "fantasy");
        choose(Whose::Opponents, Role::Bishop, "celtic");
        choose(Whose::Yours, Role::Rook, "own-0123456789abcdef01234567");
        for yours in Color::ALL {
            let pieces = Pieces::chosen(&frontend, yours);
            for (color, set) in [(yours, "fantasy"), (yours.other(), "celtic")] {
                let role = Role::Bishop;
                let bishop = Piece { color, role };
                assert_eq!(pieces.path(bishop), piece_path(set, bishop));
            }
            let (color, role) = (yours, Role::Rook);
            let rook = Piece { color, role };
            assert_eq!(pieces.path(rook), piece_path(&frontend.piece_set, rook));
        }
    }

    #[test]
    fn my_picture_is_the_default_board_until_it_is_held() {
        use kchess_domain::looks::OWN_PICTURE;
        let mut frontend = kchess_contracts::defaults::default_settings()
            .frontend
            .clone();
        let default = chosen_board(&frontend).id.clone();
        frontend.board_theme = OWN_PICTURE.into();
        frontend.own_board_picture = "own-fedcba9876543210fedcba98".into();
        assert_eq!(chosen_board(&frontend).id, default);
        crate::own_pictures::hold(&kchess_contracts::types::OwnPicture {
            id: frontend.own_board_picture.clone(),
            base64: String::new(),
            squares: Some(kchess_contracts::types::PictureSquares {
                light: "#eeeeee".into(),
                dark: "#333333".into(),
                drawn: true,
            }),
        })
        .unwrap();
        assert_eq!(chosen_board(&frontend).id, OWN_PICTURE);
    }

    #[test]
    fn every_published_piece_set_count_is_the_catalogs() {
        let pages = [
            ("README.md", include_str!("../../../../README.md")),
            (
                "site/index.html",
                include_str!("../../../../site/index.html"),
            ),
            (
                "app-store/listing/en-US.json",
                include_str!("../../../../app-store/listing/en-US.json"),
            ),
        ];
        for (page, text) in pages {
            let counts: Vec<usize> = text
                .split("piece sets")
                .zip(text.split("piece sets").skip(1))
                .filter_map(|(before, _)| {
                    before
                        .split_whitespace()
                        .rev()
                        .take(2)
                        .find_map(|word| word.parse().ok())
                })
                .collect();
            assert!(!counts.is_empty(), "{page} names no piece set count");
            for count in counts {
                assert_eq!(count, piece_sets().len(), "{page}");
            }
        }
    }

    #[test]
    fn settings_previews_fit_in_four_mib_of_decoded_pixels() {
        let mut bytes = 0;
        let mut check = |path: String, side| {
            let preview = crate::assets::preview(&path);
            let data = crate::assets::shared(&preview).unwrap_or_else(|| panic!("{preview}"));
            let image = image::load_from_memory(&data).unwrap().into_rgba8();
            assert_eq!(image.dimensions(), (side, side), "{preview}");
            assert!(image.pixels().any(|p| p[3] > 0), "{preview}");
            bytes += image.len();
        };
        for board in boards() {
            if let Some(path) = board.surface.image_path() {
                check(path, 192);
            }
        }
        for set in piece_sets() {
            for piece in [Color::White.knight(), Color::Black.queen()] {
                check(piece_path(&set.id, piece), 96);
            }
        }
        assert!(bytes <= 4 * 1024 * 1024, "{bytes}");
    }

    #[test]
    fn the_cursor_shows_on_every_square() {
        use kchess_domain::theme::Rgb;
        let rgb = |color: u32| {
            Rgb(
                f64::from((color >> 16) & 0xff),
                f64::from((color >> 8) & 0xff),
                f64::from(color & 0xff),
            )
        };
        let tones = kchess_ui::theme::chess::cursor().map(|tone| {
            let tone = tone.to_rgb();
            Rgb(
                f64::from(tone.r) * 255.,
                f64::from(tone.g) * 255.,
                f64::from(tone.b) * 255.,
            )
        });
        for board in boards() {
            let mut squares: Vec<u32> = [&board.coord_white, &board.coord_black]
                .iter()
                .map(|hex| u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap())
                .collect();
            if let Surface::Colors { light, dark } = board.surface {
                squares.extend([light, dark]);
            }
            for square in squares {
                let best = tones
                    .iter()
                    .map(|tone| tone.contrast(rgb(square)))
                    .fold(0., f64::max);
                assert!(best >= 4.5, "{}: {square:06x} {best:.2}", board.id);
            }
        }
    }
}
