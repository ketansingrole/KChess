use shakmaty::{Bitboard, Board, Color, Role, Square};

const ROLES: [Role; 4] = [Role::Knight, Role::Bishop, Role::Rook, Role::Queen];
const PIECES_APART: u32 = 2;
const FAR: u32 = 4;
const PAWNS: f64 = 45.;
const MATERIAL: f64 = 20.;
const PLACES: f64 = 20.;
const KINGS: f64 = 15.;
pub const LEAST_SIMILAR: u8 = 65;

#[derive(Clone, Debug)]
pub struct Likeness {
    facing: [Side; 2],
    pieces: usize,
    officers: u32,
}

#[derive(Clone, Debug)]
struct Side {
    board: Board,
    counts: [[u32; 4]; 2],
    pawns_from: Vec<(Color, Bitboard)>,
}

fn counts(board: &Board) -> [[u32; 4]; 2] {
    [Color::White, Color::Black]
        .map(|color| ROLES.map(|role| board.by_piece(role.of(color)).count() as u32))
}

fn pieces(board: &Board) -> u32 {
    let others = board.by_role(Role::Pawn) | board.by_role(Role::King);
    (board.occupied() & !others).count() as u32
}

fn turned(board: &Board) -> Board {
    let mut turned = Board::empty();
    for (square, piece) in board.clone() {
        turned.set_piece_at(square.flip_vertical(), piece.role.of(!piece.color));
    }
    turned
}

fn where_a_pawn_came_from(pawn: Square, color: Color) -> Bitboard {
    Square::ALL
        .into_iter()
        .filter(|from| {
            let climbed = i32::from(pawn.rank()) - i32::from(from.rank());
            let climbed = if color.is_white() { climbed } else { -climbed };
            climbed >= i32::from(pawn.file()).abs_diff(i32::from(from.file())) as i32
        })
        .collect()
}

fn nearness(from: Square, to: Square) -> f64 {
    1. - f64::from(from.distance(to).min(FAR)) / f64::from(FAR)
}

impl Side {
    fn of(board: Board) -> Side {
        Side {
            counts: counts(&board),
            pawns_from: Color::ALL
                .into_iter()
                .flat_map(|color| {
                    board
                        .by_piece(Role::Pawn.of(color))
                        .into_iter()
                        .map(move |pawn| (color, where_a_pawn_came_from(pawn, color)))
                })
                .collect(),
            board,
        }
    }

    fn pieces_apart(&self, counts: &[[u32; 4]; 2]) -> u32 {
        self.counts
            .iter()
            .flatten()
            .zip(counts.iter().flatten())
            .map(|(ours, theirs)| ours.abs_diff(*theirs))
            .sum()
    }

    fn pawns(&self, board: &Board) -> f64 {
        let (mut shared, mut all) = (0, 0);
        for color in [Color::White, Color::Black] {
            let pawn = Role::Pawn.of(color);
            let (ours, theirs) = (self.board.by_piece(pawn), board.by_piece(pawn));
            shared += (ours & theirs).count();
            all += (ours | theirs).count();
        }
        if all == 0 {
            1.
        } else {
            (shared as f64 / all as f64).powi(2)
        }
    }

    fn most_from_here(&self, board: &Board) -> f64 {
        let reachable = self
            .pawns_from
            .iter()
            .filter(|(color, from)| !(board.by_piece(Role::Pawn.of(*color)) & *from).is_empty())
            .count();
        let share = if self.pawns_from.is_empty() {
            1.
        } else {
            reachable as f64 / self.pawns_from.len() as f64
        };
        PAWNS * share.powi(2) + MATERIAL + PLACES + KINGS
    }

    fn places(&self, board: &Board) -> f64 {
        let (mut near, mut compared) = (0., 0);
        for color in [Color::White, Color::Black] {
            for role in ROLES {
                let theirs = board.by_piece(role.of(color));
                for square in self.board.by_piece(role.of(color)) {
                    compared += 1;
                    near += theirs
                        .into_iter()
                        .map(|other| nearness(square, other))
                        .fold(0., f64::max);
                }
            }
        }
        if compared == 0 {
            1.
        } else {
            near / f64::from(compared)
        }
    }

    fn kings(&self, board: &Board) -> f64 {
        [Color::White, Color::Black]
            .into_iter()
            .filter_map(|color| Some(nearness(self.board.king_of(color)?, board.king_of(color)?)))
            .sum::<f64>()
            / 2.
    }

    fn percent(&self, board: &Board, theirs: &[[u32; 4]; 2], over: u8) -> Option<u8> {
        let apart = self.pieces_apart(theirs);
        if apart > PIECES_APART {
            return None;
        }
        let known = PAWNS * self.pawns(board)
            + MATERIAL * (1. - f64::from(apart) / f64::from(PIECES_APART + 1));
        let over = f64::from(over);
        if known + PLACES + KINGS <= over {
            return None;
        }
        let whole = known + PLACES * self.places(board) + KINGS * self.kings(board);
        (whole > over).then_some(whole.floor().clamp(0., 100.) as u8)
    }
}

impl Likeness {
    pub fn to(board: &Board) -> Likeness {
        Likeness {
            pieces: board.occupied().count(),
            officers: pieces(board),
            facing: [Side::of(board.clone()), Side::of(turned(board))],
        }
    }

    pub fn still_possible(&self, over: u8, board: &Board) -> bool {
        pieces(board) + PIECES_APART >= self.officers
            && self
                .facing
                .iter()
                .any(|side| side.most_from_here(board) > f64::from(over))
    }

    pub fn is_the_position(&self, board: &Board) -> bool {
        board.occupied().count() == self.pieces
            && self.facing.iter().any(|side| side.board == *board)
    }

    pub fn better_than(&self, over: u8, board: &Board) -> Option<u8> {
        if pieces(board).abs_diff(self.officers) > PIECES_APART {
            return None;
        }
        let theirs = counts(board);
        self.facing
            .iter()
            .filter_map(|side| side.percent(board, &theirs, over))
            .max()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules;
    use kchess_testkit::random;
    use shakmaty::Position as _;
    use shakmaty::variant::Variant;

    fn board(fen: &str) -> Board {
        rules::standard_from_fen(fen).unwrap().board().clone()
    }

    fn alike(one: &str, other: &str) -> u8 {
        Likeness::to(&board(one))
            .better_than(0, &board(other))
            .unwrap_or(0)
    }

    const LUCENA: &str = "1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1";

    #[test]
    fn a_position_is_wholly_like_itself_and_its_mirror() {
        let mirror = "2r5/R7/8/8/8/8/1p6/1k1K4 b - - 0 1";
        assert_eq!(alike(LUCENA, LUCENA), 100);
        assert_eq!(alike(LUCENA, mirror), 100);
        let likeness = Likeness::to(&board(LUCENA));
        assert!(likeness.is_the_position(&board(mirror)));
    }

    #[test]
    fn the_nearer_endgame_is_the_more_alike() {
        let near = alike(LUCENA, "2K1k3/1P6/8/8/8/8/r7/2R5 w - - 0 1");
        let far = alike(LUCENA, "8/8/4k3/8/6P1/6K1/r7/2R5 w - - 0 1");
        let other = alike(LUCENA, "3qk3/8/8/8/8/1P6/8/QB2K3 w - - 0 1");
        assert!(near >= LEAST_SIMILAR, "{near}");
        assert!(near > far, "{near} {far}");
        assert_eq!(other, 0);
    }

    #[test]
    fn a_shared_pawn_structure_outweighs_a_different_one() {
        let carlsbad = "r1bq1rk1/pp2bppp/2p2n2/3p4/3P4/2N1P3/PP2NPPP/R1BQKB1R w KQ - 0 1";
        let later = "r1bqr1k1/pp1nbppp/2p2n2/3p4/3P4/2NBP3/PP2NPPP/R1BQ1RK1 w - - 0 1";
        let sicilian = "r1bq1rk1/pp2ppbp/2np1np1/8/3NP3/2N1BP2/PPP3PP/R2QKB1R w KQ - 0 1";
        assert!(alike(carlsbad, later) >= LEAST_SIMILAR);
        assert!(alike(carlsbad, sicilian) < LEAST_SIMILAR);
    }

    #[test]
    fn a_game_with_too_few_pieces_left_is_past_it() {
        let likeness = Likeness::to(&board(
            "r1bq1rk1/pp2bppp/2p2n2/3p4/3P4/2N1P3/PP2NPPP/R1BQKB1R w KQ - 0 1",
        ));
        assert!(!likeness.still_possible(LEAST_SIMILAR, &board(LUCENA)));
    }

    #[test]
    fn a_game_is_left_only_when_nothing_later_in_it_is_nearer() {
        random::check(80, |rng| {
            let mut boards = vec![rules::default_position(Variant::Chess)];
            while boards.len() < 90 {
                let mut pos = boards[boards.len() - 1].clone();
                let Some(m) = rng.pick(&pos.legal_moves()).copied() else {
                    break;
                };
                pos.play_unchecked(m);
                boards.push(pos);
            }
            let wanted = boards[rng.below(boards.len())].board().clone();
            for likeness in [Likeness::to(&wanted), Likeness::to(&turned(&wanted))] {
                let over = LEAST_SIMILAR + rng.below(30) as u8;
                let left = boards
                    .iter()
                    .position(|pos| !likeness.still_possible(over, pos.board()))
                    .unwrap_or(boards.len());
                for pos in &boards[left..] {
                    assert_eq!(likeness.better_than(over, pos.board()), None);
                }
            }
        });
    }
}
