use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader, RgbImage, RgbaImage};
use resvg::{tiny_skia, usvg};

use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::said;
use kchess_contracts::types::{OwnPicture, OwnPictureOf, PictureSquares, Settings};
use kchess_domain::looks::{is_picture, picture_id};

use crate::host::{Host, Level};

const MOST_BYTES: u64 = 32 * 1024 * 1024;
const LARGEST_SIDE: u32 = 12_000;
const MOST_DECODED_BYTES: u64 = 512 * 1024 * 1024;
const BOARD_SIDE: u32 = 1600;
const PIECE_SIDE: u32 = 512;
const BOARD_QUALITY: u8 = 92;
const UNUSED_KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);
const SQUARES_APART: f64 = 12.;
const NEIGHBOURS_APART: f64 = 0.9;

fn unusable(cause: impl std::error::Error + Send + Sync + 'static) -> CoreError {
    CoreError::caused_by(said::THAT_PICTURE_COULD_NOT_BE_USED, cause)
}

fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("pictures")
}

fn extension(of: OwnPictureOf) -> &'static str {
    match of {
        OwnPictureOf::Board => "jpg",
        OwnPictureOf::Piece => "png",
    }
}

pub(crate) fn used(settings: &Settings) -> BTreeSet<String> {
    let look = &settings.frontend;
    look.own_pieces
        .pictures()
        .chain([look.own_board_picture.as_str()])
        .filter(|id| is_picture(id))
        .map(str::to_owned)
        .collect()
}

pub(crate) fn add(data_dir: &Path, from: &Path, of: OwnPictureOf) -> Result<OwnPicture> {
    let unreadable = |cause| CoreError::caused_by(said::COULD_NOT_READ_THAT_FILE, cause);
    if std::fs::metadata(from).map_err(unreadable)?.len() > MOST_BYTES {
        return Err(CoreError::new(said::THE_FILE_IS_TOO_LARGE));
    }
    let bytes = std::fs::read(from).map_err(unreadable)?;
    let is_svg = from
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"));
    let picture = if is_svg {
        drawn_svg(&bytes, of)?
    } else {
        decoded(&bytes)?
    };
    let kept = match of {
        OwnPictureOf::Board => board_file(&picture)?,
        OwnPictureOf::Piece => piece_file(&picture)?,
    };
    let id = picture_id(&kchess_delta::digest(&kept));
    let folder = dir(data_dir);
    let save = || {
        std::fs::create_dir_all(&folder)?;
        let file = folder.join(format!("{id}.{}", extension(of)));
        kchess_host::disk::write_private(&file, &kept)
    };
    save().map_err(unusable)?;
    answer(id, of, &kept)
}

pub(crate) fn kept(
    host: &dyn Host,
    data_dir: &Path,
    used: &BTreeSet<String>,
    now: SystemTime,
) -> Vec<OwnPicture> {
    let Ok(entries) = std::fs::read_dir(dir(data_dir)) else {
        return Vec::new();
    };
    let mut pictures = Vec::new();
    for path in entries.filter_map(|entry| Some(entry.ok()?.path())) {
        let Some(id) = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|id| is_picture(id))
        else {
            continue;
        };
        if !used.contains(id) {
            forget_when_old(&path, now);
            continue;
        }
        let of = if path.extension().is_some_and(|kind| kind == "jpg") {
            OwnPictureOf::Board
        } else {
            OwnPictureOf::Piece
        };
        let read = std::fs::read(&path)
            .map_err(unusable)
            .and_then(|bytes| answer(id.to_owned(), of, &bytes));
        match read {
            Ok(picture) => pictures.push(picture),
            Err(cause) => host.log(
                Level::Warn,
                "pictures",
                &format!("Skipping an unreadable own picture {id}: {}", cause.message),
            ),
        }
    }
    pictures
}

fn forget_when_old(path: &Path, now: SystemTime) {
    let old = std::fs::metadata(path)
        .and_then(|file| file.modified())
        .is_ok_and(|at| {
            now.duration_since(at)
                .is_ok_and(|age| age > UNUSED_KEPT_FOR)
        });
    if old {
        let _ = std::fs::remove_file(path);
    }
}

fn answer(id: String, of: OwnPictureOf, bytes: &[u8]) -> Result<OwnPicture> {
    let squares = match of {
        OwnPictureOf::Board => Some(squares(&decoded(bytes)?.into_rgb8())),
        OwnPictureOf::Piece => None,
    };
    Ok(OwnPicture {
        id,
        base64: STANDARD.encode(bytes),
        squares,
    })
}

fn decoded(bytes: &[u8]) -> Result<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(unusable)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(LARGEST_SIDE);
    limits.max_image_height = Some(LARGEST_SIDE);
    limits.max_alloc = Some(MOST_DECODED_BYTES);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(unusable)?;
    let turned = decoder.orientation().map_err(unusable)?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(unusable)?;
    picture.apply_orientation(turned);
    Ok(picture)
}

fn drawn_svg(bytes: &[u8], of: OwnPictureOf) -> Result<DynamicImage> {
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
        ..usvg::Resolvers::default()
    };
    let tree =
        usvg::Tree::from_data(bytes, &usvg::Options::default(), &resolvers).map_err(unusable)?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let scale = match of {
        OwnPictureOf::Board => BOARD_SIDE as f32 / width.min(height),
        OwnPictureOf::Piece => PIECE_SIDE as f32 / width.max(height),
    };
    let side = |length: f32| ((length * scale).round() as u32).clamp(1, LARGEST_SIDE);
    let mut drawn = tiny_skia::Pixmap::new(side(width), side(height))
        .ok_or_else(|| CoreError::new(said::THAT_PICTURE_COULD_NOT_BE_USED))?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut drawn.as_mut(),
    );
    let (width, height) = (drawn.width(), drawn.height());
    let pixels = drawn
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let colour = pixel.demultiply();
            [colour.red(), colour.green(), colour.blue(), colour.alpha()]
        })
        .collect();
    RgbaImage::from_raw(width, height, pixels)
        .map(DynamicImage::ImageRgba8)
        .ok_or_else(|| CoreError::new(said::THAT_PICTURE_COULD_NOT_BE_USED))
}

fn board_file(picture: &DynamicImage) -> Result<Vec<u8>> {
    let side = picture.width().min(picture.height());
    let board = picture
        .crop_imm(
            (picture.width() - side) / 2,
            (picture.height() - side) / 2,
            side,
            side,
        )
        .resize_exact(BOARD_SIDE, BOARD_SIDE, FilterType::CatmullRom)
        .into_rgba8();
    let opaque = RgbImage::from_fn(BOARD_SIDE, BOARD_SIDE, |x, y| {
        let [red, green, blue, alpha] = board.get_pixel(x, y).0;
        let over_white = |channel: u8| {
            let alpha = u16::from(alpha);
            ((u16::from(channel) * alpha + 255 * (255 - alpha)) / 255) as u8
        };
        image::Rgb([red, green, blue].map(over_white))
    });
    let mut file = Vec::new();
    opaque
        .write_with_encoder(JpegEncoder::new_with_quality(&mut file, BOARD_QUALITY))
        .map_err(unusable)?;
    Ok(file)
}

fn piece_file(picture: &DynamicImage) -> Result<Vec<u8>> {
    let fitted = picture
        .resize(PIECE_SIDE, PIECE_SIDE, FilterType::CatmullRom)
        .into_rgba8();
    let mut piece = RgbaImage::new(PIECE_SIDE, PIECE_SIDE);
    image::imageops::replace(
        &mut piece,
        &fitted,
        i64::from((PIECE_SIDE - fitted.width()) / 2),
        i64::from((PIECE_SIDE - fitted.height()) / 2),
    );
    let mut file = Vec::new();
    piece
        .write_to(&mut Cursor::new(&mut file), ImageFormat::Png)
        .map_err(unusable)?;
    Ok(file)
}

fn middle_of(board: &RgbImage, column: u32, row: u32) -> [f64; 3] {
    let square = board.width() / 8;
    let (inset, across) = (square / 4, (square / 2).max(1));
    let mut sums = [0.; 3];
    for y in 0..across {
        for x in 0..across {
            let pixel = board.get_pixel(column * square + inset + x, row * square + inset + y);
            for (sum, channel) in sums.iter_mut().zip(pixel.0) {
                *sum += f64::from(channel);
            }
        }
    }
    sums.map(|sum| sum / f64::from(across * across))
}

fn lightness([red, green, blue]: [f64; 3]) -> f64 {
    0.299 * red + 0.587 * green + 0.114 * blue
}

fn squares(board: &RgbImage) -> PictureSquares {
    let middles: Vec<Vec<[f64; 3]>> = (0..8)
        .map(|row| (0..8).map(|column| middle_of(board, column, row)).collect())
        .collect();
    let mean = |dark: usize| {
        let mut sums = [0.; 3];
        for (row, middles) in middles.iter().enumerate() {
            for (column, middle) in middles.iter().enumerate() {
                if (row + column) % 2 == dark {
                    for (sum, channel) in sums.iter_mut().zip(middle) {
                        *sum += channel / 32.;
                    }
                }
            }
        }
        sums
    };
    let (light, dark) = (mean(0), mean(1));
    let apart = lightness(light) - lightness(dark);
    let mut neighbours = (0u32, 0u32);
    for (row, middles) in middles.iter().enumerate() {
        for (column, pair) in middles.windows(2).enumerate() {
            let difference = lightness(pair[0]) - lightness(pair[1]);
            let expected = if (row + column) % 2 == 0 {
                apart
            } else {
                -apart
            };
            neighbours.0 += u32::from(difference * expected > 0.);
            neighbours.1 += 1;
        }
    }
    let hex = |colour: [f64; 3]| {
        let [red, green, blue] = colour.map(|channel| channel.round() as u8);
        format!("#{red:02x}{green:02x}{blue:02x}")
    };
    PictureSquares {
        light: hex(light),
        dark: hex(dark),
        drawn: apart.abs() >= SQUARES_APART
            && f64::from(neighbours.0) >= NEIGHBOURS_APART * f64::from(neighbours.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_host::QUIET;

    fn checkered(side: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(side, side, |x, y| {
            if (x * 8 / side + y * 8 / side) % 2 == 0 {
                image::Rgb([230, 220, 200])
            } else {
                image::Rgb([90, 60, 40])
            }
        }))
    }

    fn saved(folder: &Path, name: &str, picture: &DynamicImage) -> PathBuf {
        let path = folder.join(name);
        picture.save(&path).unwrap();
        path
    }

    fn bytes(picture: &OwnPicture) -> DynamicImage {
        image::load_from_memory(&STANDARD.decode(&picture.base64).unwrap()).unwrap()
    }

    #[test]
    fn a_board_picture_says_whether_it_has_squares_of_its_own() {
        let folder = tempfile::tempdir().unwrap();
        let board = saved(folder.path(), "board.png", &checkered(400));
        let kept = add(folder.path(), &board, OwnPictureOf::Board).unwrap();
        let squares = kept.squares.clone().unwrap();
        assert!(squares.drawn);
        let red = u8::from_str_radix(&squares.light[1..3], 16).unwrap();
        assert!(red.abs_diff(230) <= 2, "{}", squares.light);

        let wood = DynamicImage::ImageRgb8(RgbImage::from_fn(600, 300, |x, _| {
            image::Rgb([150 + (x % 40) as u8, 100, 60])
        }));
        let wood = saved(folder.path(), "wood.jpg", &wood);
        let kept = add(folder.path(), &wood, OwnPictureOf::Board).unwrap();
        assert!(!kept.squares.clone().unwrap().drawn);
        let shown = bytes(&kept);
        assert_eq!((shown.width(), shown.height()), (BOARD_SIDE, BOARD_SIDE));
    }

    #[test]
    fn a_piece_keeps_its_shape_and_its_clear_background() {
        let folder = tempfile::tempdir().unwrap();
        let tall = RgbaImage::from_pixel(50, 100, image::Rgba([200, 0, 0, 255]));
        let tall = saved(folder.path(), "tall.png", &DynamicImage::ImageRgba8(tall));
        let piece = bytes(&add(folder.path(), &tall, OwnPictureOf::Piece).unwrap()).into_rgba8();
        assert_eq!(piece.dimensions(), (PIECE_SIDE, PIECE_SIDE));
        assert_eq!(piece.get_pixel(10, 256).0[3], 0);
        assert_eq!(piece.get_pixel(256, 256).0, [200, 0, 0, 255]);
    }

    #[test]
    fn a_drawing_never_reads_another_file() {
        let folder = tempfile::tempdir().unwrap();
        let secret = saved(folder.path(), "secret.png", &checkered(80));
        let svg = folder.path().join("piece.svg");
        std::fs::write(
            &svg,
            format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'>\
                 <rect width='5' height='10' fill='#00f'/>\
                 <image href='{}' x='5' width='5' height='10'/></svg>",
                secret.display()
            ),
        )
        .unwrap();
        let piece = bytes(&add(folder.path(), &svg, OwnPictureOf::Piece).unwrap()).into_rgba8();
        assert_eq!(piece.get_pixel(100, 256).0, [0, 0, 255, 255]);
        assert_eq!(piece.get_pixel(400, 256).0[3], 0);
    }

    #[test]
    fn a_file_that_is_no_picture_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["not.png", "not.svg"] {
            let path = folder.path().join(name);
            std::fs::write(&path, "hello").unwrap();
            let refused = add(folder.path(), &path, OwnPictureOf::Piece).unwrap_err();
            assert_eq!(refused.said, said::THAT_PICTURE_COULD_NOT_BE_USED, "{name}");
        }
        assert!(!dir(folder.path()).exists());
    }

    #[test]
    fn pictures_in_use_are_kept_and_others_go_after_a_day() {
        let folder = tempfile::tempdir().unwrap();
        let red = DynamicImage::ImageRgb8(RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 0])));
        let red = saved(folder.path(), "red.png", &red);
        let piece = add(folder.path(), &red, OwnPictureOf::Piece).unwrap();
        let board = add(folder.path(), &red, OwnPictureOf::Board).unwrap();
        let used = BTreeSet::from([board.id.clone()]);
        let files = || std::fs::read_dir(dir(folder.path())).unwrap().count();
        let now = SystemTime::now();
        let kept_now = kept(&QUIET, folder.path(), &used, now);
        assert_eq!(kept_now, std::slice::from_ref(&board));
        assert_eq!(files(), 2);
        let later = now + UNUSED_KEPT_FOR * 2;
        assert_eq!(kept(&QUIET, folder.path(), &used, later), [board]);
        assert_eq!(files(), 1);
        assert_ne!(piece.id, used.into_iter().next().unwrap());
    }
}
