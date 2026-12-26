use gif::{DisposalMethod, Encoder, Frame, Repeat};
use image::math::Rect;
use image::{Rgba, RgbaImage, imageops};
use kchess_ui::text;

const QUANTIZER_SPEED: i32 = 10;
const UNCHANGED: Rgba<u8> = Rgba([0; 4]);

pub(super) struct Animation {
    encoder: Encoder<Vec<u8>>,
    showing: Option<RgbaImage>,
}

impl Animation {
    pub(super) fn new(width: u32, height: u32) -> Result<Self, String> {
        let mut encoder = Encoder::new(Vec::new(), coordinate(width)?, coordinate(height)?, &[])
            .map_err(unmade)?;
        encoder.set_repeat(Repeat::Infinite).map_err(unmade)?;
        Ok(Self {
            encoder,
            showing: None,
        })
    }

    pub(super) fn show(&mut self, drawn: RgbaImage, hundredths: u16) -> Result<(), String> {
        let mut frame = match &self.showing {
            None => encoded(&drawn)?,
            Some(showing) => changes(showing, &drawn)?,
        };
        frame.delay = hundredths;
        frame.dispose = DisposalMethod::Keep;
        self.encoder.write_frame(&frame).map_err(unmade)?;
        self.showing = Some(drawn);
        Ok(())
    }

    pub(super) fn finish(self) -> Result<Vec<u8>, String> {
        self.encoder.into_inner().map_err(unmade)
    }
}

fn unmade<Cause>(_: Cause) -> String {
    text::board::THE_IMAGE_COULD_NOT_BE_MADE.into()
}

fn coordinate(pixels: u32) -> Result<u16, String> {
    u16::try_from(pixels).map_err(unmade)
}

fn changes(showing: &RgbaImage, drawn: &RgbaImage) -> Result<Frame<'static>, String> {
    let area = changed_area(showing, drawn);
    let mut part = imageops::crop_imm(drawn, area.x, area.y, area.width, area.height).to_image();
    for (x, y, pixel) in part.enumerate_pixels_mut() {
        if showing.get_pixel(area.x + x, area.y + y) == pixel {
            *pixel = UNCHANGED;
        }
    }
    Ok(Frame {
        left: coordinate(area.x)?,
        top: coordinate(area.y)?,
        ..encoded(&part)?
    })
}

fn changed_area(showing: &RgbaImage, drawn: &RgbaImage) -> Rect {
    let one_unchanged_pixel = Rect {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
    };
    drawn
        .enumerate_pixels()
        .zip(showing.pixels())
        .filter(|((_, _, now), before)| now != before)
        .map(|((x, y, _), _)| (x, y, x, y))
        .reduce(|(left, top, right, bottom), (x, y, _, _)| {
            (left.min(x), top.min(y), right.max(x), bottom.max(y))
        })
        .map_or(one_unchanged_pixel, |(left, top, right, bottom)| Rect {
            x: left,
            y: top,
            width: right - left + 1,
            height: bottom - top + 1,
        })
}

fn encoded(part: &RgbaImage) -> Result<Frame<'static>, String> {
    let (width, height) = (coordinate(part.width())?, coordinate(part.height())?);
    let mut frame =
        Frame::from_rgba_speed(width, height, &mut part.as_raw().clone(), QUANTIZER_SPEED);
    keep_changes_visible(&mut frame, part);
    Ok(frame)
}

fn keep_changes_visible(frame: &mut Frame, part: &RgbaImage) {
    let (Some(transparent), Some(palette)) = (frame.transparent, &frame.palette) else {
        return;
    };
    for (index, pixel) in frame.buffer.to_mut().iter_mut().zip(part.pixels()) {
        if *index == transparent && *pixel != UNCHANGED {
            *index = nearest_visible(palette, transparent, *pixel);
        }
    }
}

fn nearest_visible(palette: &[u8], transparent: u8, pixel: Rgba<u8>) -> u8 {
    (0..=u8::MAX)
        .zip(palette.as_chunks::<3>().0)
        .filter(|(index, _)| *index != transparent)
        .min_by_key(|(_, color)| {
            color
                .iter()
                .zip(pixel.0)
                .map(|(shown, drawn)| u32::from(shown.abs_diff(drawn)).pow(2))
                .sum::<u32>()
        })
        .map_or(transparent, |(index, _)| index)
}

#[cfg(test)]
mod tests;
