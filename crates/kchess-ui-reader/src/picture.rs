use std::sync::LazyLock;

pub use kchess_recognise::{Area, Recognised, Refusal, find_boards};
use kchess_recognise::{PieceSet, Recogniser};
use shakmaty::{Color, Piece, Role};

use kchess_ui_board::board::looks;

static RECOGNISER: LazyLock<Recogniser> = LazyLock::new(|| {
    let sets = looks::piece_sets()
        .iter()
        .map(|set| PieceSet {
            pieces: Color::ALL
                .into_iter()
                .flat_map(|color| Role::ALL.into_iter().map(move |role| Piece { color, role }))
                .filter_map(|piece| {
                    kchess_ui_board::assets::shared(&looks::piece_path(&set.id, piece))
                        .map(|svg| (piece, svg.into_owned()))
                })
                .collect(),
        })
        .collect();
    Recogniser::new(sets)
});

pub fn read_board_picture(bytes: &[u8]) -> Result<Recognised, Refusal> {
    RECOGNISER.read(bytes)
}

pub(crate) fn read_board_image(image: &image::DynamicImage) -> Result<Recognised, Refusal> {
    RECOGNISER.read_image(image)
}

pub fn is_picture_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

#[cfg(test)]
#[path = "picture/tests/corpus.rs"]
mod corpus;

#[cfg(test)]
mod tests {
    use super::corpus::{CHANGES, Case, Change, run_all, table};

    const READ_LESS_WELL: [&str; 5] = ["maple2", "horsey", "canvas", "blue-marble", "newspaper"];

    fn cases(sizes: &[u32], changes: &[Change], per: u64) -> Vec<Case> {
        let mut cases = Vec::new();
        let mut seed = 0;
        for set in kchess_ui_board::board::looks::piece_sets() {
            for board in kchess_ui_board::board::looks::boards() {
                for &size in sizes {
                    for &change in changes {
                        for _ in 0..per {
                            seed += 1;
                            cases.push(Case {
                                set: set.id.clone(),
                                board: board.id.clone(),
                                size,
                                change,
                                seed,
                            });
                        }
                    }
                }
            }
        }
        cases
    }

    fn assert_reads_well(outcomes: &[super::corpus::Outcome]) {
        let outcomes: Vec<_> = outcomes
            .iter()
            .filter(|outcome| !READ_LESS_WELL.contains(&outcome.case.board.as_str()))
            .collect();
        assert!(
            outcomes.iter().all(|outcome| outcome.found),
            "a board was not found"
        );
        for set in kchess_ui_board::board::looks::piece_sets() {
            let of_set: Vec<_> = outcomes.iter().filter(|o| o.case.set == set.id).collect();
            let right: usize = of_set.iter().map(|o| o.squares_right).sum();
            let share = right as f64 / (64 * of_set.len()).max(1) as f64;
            assert!(share >= 0.99, "{}: {:.2}% of squares", set.id, share * 100.);
        }
        let right = outcomes.iter().filter(|o| o.position_right).count();
        let share = right as f64 / outcomes.len() as f64;
        assert!(share >= 0.95, "{:.1}% of positions", share * 100.);
    }

    #[test]
    fn an_exported_picture_is_read() {
        let options = kchess_ui_board::game_image::ImageOptions {
            setup: kchess_domain::variant::Setup::standard(),
            moves: Vec::new(),
            orientation: shakmaty::Color::Black,
            board_theme: "brown".into(),
            piece_set: "cburnett".into(),
            white: String::new(),
            black: String::new(),
            size: 320,
        };
        let png = kchess_ui_board::game_image::position_png(&options, 0).unwrap();
        let read = super::read_board_picture(&png).unwrap();
        assert_eq!(
            read.fen,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        );
        assert!(!read.white_at_bottom);
        assert_eq!(
            super::read_board_picture(b"no"),
            Err(super::Refusal::Unreadable)
        );
        assert!(super::is_picture_file(std::path::Path::new("board.PNG")));
        assert!(super::is_picture_file(std::path::Path::new("a/b.jpeg")));
        assert!(!super::is_picture_file(std::path::Path::new("game.pgn")));
    }

    #[test]
    fn every_set_and_every_board_is_read() {
        let boards = kchess_ui_board::board::looks::boards().len();
        let outcomes = run_all(
            cases(&[240], &[Change::None], 1)
                .into_iter()
                .enumerate()
                .filter(|(at, case)| {
                    (at / boards + at % boards).is_multiple_of(3)
                        && !READ_LESS_WELL.contains(&case.board.as_str())
                })
                .map(|(at, case)| Case {
                    size: [240, 400, 640][at / 3 % 3],
                    change: CHANGES[at / 3 % CHANGES.len()],
                    ..case
                })
                .collect(),
        );
        assert_reads_well(&outcomes);
    }

    #[test]
    #[ignore = "a long measurement"]
    fn sweep() {
        let started = std::time::Instant::now();
        let only = kchess_host::env::var("KCHESS_RECOGNISE_SET");
        let case = kchess_host::env::var("KCHESS_RECOGNISE_CASE");
        let outcomes = run_all(
            cases(&[240, 400, 640], &CHANGES, 1)
                .into_iter()
                .filter(|case| only.as_ref().is_none_or(|set| *set == case.set))
                .filter(|it| {
                    case.as_ref()
                        .is_none_or(|seed| *seed == it.seed.to_string())
                })
                .collect(),
        );
        eprintln!("{} pictures in {:?}", outcomes.len(), started.elapsed());
        eprintln!("{}", table(&outcomes, "set", |case| case.set.clone()));
        eprintln!("{}", table(&outcomes, "board", |case| case.board.clone()));
        eprintln!("{}", table(&outcomes, "size", |case| case.size.to_string()));
        eprintln!(
            "{}",
            table(&outcomes, "change", |case| format!("{:?}", case.change))
        );
        eprintln!("{}", table(&outcomes, "all", |_| "all".into()));
        if only.is_none() && case.is_none() {
            assert_reads_well(&outcomes);
        }
    }

    #[test]
    #[ignore = "reads files named in KCHESS_RECOGNISE_FILES"]
    fn read_files() {
        let files = kchess_host::env::var("KCHESS_RECOGNISE_FILES").unwrap_or_default();
        for path in files.split(':').filter(|path| !path.is_empty()) {
            let bytes = std::fs::read(path).unwrap();
            match super::read_board_picture(&bytes) {
                Ok(read) => println!("{path}\t{}\tdoubtful {:?}", read.fen, read.doubtful),
                Err(refusal) => println!("{path}\trefused: {refusal}"),
            }
        }
    }
}
