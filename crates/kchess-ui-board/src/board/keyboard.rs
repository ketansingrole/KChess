use kchess_ui::text;

use super::premove::PremoveRules;
use shakmaty::{Color, File, Piece, Rank, Role, Square};

pub(super) const CONTEXT: &str = kchess_ui::keys::BOARD_CONTEXT;

const PROMOTION: [(Role, kchess_ui::text::Message); 5] = [
    (Role::Queen, text::board::QUEEN),
    (Role::Knight, text::board::KNIGHT),
    (Role::Rook, text::board::ROOK),
    (Role::Bishop, text::board::BISHOP),
    (Role::King, text::board::KING),
];

pub(super) fn promotions(rules: PremoveRules) -> &'static [(Role, kchess_ui::text::Message)] {
    if rules == PremoveRules::Antichess {
        &PROMOTION
    } else {
        &PROMOTION[..4]
    }
}

pub(super) fn step(square: Square, orientation: Color, key: &str) -> Option<Square> {
    let (file, rank) = match key {
        "up" => (0, 1),
        "down" => (0, -1),
        "left" => (-1, 0),
        "right" => (1, 0),
        _ => return None,
    };
    let (file, rank) = match orientation {
        Color::White => (file, rank),
        Color::Black => (-file, -rank),
    };
    let file = i32::from(square.file()) + file;
    let rank = i32::from(square.rank()) + rank;
    if !(0..8).contains(&file) || !(0..8).contains(&rank) {
        return Some(square);
    }
    Some(Square::from_coords(
        File::new(file as u32),
        Rank::new(rank as u32),
    ))
}

pub(super) fn start(orientation: Color, last_move: Option<(Square, Square)>) -> Square {
    match (last_move, orientation) {
        (Some((_, to)), _) => to,
        (None, Color::White) => Square::E2,
        (None, Color::Black) => Square::E7,
    }
}

pub(super) fn square_name(
    square: Square,
    piece: Option<Piece>,
    blindfold: bool,
    target: bool,
) -> String {
    let mut name = square.to_string();
    if !blindfold {
        name.push_str(", ");
        match piece {
            Some(piece) => {
                name.push_str(if piece.color == Color::White {
                    text::board::WHITE.as_str()
                } else {
                    text::board::BLACK.as_str()
                });
                name.push_str(
                    text::piece_named(kchess_domain::material::name(piece.role)).as_str(),
                );
            }
            None => name.push_str("empty"),
        }
    }
    if target {
        name.push_str(text::board::LEGAL_MOVE.as_str());
    }
    name
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PromotionKey {
    Highlight(usize),
    Pick(Role),
    Cancel,
}

pub(super) fn promotion_key(
    choices: &[(Role, kchess_ui::text::Message)],
    highlighted: usize,
    key: &str,
) -> Option<PromotionKey> {
    let count = choices.len();
    let highlighted = highlighted % count;
    Some(match key {
        "left" | "up" => PromotionKey::Highlight((highlighted + count - 1) % count),
        "right" | "down" => PromotionKey::Highlight((highlighted + 1) % count),
        "enter" | "space" => PromotionKey::Pick(choices[highlighted].0),
        "q" => PromotionKey::Pick(Role::Queen),
        "r" => PromotionKey::Pick(Role::Rook),
        "b" => PromotionKey::Pick(Role::Bishop),
        "n" => PromotionKey::Pick(Role::Knight),
        "k" if choices.iter().any(|(role, _)| *role == Role::King) => {
            PromotionKey::Pick(Role::King)
        }
        "escape" => PromotionKey::Cancel,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_antichess_offers_a_king() {
        let picked = |rules| {
            matches!(
                promotion_key(promotions(rules), 0, "k"),
                Some(PromotionKey::Pick(Role::King))
            )
        };
        assert!(picked(PremoveRules::Antichess));
        assert!(!picked(PremoveRules::Standard));
        assert!(!picked(PremoveRules::Unrestricted));
    }
}
