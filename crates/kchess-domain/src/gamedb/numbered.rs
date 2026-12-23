use shakmaty::variant::VariantPosition;
use shakmaty::{Bitboard, CastlingSide, Chess, Color, Move, Position, Rank, Role, Square, attacks};

const PROMOTIONS: [Role; 4] = [Role::Knight, Role::Bishop, Role::Rook, Role::Queen];

struct Turn<'a> {
    pos: &'a Chess,
    us: Color,
    king: Square,
    pinned: Bitboard,
}

fn forward(square: Square, color: Color) -> Option<Square> {
    square.offset(color.fold_wb(8, -8))
}

impl Turn<'_> {
    fn of(pos: &Chess) -> Option<Turn<'_>> {
        if pos.is_check() || pos.pseudo_legal_ep_square().is_some() {
            return None;
        }
        let us = pos.turn();
        let board = pos.board();
        let king = board.king_of(us)?;
        let lines = (attacks::rook_attacks(king, Bitboard::EMPTY) & board.rooks_and_queens())
            | (attacks::bishop_attacks(king, Bitboard::EMPTY) & board.bishops_and_queens());
        let mut pinned = Bitboard::EMPTY;
        for pinner in lines & board.by_color(!us) {
            let between = attacks::between(king, pinner) & board.occupied();
            if between.count() == 1 {
                pinned |= between & board.by_color(us);
            }
        }
        Some(Turn {
            pos,
            us,
            king,
            pinned,
        })
    }

    fn pawn_targets(&self, from: Square) -> Bitboard {
        let board = self.pos.board();
        let mut targets = attacks::pawn_attacks(self.us, from) & board.by_color(!self.us);
        let empty = !board.occupied();
        if let Some(one) = forward(from, self.us).filter(|to| empty.contains(*to)) {
            targets.add(one);
            if from.rank() == self.us.fold_wb(Rank::Second, Rank::Seventh) {
                targets.extend(forward(one, self.us).filter(|to| empty.contains(*to)));
            }
        }
        targets
    }

    fn king_targets(&self) -> Bitboard {
        let board = self.pos.board();
        let without = board.occupied().without(self.king);
        (attacks::king_attacks(self.king) & !board.by_color(self.us))
            .into_iter()
            .filter(|to| board.attacks_to(*to, !self.us, without).is_empty())
            .collect()
    }

    fn targets(&self, from: Square, role: Role) -> Bitboard {
        let board = self.pos.board();
        let targets = match role {
            Role::Pawn => self.pawn_targets(from),
            Role::King => return self.king_targets(),
            _ => board.attacks_from(from) & !board.by_color(self.us),
        };
        if self.pinned.contains(from) {
            targets & attacks::ray(self.king, from)
        } else {
            targets
        }
    }

    fn king_moves(&self, targets: Bitboard) -> Vec<Move> {
        let castles = CastlingSide::ALL
            .into_iter()
            .flat_map(|side| self.pos.castling_moves(side));
        let mut moves: Vec<Move> = targets
            .into_iter()
            .map(|to| self.plain(Role::King, self.king, to, None))
            .chain(castles)
            .collect();
        moves.sort_unstable_by_key(super::order_key);
        moves
    }

    fn plain(&self, role: Role, from: Square, to: Square, promotion: Option<Role>) -> Move {
        Move::Normal {
            role,
            from,
            capture: self.pos.board().role_at(to),
            to,
            promotion,
        }
    }

    fn number_of(&self, m: &Move) -> Option<usize> {
        let board = self.pos.board();
        let wanted = m.from()?;
        let mut before = 0;
        for from in board.by_color(self.us) {
            let role = board.role_at(from)?;
            let targets = self.targets(from, role);
            if role == Role::King {
                let moves = self.king_moves(targets);
                if from == wanted {
                    return Some(before + moves.iter().position(|legal| legal == m)?);
                }
                before += moves.len();
                continue;
            }
            let promotes =
                role == Role::Pawn && from.rank() == self.us.fold_wb(Rank::Seventh, Rank::Second);
            let ways = if promotes { PROMOTIONS.len() } else { 1 };
            if from == wanted {
                let to = targets.into_iter().position(|to| to == m.to())?;
                let way = match m.promotion() {
                    Some(role) => PROMOTIONS.iter().position(|one| *one == role)?,
                    None => 0,
                };
                return Some(before + to * ways + way);
            }
            before += targets.count() * ways;
        }
        None
    }

    fn numbered(&self, mut index: usize) -> Option<Move> {
        let board = self.pos.board();
        for from in board.by_color(self.us) {
            let role = board.role_at(from)?;
            let targets = self.targets(from, role);
            if role == Role::King {
                let moves = self.king_moves(targets);
                if let Some(m) = moves.get(index) {
                    return Some(*m);
                }
                index -= moves.len();
                continue;
            }
            let promotes =
                role == Role::Pawn && from.rank() == self.us.fold_wb(Rank::Seventh, Rank::Second);
            let ways = if promotes { PROMOTIONS.len() } else { 1 };
            let moves = targets.count() * ways;
            if index < moves {
                let to = targets.into_iter().nth(index / ways)?;
                let promotion = promotes.then(|| PROMOTIONS[index % ways]);
                return Some(self.plain(role, from, to, promotion));
            }
            index -= moves;
        }
        None
    }
}

pub(super) fn number_of(pos: &VariantPosition, m: &Move) -> Option<usize> {
    if let VariantPosition::Chess(chess) = pos
        && let Some(turn) = Turn::of(chess)
    {
        return turn.number_of(m);
    }
    super::ordered_moves(pos)
        .iter()
        .position(|legal| legal == m)
}

pub(super) fn numbered_move(pos: &VariantPosition, byte: u8) -> Option<Move> {
    let index = usize::from(byte);
    if let VariantPosition::Chess(chess) = pos
        && let Some(turn) = Turn::of(chess)
    {
        return turn.numbered(index);
    }
    let mut moves = pos.legal_moves();
    if index >= moves.len() {
        return None;
    }
    moves.select_nth_unstable_by_key(index, super::order_key);
    Some(moves[index])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules;
    use kchess_testkit::random;
    use shakmaty::variant::Variant;

    fn each_number_names_its_move(pos: &VariantPosition) {
        let moves = super::super::ordered_moves(pos);
        for (number, m) in moves.iter().enumerate() {
            assert_eq!(number_of(pos, m), Some(number), "{m:?} in {pos:?}");
        }
        for byte in 0..=u8::MAX {
            assert_eq!(
                numbered_move(pos, byte),
                moves.get(usize::from(byte)).copied(),
                "{byte} in {pos:?}"
            );
        }
    }

    #[test]
    fn a_number_names_the_same_move_as_the_sorted_list() {
        for fen in [
            "r3k2r/pPpp1ppp/8/8/8/8/PPPP1PPP/R3K2R w KQkq - 0 1",
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            "r3k2r/8/8/8/8/8/2p3p1/R3K2R b KQkq - 0 1",
            "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
            "rnbqkbnr/ppp1p1pp/8/3pPp2/8/8/PPPP1PPP/RNBQKBNR w KQkq f6 0 3",
            "4k3/8/8/1b5q/8/3P1N2/4K3/8 w - - 0 1",
            "3rk3/8/8/b7/8/2N5/3P4/3K4 w - - 0 1",
            "1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1",
        ] {
            each_number_names_its_move(&rules::standard_from_fen(fen).unwrap());
        }
    }

    #[test]
    fn numbers_name_the_same_moves_through_random_games() {
        random::check(60, |rng| {
            for variant in [Variant::Chess, Variant::Atomic] {
                let mut pos = rules::default_position(variant);
                for _ in 0..160 {
                    each_number_names_its_move(&pos);
                    let moves = pos.legal_moves();
                    let Some(m) = rng.pick(&moves) else { break };
                    pos.play_unchecked(*m);
                }
            }
        });
    }
}
