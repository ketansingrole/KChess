use kchess_domain::variant::Variant;
use shakmaty::{ByColor, ByRole, RemainingChecks};

pub(crate) fn variant_fen(
    variant: Variant,
    fen: &str,
    pockets: Option<ByColor<ByRole<u8>>>,
    checks: Option<ByColor<RemainingChecks>>,
) -> String {
    let Some(mut setup) = kchess_domain::rules::parse_fen(fen) else {
        return fen.to_string();
    };
    match variant {
        Variant::Crazyhouse => setup.pockets = Some(pockets.unwrap_or_default()),
        Variant::ThreeCheck => setup.remaining_checks = Some(checks.unwrap_or_default()),
        _ => return fen.to_string(),
    }
    kchess_domain::rules::make_setup_fen(&setup)
}

pub(crate) fn castling_pieces(board: &str, key: &str) -> (Option<usize>, Option<usize>) {
    let white = key.chars().all(|c| c.is_ascii_uppercase());
    let row = if white {
        board.split('/').nth(7)
    } else {
        board.split('/').next()
    };
    let mut rank = [None; 8];
    let mut file = 0;
    for c in row.unwrap_or_default().chars() {
        match c.to_digit(10) {
            Some(skip) => file += skip as usize,
            None => {
                if let Some(slot) = rank.get_mut(file) {
                    *slot = Some(c);
                }
                file += 1;
            }
        }
    }
    let (king, rook) = if white { ('K', 'R') } else { ('k', 'r') };
    let king_file = rank.iter().position(|piece| *piece == Some(king));
    let rook_file = king_file.and_then(|king_file| {
        let rooks = (0..8).filter(|file| rank[*file] == Some(rook));
        if key.eq_ignore_ascii_case("k") {
            rooks.filter(|file| *file > king_file).max()
        } else {
            rooks.filter(|file| *file < king_file).min()
        }
    });
    (king_file, rook_file)
}

pub(crate) fn standard_castling_pieces(key: &str) -> (Option<usize>, Option<usize>) {
    (
        Some(4),
        Some(if key.eq_ignore_ascii_case("k") { 7 } else { 0 }),
    )
}

#[cfg(test)]
mod tests {
    use super::castling_pieces;
    use super::standard_castling_pieces;

    #[test]
    fn a_castling_right_names_its_king_and_rook() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR";
        for key in ["K", "Q", "k", "q"] {
            assert_eq!(
                castling_pieces(start, key),
                standard_castling_pieces(key),
                "{key}"
            );
        }
        let shuffled = "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR";
        assert_eq!(castling_pieces(shuffled, "K"), (Some(6), Some(7)));
        assert_eq!(castling_pieces(shuffled, "q"), (Some(6), Some(5)));
        let moved = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBK1BNR";
        assert_ne!(castling_pieces(moved, "Q"), standard_castling_pieces("Q"));
    }
}
