use std::io::Cursor;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use image::AnimationDecoder as _;
use image::codecs::gif::GifDecoder;
use kchess_domain::variant::{Setup, Variant};
use shakmaty::Color;

use super::super::{ImageOptions, game_gif, painter, positions, rgba_image};
use super::*;

const OPERA_GAME: &str = "e2e4 e7e5 g1f3 d7d6 d2d4 c8g4 d4e5 g4f3 d1f3 d6e5 f1c4 g8f6 f3b3 d8e7 \
    b1c3 c7c6 c1g5 b7b5 c3b5 c6b5 c4b5 b8d7 e1c1 a8d8 d1d7 d8d7 h1d1 e7e6 b5d7 f6d7 b3b8 d7b8 d1d8";
const CRAZYHOUSE_GAME: &str = "e2e4 d7d5 e4d5 d8d5 b1c3 d5e5 f1e2 P@d3 c2d3 e5e2 g1e2 B@d7 P@e6 d7e6 \
    Q@d4 g8f6";

fn game(board_theme: &str, setup: Setup, moves: &str) -> ImageOptions {
    ImageOptions {
        setup,
        moves: moves.split_whitespace().map(str::to_string).collect(),
        orientation: Color::White,
        board: crate::board::looks::board(board_theme).clone(),
        pieces: crate::board::looks::Pieces::of_set("cburnett"),
        white: "White".into(),
        black: "Black".into(),
        size: 360,
    }
}

fn drawn(options: &ImageOptions) -> Vec<RgbaImage> {
    let paint = painter(options).unwrap();
    let list = positions(options, options.moves.len()).unwrap();
    assert_eq!(list.len(), options.moves.len() + 1);
    list.iter()
        .map(|shown| rgba_image(paint.draw(shown)).unwrap())
        .collect()
}

fn made(options: &ImageOptions) -> Vec<u8> {
    game_gif(options, 80, &AtomicBool::new(false), |_, _| {}).unwrap()
}

fn seen(gif: &[u8]) -> Vec<image::Frame> {
    GifDecoder::new(Cursor::new(gif))
        .unwrap()
        .into_frames()
        .collect_frames()
        .unwrap()
}

fn encode(frames: &[RgbaImage]) -> Vec<u8> {
    let mut animation = Animation::new(frames[0].width(), frames[0].height()).unwrap();
    for frame in frames {
        animation.show(frame.clone(), 80).unwrap();
    }
    animation.finish().unwrap()
}

fn hundredths(frame: &image::Frame) -> u32 {
    let (milliseconds, whole) = frame.delay().numer_denom_ms();
    milliseconds / whole / 10
}

fn worst_channel(a: Rgba<u8>, b: Rgba<u8>) -> u8 {
    a.0.iter()
        .zip(b.0)
        .map(|(a, b)| a.abs_diff(b))
        .max()
        .unwrap()
}

fn assert_shows(gif: &[u8], drawn: &[RgbaImage], what: &str) {
    const NOTICEABLE: u8 = 32;
    const ANOTHER_PICTURE: u8 = 128;
    let seen = seen(gif);
    assert_eq!(seen.len(), drawn.len(), "{what}");
    for (index, (seen, drawn)) in seen.iter().zip(drawn).enumerate() {
        assert_eq!(seen.buffer().dimensions(), drawn.dimensions());
        let off: Vec<u8> = seen
            .buffer()
            .pixels()
            .zip(drawn.pixels())
            .map(|(seen, drawn)| worst_channel(*seen, *drawn))
            .collect();
        let noticeable = off.iter().filter(|off| **off > NOTICEABLE).count();
        assert!(
            noticeable * 200 <= off.len(),
            "{what}, frame {index}: {noticeable} pixels off"
        );
        assert!(
            off.iter().all(|off| *off <= ANOTHER_PICTURE),
            "{what}, frame {index}: a pixel of another frame shows"
        );
    }
}

#[test]
fn every_frame_shows_the_position_drawn() {
    for board in ["brown", "wood"] {
        for (setup, moves) in [
            (Setup::standard(), OPERA_GAME),
            (Setup::of(Variant::Crazyhouse), CRAZYHOUSE_GAME),
        ] {
            let options = game(board, setup, moves);
            assert_shows(&made(&options), &drawn(&options), board);
        }
    }
}

#[test]
fn a_move_takes_a_fraction_of_a_whole_frame() {
    for board in ["brown", "wood"] {
        let options = game(board, Setup::standard(), OPERA_GAME);
        let whole = encode(&drawn(&options)[..1]).len();
        let per_move = (made(&options).len() - whole) / options.moves.len();
        assert!(per_move * 4 < whole, "{board}: {per_move} of {whole} bytes");
    }
}

#[test]
fn the_game_loops_at_its_pace_and_tells_its_progress() {
    let options = game("brown", Setup::standard(), "e2e4 e7e5 g1f3");
    let told = Mutex::new(Vec::new());
    let gif = game_gif(&options, 80, &AtomicBool::new(false), |done, total| {
        told.lock().unwrap().push((done, total));
    })
    .unwrap();
    let delays: Vec<u32> = seen(&gif).iter().map(hundredths).collect();
    assert_eq!(delays, [160, 80, 80, 300]);
    assert_eq!(*told.lock().unwrap(), [(1, 4), (2, 4), (3, 4), (4, 4)]);
    let decoder = gif::Decoder::new(Cursor::new(&gif)).unwrap();
    assert_eq!(decoder.repeat(), Repeat::Infinite);
}

#[test]
fn a_cancelled_game_stops_at_the_next_frame() {
    let options = game("brown", Setup::standard(), "e2e4 e7e5 g1f3");
    let cancel = AtomicBool::new(false);
    let told = Mutex::new(0);
    let outcome = game_gif(&options, 80, &cancel, |done, _| {
        *told.lock().unwrap() = done;
        cancel.store(done == 2, Ordering::Relaxed);
    });
    assert_eq!(outcome, Err(text::board::CANCELLED.into()));
    assert_eq!(*told.lock().unwrap(), 2);
}

#[test]
fn a_frame_like_the_one_before_keeps_its_time() {
    let options = game("brown", Setup::standard(), "e2e4");
    let [start, moved] = &drawn(&options)[..] else {
        panic!("a start and a move");
    };
    let frames = [start.clone(), start.clone(), moved.clone()];
    let gif = encode(&frames);
    assert_shows(&gif, &frames, "a repeated frame");
    assert!(seen(&gif).iter().all(|frame| hundredths(frame) == 80));
}

#[test]
fn a_changed_black_pixel_never_turns_transparent() {
    let white = RgbaImage::from_pixel(64, 64, Rgba([255; 4]));
    let colourful = RgbaImage::from_fn(64, 64, |x, y| match (x, y) {
        (32, 32) => Rgba([255; 4]),
        _ if (x + y) % 2 == 0 => Rgba([0, 0, 0, 255]),
        _ => Rgba([(x * 4) as u8, (y * 4) as u8, (x + y) as u8, 255]),
    });
    let gif = encode(&[white, colourful.clone()]);
    let last = seen(&gif).pop().unwrap().into_buffer();
    for (seen, drawn) in last.pixels().zip(colourful.pixels()) {
        assert!(worst_channel(*seen, *drawn) < 64, "{seen:?} for {drawn:?}");
    }
}
