pub mod history;
pub mod low_time;
pub mod new_game;
pub mod played;
pub mod puzzle;
pub mod session;
pub mod surface;
pub mod tree;
pub mod view;

pub const CLOCKS: &[(&str, Option<(f64, f64)>)] = &[
    ("∞", None),
    ("3+2", Some((3., 2.))),
    ("5+0", Some((5., 0.))),
    ("5+3", Some((5., 3.))),
    ("10+0", Some((10., 0.))),
    ("10+5", Some((10., 5.))),
    ("15+10", Some((15., 10.))),
    ("30+0", Some((30., 0.))),
    ("60+30", Some((60., 30.))),
    ("90+30", Some((90., 30.))),
];

pub const STANDARD_FEN: &str = kchess_domain::rules::INITIAL_FEN;

use kchess_domain::variant::{Setup, Variant};
use kchess_ui::text;

pub use kchess_domain::variant::{pgn_analysable, pgn_variant};

pub use kchess_domain::links::{
    BroadcastLink, GameLink, broadcast_link, game_link, is_username, pgn_orientation, profile_link,
    study_link,
};

pub fn drawn<T>(draw: Result<T, String>) -> Option<T> {
    draw.map_err(|cause| crate::log::write(kchess_contracts::Level::Warn, "random", &cause))
        .ok()
}

pub fn setup_pgn(setup: &Setup, moves: &[String], headers: &[(&str, &str)]) -> Option<String> {
    kchess_domain::pgn::setup_pgn(setup.variant, &setup.fen, moves, headers).ok()
}

use kchess_domain::training::openings::{self, OpeningName};

pub fn opening_at<S: AsRef<str>>(setup: &Setup, moves: &[S], ply: usize) -> Option<OpeningName> {
    openings::opening_at(setup.variant.as_str(), &setup.fen, moves, ply as f64)
}

pub fn game_date(millis: f64) -> String {
    crate::dates::local_format(millis, kchess_ui::locale::Form::Date)
}

pub use kchess_domain::rules::chess960_fen as chess960;

pub fn position_problem(fen: &str) -> Option<kchess_contracts::said::Said> {
    kchess_domain::position::fen_problem(fen).map(|problem| problem.message())
}

pub use kchess_contracts::types::OpeningChoice;

pub fn setup_problem(variant: Variant, fen: &str) -> Option<kchess_contracts::said::Said> {
    if variant == Variant::Standard
        && let Some(problem) = position_problem(fen)
    {
        return Some(problem);
    }
    kchess_domain::rules::setup_start(variant, fen)
        .is_none()
        .then(|| text::board::THAT_FEN_IS_NOT_A_LEGAL.into())
}

pub fn setup_from_fen(fen: &str) -> Setup {
    Setup {
        variant: if chess960_castling(fen) {
            Variant::Chess960
        } else {
            Variant::Standard
        },
        fen: fen.to_string(),
    }
}

fn chess960_castling(fen: &str) -> bool {
    use shakmaty::{CastlingSide, Color, Position as _, Square};
    let Some(position) = kchess_domain::rules::standard_from_fen(fen) else {
        return false;
    };
    let castles = position.castles();
    [Color::White, Color::Black].into_iter().any(|color| {
        let (king, a, h) = match color {
            Color::White => (Square::E1, Square::A1, Square::H1),
            Color::Black => (Square::E8, Square::A8, Square::H8),
        };
        let rooks = [(CastlingSide::QueenSide, a), (CastlingSide::KingSide, h)];
        let any = rooks
            .iter()
            .any(|(side, _)| castles.rook(color, *side).is_some());
        any && (position.board().king_of(color) != Some(king)
            || rooks.iter().any(|(side, usual)| {
                castles
                    .rook(color, *side)
                    .is_some_and(|rook| rook != *usual)
            }))
    })
}

pub fn variant_label(key: &str) -> &str {
    Variant::from_key(key).map_or(key, |variant| text::variant_named(variant).as_str())
}

pub fn setup_label(setup: &Setup) -> Option<&'static str> {
    if setup.variant == Variant::Standard {
        (setup.fen != STANDARD_FEN).then_some(text::board::FROM_POSITION.as_str())
    } else {
        Some(text::variant_named(setup.variant).as_str())
    }
}

#[cfg(test)]
mod setup_tests {
    use super::setup_from_fen;

    #[test]
    fn a_position_castling_from_unusual_squares_is_chess960() {
        use kchess_domain::variant::Variant;
        let variant = |fen: &str| setup_from_fen(fen).variant;
        assert_eq!(variant(super::STANDARD_FEN), Variant::Standard);
        assert_eq!(variant("4k3/8/8/8/8/8/8/4K3 w - - 0 1"), Variant::Standard);
        assert_eq!(variant(&super::chess960(0)), Variant::Chess960);
        assert_eq!(
            variant("1rk4r/8/8/8/8/8/8/1RK4R w HBhb - 0 1"),
            Variant::Chess960
        );
        assert_eq!(
            variant("1r5r/2k5/8/8/8/8/2K5/1R5R w - - 0 1"),
            Variant::Standard
        );
    }

    #[test]
    fn the_editor_keeps_a_chess960_position() {
        let pasted = "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1";
        let fen = kchess_domain::editor::EditorSetup::from_fen(pasted)
            .expect("a position")
            .fen();
        assert_eq!(
            setup_from_fen(&fen).variant,
            kchess_domain::variant::Variant::Chess960
        );
    }
}
