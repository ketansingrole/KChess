use kchess_ui::text;
use std::path::Path;
use std::sync::Arc;

use image::{DynamicImage, Frame};

pub use kchess_books::{Book, Refusal};

use crate::picture::{Area, Recognised, find_boards, read_board_image};

const MAX_BOOK_FILE: u64 = 512 * 1024 * 1024;
const SHOWN_PER_POINT: f32 = 2.5;
const READ_PER_POINT: f32 = 4.;
const AROUND_DIAGRAM: f32 = 0.12;

pub fn open(path: &Path) -> Result<Book, String> {
    let size = std::fs::metadata(path)
        .map_err(|error| text::reader::that_file_could_not_be_read(&error))?
        .len();
    if size > MAX_BOOK_FILE {
        return Err(text::reader::THAT_FILE_IS_TOO_LARGE_TO.into());
    }
    let bytes =
        std::fs::read(path).map_err(|error| text::reader::that_file_could_not_be_read(&error))?;
    Book::open(bytes).map_err(|refusal| refusal.to_string())
}

#[derive(Clone)]
pub struct DrawnPage {
    pub index: usize,
    pub image: Arc<gpui_kit::RenderImage>,
    pub width: u32,
    pub height: u32,
    pub diagrams: Option<Vec<Area>>,
}

pub fn draw_page(book: &Book, index: usize) -> Option<DrawnPage> {
    let (width, _) = book.page_size(index)?;
    let page = book.render(index, (width * SHOWN_PER_POINT).round() as u32)?;
    let (width, height) = (page.width(), page.height());
    Some(DrawnPage {
        index,
        image: shown(page),
        width,
        height,
        diagrams: None,
    })
}

pub fn find_diagrams(page: &DrawnPage) -> Vec<Area> {
    let Some(shown) = page.image.as_bytes(0) else {
        return Vec::new();
    };
    let mut pixels = shown.to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    image::RgbaImage::from_raw(page.width, page.height, pixels).map_or_else(Vec::new, |page| {
        find_boards(&DynamicImage::ImageRgba8(page))
    })
}

fn shown(mut page: image::RgbaImage) -> Arc<gpui_kit::RenderImage> {
    for pixel in page.as_chunks_mut::<4>().0 {
        gpui_kit::swap_rgba_pa_to_bgra(pixel);
    }
    Arc::new(gpui_kit::RenderImage::new(vec![Frame::new(page)]))
}

pub enum Cover {
    Drawn(Arc<gpui_kit::RenderImage>),
    Missing,
    Unreadable,
}

pub fn cover(path: &Path, width: u32) -> Cover {
    if std::fs::metadata(path).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) {
        return Cover::Missing;
    }
    open(path)
        .ok()
        .and_then(|book| book.render(0, width))
        .map_or(Cover::Unreadable, |page| Cover::Drawn(shown(page)))
}

pub fn read_diagram(
    book: &Book,
    page: &DrawnPage,
    area: Area,
) -> Result<Recognised, crate::picture::Refusal> {
    let unread = crate::picture::Refusal::NoBoard;
    let (width, _) = book.page_size(page.index).ok_or(unread)?;
    let pixels = book
        .render(page.index, (width * READ_PER_POINT).round() as u32)
        .ok_or(unread)?;
    let scale = pixels.width() as f32 / page.width.max(1) as f32;
    let at = |value: u32| (value as f32 * scale).round() as u32;
    let area = Area {
        x: at(area.x),
        y: at(area.y),
        width: at(area.width),
        height: at(area.height),
    };
    let around = area.grown(AROUND_DIAGRAM, pixels.width(), pixels.height());
    let cut = image::imageops::crop_imm(&pixels, around.x, around.y, around.width, around.height)
        .to_image();
    read_board_image(&DynamicImage::ImageRgba8(cut))
}
