use super::*;
use shakmaty::Role;

fn set(name: &str) -> PieceSet {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/gpui/assets/pieces")
        .join(name);
    let pieces = Color::ALL
        .into_iter()
        .flat_map(|color| Role::ALL.into_iter().map(move |role| Piece { color, role }))
        .map(|piece| {
            let color = if piece.color == Color::White {
                'w'
            } else {
                'b'
            };
            let role = piece.role.upper_char();
            let svg = std::fs::read(folder.join(format!("{color}{role}.svg"))).unwrap();
            (piece, svg)
        })
        .collect();
    PieceSet { pieces }
}

fn recogniser() -> &'static Recogniser {
    static RECOGNISER: std::sync::LazyLock<Recogniser> = std::sync::LazyLock::new(|| {
        Recogniser::new(vec![set("cburnett"), set("merida"), set("letter")])
    });
    &RECOGNISER
}

fn picture(
    board: &Board,
    pieces: &PieceSet,
    square: usize,
    white_at_bottom: bool,
    margin: u32,
) -> image::RgbaImage {
    picture_redrawn(
        board,
        pieces,
        square,
        white_at_bottom,
        margin,
        &|_, drawn| drawn,
    )
}

fn picture_redrawn(
    board: &Board,
    pieces: &PieceSet,
    square: usize,
    white_at_bottom: bool,
    margin: u32,
    redraw: &dyn Fn(Piece, Vec<[f32; 4]>) -> Vec<[f32; 4]>,
) -> image::RgbaImage {
    let side = (square * 8) as u32;
    let mut image =
        image::RgbaImage::from_pixel(side + 2 * margin, side + 2 * margin, image::Rgba([255; 4]));
    for row in 0..8u32 {
        for column in 0..8u32 {
            let (file, rank) = if white_at_bottom {
                (column, 7 - row)
            } else {
                (7 - column, row)
            };
            let colour = if (row + column) % 2 == 1 {
                [181, 136, 99, 255]
            } else {
                [240, 217, 181, 255]
            };
            let size = square as u32;
            let (left, top) = (margin + column * size, margin + row * size);
            for y in 0..size {
                for x in 0..size {
                    image.put_pixel(left + x, top + y, image::Rgba(colour));
                }
            }
            let at = Square::from_coords(shakmaty::File::new(file), shakmaty::Rank::new(rank));
            let Some(piece) = board.piece_at(at) else {
                continue;
            };
            let svg = &pieces
                .pieces
                .iter()
                .find(|(drawn, _)| *drawn == piece)
                .unwrap()
                .1;
            let drawn = redraw(piece, draw(svg, square).unwrap());
            for (index, [r, g, b, a]) in drawn.into_iter().enumerate() {
                let (x, y) = (
                    left + (index % square) as u32,
                    top + (index / square) as u32,
                );
                let under = image.get_pixel(x, y).0;
                let over = |c: f32, u: u8| (c + (1. - a / 255.) * f32::from(u)).round() as u8;
                image.put_pixel(
                    x,
                    y,
                    image::Rgba([over(r, under[0]), over(g, under[1]), over(b, under[2]), 255]),
                );
            }
        }
    }
    image
}

fn png(image: &image::RgbaImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    image
        .write_with_encoder(image::codecs::png::PngEncoder::new(&mut bytes))
        .unwrap();
    bytes
}

#[test]
fn a_drawn_position_is_read_from_either_side() {
    let fen = "r1bq1rk1/pp2bppp/2n1pn2/3p4/2PP4/2N1PN2/PP1B1PPP/R2QKB1R w KQ - 0 1";
    let board = fen
        .parse::<shakmaty::fen::Fen>()
        .unwrap()
        .into_setup()
        .board;
    for (name, square, white_at_bottom) in [
        ("cburnett", 50, true),
        ("merida", 40, false),
        ("letter", 64, true),
    ] {
        let pieces = set(name);
        let read = recogniser()
            .read(&png(&picture(&board, &pieces, square, white_at_bottom, 17)))
            .unwrap();
        assert_eq!(read.fen, fen, "{name}");
        assert_eq!(read.white_at_bottom, white_at_bottom, "{name}");
        assert_eq!(read.turn, Color::White);
        assert!(read.doubtful.is_empty(), "{name}: {:?}", read.doubtful);
    }
}

#[test]
#[ignore = "reads book pages kept out of the repository, named in KCHESS_RECOGNISE_PAGES (a:b)"]
fn read_pages() {
    let files = kchess_host::env::var("KCHESS_RECOGNISE_PAGES").unwrap_or_default();
    for path in files.split(':').filter(|path| !path.is_empty()) {
        let page = picture::decode(&std::fs::read(path).unwrap()).unwrap();
        let started = std::time::Instant::now();
        let found = find_boards(&page);
        println!("{path}: {} boards in {:?}", found.len(), started.elapsed());
        for area in found {
            let grown = area.grown(0.12, page.width(), page.height());
            let crop = page.crop_imm(grown.x, grown.y, grown.width, grown.height);
            match recogniser().read_image(&crop) {
                Ok(read) => println!("  {area:?}\t{}\tdoubtful {:?}", read.fen, read.doubtful),
                Err(refusal) => println!("  {area:?}\trefused: {refusal}"),
            }
        }
    }
}
