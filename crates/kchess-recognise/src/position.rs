use shakmaty::{Board, Color, Piece, Role, Square};

use crate::Recognised;

const DOUBTFUL_BEYOND: f32 = 0.45;
const DOUBTFUL_WITHIN_NEXT: f32 = 0.06;
const RULE_MAY_COST: f32 = 0.35;

pub(crate) enum Read {
    Empty {
        doubtful: bool,
    },
    Piece {
        ranked: Vec<(Piece, f32)>,
        doubtful: bool,
    },
}

pub(crate) fn doubtful_ranking(ranked: &[(Piece, f32)]) -> bool {
    match ranked {
        [(_, best), (_, next), ..] => *best > DOUBTFUL_BEYOND || next - best < DOUBTFUL_WITHIN_NEXT,
        [(_, best)] => *best > DOUBTFUL_BEYOND,
        [] => true,
    }
}

struct Placed {
    square: Square,
    ranked: Vec<(Piece, f32)>,
    chosen: usize,
    doubtful: bool,
}

impl Placed {
    fn piece(&self) -> Piece {
        self.ranked[self.chosen].0
    }

    fn chosen_distance(&self) -> f32 {
        self.ranked[self.chosen].1
    }

    fn cost_over_nearest(&self, index: usize) -> f32 {
        self.ranked[index].1 - self.ranked[0].1
    }

    fn mark_doubtful_and_choose_nearest_allowed(&mut self, allowed: impl Fn(Piece) -> bool) {
        self.doubtful = true;
        if let Some(index) = (0..self.ranked.len())
            .filter(|&index| allowed(self.ranked[index].0))
            .find(|&index| self.cost_over_nearest(index) <= RULE_MAY_COST)
        {
            self.chosen = index;
        }
    }
}

const PRINTED_WHITE_BELOW: f32 = 3.;

fn white_at_bottom(reads: &[Read], printed: bool) -> bool {
    let mut lower = 0f32;
    for (index, read) in reads.iter().enumerate() {
        let Read::Piece { ranked, .. } = read else {
            continue;
        };
        let Some((piece, _)) = ranked.first() else {
            continue;
        };
        let weight = match piece.role {
            Role::Pawn => 1.,
            Role::King => 1.5,
            _ => 0.2,
        };
        let down = (index / 8) as f32 - 3.5;
        lower += weight * down * if piece.color == Color::White { 1. } else { -1. };
    }
    lower >= if printed { -PRINTED_WHITE_BELOW } else { 0. }
}

pub(crate) fn assemble(reads: &[Read], printed: bool, numbered: Option<bool>) -> Recognised {
    let white_at_bottom = numbered.unwrap_or_else(|| white_at_bottom(reads, printed));
    let square_of = |index: usize| {
        let (column, row) = ((index % 8) as u32, (index / 8) as u32);
        let (file, rank) = if white_at_bottom {
            (column, 7 - row)
        } else {
            (7 - column, row)
        };
        Square::from_coords(shakmaty::File::new(file), shakmaty::Rank::new(rank))
    };
    let mut doubtful = Vec::new();
    let mut placed: Vec<Placed> = Vec::new();
    for (index, read) in reads.iter().enumerate() {
        match read {
            Read::Empty { doubtful: true } => doubtful.push(square_of(index)),
            Read::Empty { doubtful: false } => {}
            Read::Piece { ranked, doubtful } => placed.push(Placed {
                square: square_of(index),
                ranked: ranked.clone(),
                chosen: 0,
                doubtful: *doubtful,
            }),
        }
    }
    settle(&mut placed);
    let mut board = Board::empty();
    for place in &placed {
        board.set_piece_at(place.square, place.piece());
        if place.doubtful {
            doubtful.push(place.square);
        }
    }
    doubtful.sort();
    let turn = if board
        .king_of(Color::Black)
        .is_some_and(|king| board.attacks_to(king, Color::White, board.occupied()).any())
    {
        Color::Black
    } else {
        Color::White
    };
    let fen = format!(
        "{} {} {} - 0 1",
        board,
        if turn == Color::White { 'w' } else { 'b' },
        castling(&board)
    );
    Recognised {
        board,
        turn,
        fen,
        white_at_bottom,
        doubtful,
    }
}

fn settle(placed: &mut [Placed]) {
    for color in Color::ALL {
        let king = Piece {
            color,
            role: Role::King,
        };
        let mut kings: Vec<usize> = (0..placed.len())
            .filter(|&at| placed[at].piece() == king)
            .collect();
        kings.sort_by(|&a, &b| {
            placed[a]
                .chosen_distance()
                .total_cmp(&placed[b].chosen_distance())
        });
        for &extra in kings.iter().skip(1) {
            placed[extra]
                .mark_doubtful_and_choose_nearest_allowed(|piece| piece.role != Role::King);
        }
        if kings.is_empty() {
            let closest = (0..placed.len())
                .filter_map(|at| {
                    let index = placed[at]
                        .ranked
                        .iter()
                        .position(|(piece, _)| *piece == king)?;
                    Some((at, index, placed[at].cost_over_nearest(index)))
                })
                .filter(|(at, _, cost)| {
                    *cost <= RULE_MAY_COST && placed[*at].piece().role != Role::King
                })
                .min_by(|a, b| a.2.total_cmp(&b.2));
            if let Some((at, index, _)) = closest {
                placed[at].chosen = index;
                placed[at].doubtful = true;
            }
        }
    }
    for place in placed.iter_mut() {
        let edge = matches!(
            place.square.rank(),
            shakmaty::Rank::First | shakmaty::Rank::Eighth
        );
        if edge && place.piece().role == Role::Pawn {
            place.mark_doubtful_and_choose_nearest_allowed(|piece| {
                !matches!(piece.role, Role::Pawn | Role::King)
            });
        }
    }
    for color in Color::ALL {
        let pawn = Piece {
            color,
            role: Role::Pawn,
        };
        let mut pawns_least_certain_first: Vec<usize> = (0..placed.len())
            .filter(|&at| placed[at].piece() == pawn)
            .collect();
        pawns_least_certain_first.sort_by(|&a, &b| {
            placed[b]
                .chosen_distance()
                .total_cmp(&placed[a].chosen_distance())
        });
        let extras = pawns_least_certain_first.len().saturating_sub(8);
        for &extra in pawns_least_certain_first.iter().take(extras) {
            placed[extra].mark_doubtful_and_choose_nearest_allowed(|piece| {
                !matches!(piece.role, Role::Pawn | Role::King)
            });
        }
    }
}

fn castling(board: &Board) -> String {
    let rights: String = [
        ('K', Square::E1, Square::H1, Color::White),
        ('Q', Square::E1, Square::A1, Color::White),
        ('k', Square::E8, Square::H8, Color::Black),
        ('q', Square::E8, Square::A8, Color::Black),
    ]
    .into_iter()
    .filter(|&(_, king, rook, color)| {
        board.piece_at(king)
            == Some(Piece {
                color,
                role: Role::King,
            })
            && board.piece_at(rook)
                == Some(Piece {
                    color,
                    role: Role::Rook,
                })
    })
    .map(|(right, ..)| right)
    .collect();
    if rights.is_empty() {
        "-".into()
    } else {
        rights
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(piece: Piece, others: &[(Piece, f32)]) -> Read {
        let mut ranked = vec![(piece, 0.1)];
        ranked.extend_from_slice(others);
        Read::Piece {
            ranked,
            doubtful: false,
        }
    }

    fn reads_of(board: &Board, flipped: bool) -> Vec<Read> {
        (0..64)
            .map(|index| {
                let (column, row) = (index % 8, index / 8);
                let (file, rank) = if flipped {
                    (7 - column, row)
                } else {
                    (column, 7 - row)
                };
                let square =
                    Square::from_coords(shakmaty::File::new(file), shakmaty::Rank::new(rank));
                match board.piece_at(square) {
                    Some(piece) => read(piece, &[]),
                    None => Read::Empty { doubtful: false },
                }
            })
            .collect()
    }

    const fn piece(color: Color, role: Role) -> Piece {
        Piece { color, role }
    }

    #[test]
    fn the_start_position_from_either_side() {
        let start = Board::default();
        for flipped in [false, true] {
            let recognised = assemble(&reads_of(&start, flipped), false, None);
            assert_eq!(
                recognised.fen,
                "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
            );
            assert_eq!(recognised.white_at_bottom, !flipped);
            assert!(recognised.doubtful.is_empty());
        }
    }

    #[test]
    fn a_printed_endgame_with_advanced_kings_is_read_from_whites_side() {
        let board: Board = "8/8/2K5/8/P4k2/8/8/8"
            .parse::<shakmaty::fen::Fen>()
            .unwrap()
            .into_setup()
            .board;
        let reads = reads_of(&board, false);
        let recognised = assemble(&reads, true, None);
        assert!(recognised.white_at_bottom);
        assert_eq!(recognised.fen, "8/8/2K5/8/P4k2/8/8/8 w - - 0 1");
        assert!(!assemble(&reads, false, None).white_at_bottom);
    }

    #[test]
    fn rules_settle_doubtful_squares() {
        let mut reads: Vec<Read> = (0..64).map(|_| Read::Empty { doubtful: false }).collect();
        reads[0] = read(
            piece(Color::White, Role::Pawn),
            &[(piece(Color::White, Role::Queen), 0.2)],
        );
        reads[4] = read(piece(Color::Black, Role::King), &[]);
        reads[60] = read(piece(Color::White, Role::King), &[]);
        reads[59] = Read::Piece {
            ranked: vec![
                (piece(Color::White, Role::King), 0.15),
                (piece(Color::White, Role::Rook), 0.2),
            ],
            doubtful: false,
        };
        reads[52] = read(piece(Color::White, Role::Pawn), &[]);
        let recognised = assemble(&reads, false, None);
        assert_eq!(recognised.fen, "Q3k3/8/8/8/8/8/4P3/3RK3 b - - 0 1");
        assert_eq!(recognised.doubtful, vec![Square::D1, Square::A8]);
        assert_eq!(recognised.turn, Color::Black);
    }

    #[test]
    fn a_missing_king_and_a_ninth_pawn_are_settled() {
        let mut reads: Vec<Read> = (0..64).map(|_| Read::Empty { doubtful: false }).collect();
        reads[4] = read(
            piece(Color::Black, Role::Queen),
            &[(piece(Color::Black, Role::King), 0.2)],
        );
        reads[1] = read(
            piece(Color::Black, Role::Rook),
            &[(piece(Color::Black, Role::King), 0.4)],
        );
        reads[60] = read(piece(Color::White, Role::King), &[]);
        for square in &mut reads[48..56] {
            *square = read(piece(Color::White, Role::Pawn), &[]);
        }
        reads[34] = Read::Piece {
            ranked: vec![
                (piece(Color::White, Role::Pawn), 0.3),
                (piece(Color::White, Role::Bishop), 0.35),
            ],
            doubtful: false,
        };
        reads[31] = Read::Empty { doubtful: true };
        let recognised = assemble(&reads, false, None);
        assert_eq!(recognised.fen, "1r2k3/8/8/8/2B5/8/PPPPPPPP/4K3 w - - 0 1");
        assert_eq!(
            recognised.doubtful,
            vec![Square::C4, Square::H5, Square::E8]
        );
        assert!(doubtful_ranking(&[]));
        assert!(!doubtful_ranking(&[(piece(Color::White, Role::Pawn), 0.1)]));
        assert!(doubtful_ranking(&[(piece(Color::White, Role::Pawn), 0.5)]));
    }
}
