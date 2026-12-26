use shakmaty::variant::VariantPosition;
use shakmaty::{Bitboard, Board, Color, File, Position, Rank, Role, Square};

pub(crate) const HOLD: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Side {
    queens: u8,
    rooks: u8,
    bishops: u8,
    knights: u8,
    pawns: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Material {
    sides: [Side; 2],
    counts_pawns: bool,
}

impl Material {
    pub fn parse(text: &str) -> Option<Material> {
        let text = text.trim().to_ascii_uppercase().replace("VS", "V");
        let text: String = text
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| if c == '-' { 'V' } else { c })
            .collect();
        let (first, second) = text.split_once('V')?;
        let side = |letters: &str| {
            let mut side = Side::default();
            for letter in letters.chars() {
                let count = match letter {
                    'K' => continue,
                    'Q' => &mut side.queens,
                    'R' => &mut side.rooks,
                    'B' => &mut side.bishops,
                    'N' => &mut side.knights,
                    'P' => &mut side.pawns,
                    _ => return None,
                };
                *count = count.checked_add(1).filter(|count| *count <= 10)?;
            }
            Some(side)
        };
        let sides = [side(first)?, side(second)?];
        if sides == [Side::default(); 2] && !text.contains('K') {
            return None;
        }
        let counts_pawns = text.contains('P');
        Some(Material {
            sides,
            counts_pawns,
        })
    }

    fn side(board: &Board, color: Color) -> Side {
        let count = |role: Role| board.by_piece(role.of(color)).count() as u8;
        Side {
            queens: count(Role::Queen),
            rooks: count(Role::Rook),
            bishops: count(Role::Bishop),
            knights: count(Role::Knight),
            pawns: count(Role::Pawn),
        }
    }

    pub fn on(&self, board: &Board) -> bool {
        let same = |want: &Side, has: &Side| {
            (want.queens, want.rooks, want.bishops, want.knights)
                == (has.queens, has.rooks, has.bishops, has.knights)
                && (!self.counts_pawns || want.pawns == has.pawns)
        };
        let (white, black) = (
            Self::side(board, Color::White),
            Self::side(board, Color::Black),
        );
        (same(&self.sides[0], &white) && same(&self.sides[1], &black))
            || (same(&self.sides[0], &black) && same(&self.sides[1], &white))
    }
}

crate::union!(
    #[doc = "A pawn structure a deep search looks for, of either colour."]
    #[schemars(rename = "GameDbStructure")]
    Structure {
        IsolatedQueenPawn = "isolatedQueenPawn",
        HangingPawns = "hangingPawns",
        Carlsbad = "carlsbad",
        MaroczyBind = "maroczyBind",
        Stonewall = "stonewall",
    }
);

fn square_seen_from(color: Color, file: File, rank: Rank) -> Square {
    let square = Square::from_coords(file, rank);
    if color.is_white() {
        square
    } else {
        square.flip_vertical()
    }
}

impl Structure {
    fn of(self, board: &Board, color: Color) -> bool {
        let ours = board.by_piece(Role::Pawn.of(color));
        let theirs = board.by_piece(Role::Pawn.of(!color));
        let on_file = |pawns: Bitboard, file: File| !(pawns & Bitboard::from_file(file)).is_empty();
        let has = |pawns: Bitboard, file: File, rank: Rank| {
            pawns.contains(square_seen_from(color, file, rank))
        };
        let has_theirs =
            |file: File, rank: Rank| theirs.contains(square_seen_from(color, file, rank));
        match self {
            Structure::IsolatedQueenPawn => {
                on_file(ours, File::D) && !on_file(ours, File::C) && !on_file(ours, File::E)
            }
            Structure::HangingPawns => {
                has(ours, File::C, Rank::Fourth)
                    && has(ours, File::D, Rank::Fourth)
                    && !on_file(ours, File::B)
                    && !on_file(ours, File::E)
            }
            Structure::Carlsbad => {
                has(ours, File::D, Rank::Fourth)
                    && !on_file(ours, File::C)
                    && has_theirs(File::C, Rank::Sixth)
                    && has_theirs(File::D, Rank::Fifth)
                    && !on_file(theirs, File::E)
            }
            Structure::MaroczyBind => {
                has(ours, File::C, Rank::Fourth)
                    && has(ours, File::E, Rank::Fourth)
                    && !on_file(ours, File::D)
                    && !on_file(theirs, File::C)
            }
            Structure::Stonewall => [
                (File::C, Rank::Third),
                (File::D, Rank::Fourth),
                (File::E, Rank::Third),
                (File::F, Rank::Fourth),
            ]
            .into_iter()
            .all(|(file, rank)| has(ours, file, rank)),
        }
    }

    pub fn on(self, board: &Board) -> bool {
        self.of(board, Color::White) || self.of(board, Color::Black)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    sides: [Vec<(Role, Square)>; 2],
}

const MOST_PLACED: usize = 32;

impl Placement {
    pub fn parse(text: &str) -> Option<Placement> {
        let mut sides: [Vec<(Role, Square)>; 2] = [Vec::new(), Vec::new()];
        let mut side = 0;
        for token in text
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|token| !token.is_empty())
        {
            if token.eq_ignore_ascii_case("vs") || token.eq_ignore_ascii_case("v") {
                if side == 1 {
                    return None;
                }
                side = 1;
                continue;
            }
            let (role, square) = match token.len() {
                2 => (Role::Pawn, token),
                3 => {
                    let role = match token.chars().next()?.to_ascii_uppercase() {
                        'K' => Role::King,
                        'Q' => Role::Queen,
                        'R' => Role::Rook,
                        'B' => Role::Bishop,
                        'N' => Role::Knight,
                        'P' => Role::Pawn,
                        _ => return None,
                    };
                    (role, token.get(1..)?)
                }
                _ => return None,
            };
            let square: Square = square.to_ascii_lowercase().parse().ok()?;
            if role == Role::Pawn && matches!(square.rank(), Rank::First | Rank::Eighth) {
                return None;
            }
            sides[side].push((role, square));
        }
        let all: Vec<Square> = sides.iter().flatten().map(|(_, square)| *square).collect();
        let mut distinct = all.clone();
        distinct.sort();
        distinct.dedup();
        if all.is_empty() || all.len() > MOST_PLACED || distinct.len() != all.len() {
            return None;
        }
        Some(Placement { sides })
    }

    fn of(&self, board: &Board, color: Color) -> bool {
        self.sides
            .iter()
            .zip([color, !color])
            .all(|(pieces, side)| {
                pieces.iter().all(|&(role, square)| {
                    let square = if color.is_white() {
                        square
                    } else {
                        square.flip_vertical()
                    };
                    board.piece_at(square) == Some(role.of(side))
                })
            })
    }

    pub fn on(&self, board: &Board) -> bool {
        self.of(board, Color::White) || self.of(board, Color::Black)
    }
}

pub fn reaches(
    start: &VariantPosition,
    code: &[u8],
    changes: impl Fn(&shakmaty::Move) -> bool,
    test: impl Fn(&Board) -> bool,
) -> Option<bool> {
    let mut pos = start.clone();
    let mut held = usize::from(test(pos.board()));
    if held >= HOLD {
        return Some(true);
    }
    for &byte in code {
        let m = super::coded_move(&pos, byte)?;
        let changed = changes(&m);
        pos.play_unchecked(m);
        let now = if changed { test(pos.board()) } else { held > 0 };
        held = if now { held + 1 } else { 0 };
        if held >= HOLD {
            return Some(true);
        }
    }
    Some(held > 0)
}

pub fn structures_held<P: Position + Clone>(
    start: &P,
    moves: &[shakmaty::Move],
) -> Vec<(Structure, Color)> {
    let kinds: Vec<(Structure, Color)> = Structure::ALL
        .iter()
        .copied()
        .flat_map(|structure| [(structure, Color::White), (structure, Color::Black)])
        .collect();
    let mut held = vec![0usize; kinds.len()];
    let mut kept = vec![false; kinds.len()];
    let mut pos = start.clone();
    let look = |board: &Board, held: &mut [usize], kept: &mut [bool], changed: bool| {
        for (index, (structure, color)) in kinds.iter().enumerate() {
            let now = if changed {
                structure.of(board, *color)
            } else {
                held[index] > 0
            };
            held[index] = if now { held[index] + 1 } else { 0 };
            kept[index] |= held[index] >= HOLD;
        }
    };
    look(pos.board(), &mut held, &mut kept, true);
    for m in moves {
        pos.play_unchecked(*m);
        look(pos.board(), &mut held, &mut kept, changes_pawns(m));
    }
    kinds
        .into_iter()
        .zip(held.into_iter().zip(kept))
        .filter(|(_, (held, kept))| *kept || *held > 0)
        .map(|(kind, _)| kind)
        .collect()
}

pub fn changes_material(m: &shakmaty::Move) -> bool {
    m.is_capture() || m.is_promotion()
}

pub fn changes_pawns(m: &shakmaty::Move) -> bool {
    m.role() == Role::Pawn || m.is_capture()
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::fen::Fen;
    use shakmaty::{CastlingMode, Chess};

    fn board(fen: &str) -> Board {
        let pos: Chess = fen
            .parse::<Fen>()
            .unwrap()
            .into_position(CastlingMode::Standard)
            .unwrap();
        pos.board().clone()
    }

    #[test]
    fn a_game_holds_the_structures_each_side_keeps() {
        use shakmaty::san::San;
        let play = |fen: &str, sans: &[&str]| {
            let start: Chess = fen
                .parse::<Fen>()
                .unwrap()
                .into_position(CastlingMode::Standard)
                .unwrap();
            let mut pos = start.clone();
            let moves: Vec<shakmaty::Move> = sans
                .iter()
                .map(|san| {
                    let m = san.parse::<San>().unwrap().to_move(&pos).unwrap();
                    pos.play_unchecked(m);
                    m
                })
                .collect();
            structures_held(&start, &moves)
        };
        let isolated = "r1bq1rk1/pp2bppp/2n1pn2/8/3P4/2NB1N2/PP3PPP/R1BQ1RK1 w - - 0 1";
        assert_eq!(
            play(isolated, &["Re1", "Nb4", "Bb1", "b6"]),
            vec![(Structure::IsolatedQueenPawn, Color::White)]
        );
        let traded = "r1bq1rk1/pp2bppp/2n2n2/4p3/3P4/2NB1N2/PP3PPP/R1BQ1RK1 w - - 0 1";
        assert_eq!(
            play(traded, &["dxe5", "Nxe5", "Nxe5", "Qd4", "Re1"]),
            Vec::new()
        );
        let late = "r1bq1rk1/pp2bppp/2n1pn2/3p4/2PP4/2NB1N2/PP3PPP/R1BQ1RK1 b - - 0 1";
        assert_eq!(
            play(late, &["dxc4", "Bxc4"]),
            vec![(Structure::IsolatedQueenPawn, Color::White)]
        );
        assert_eq!(play(late, &[]), Vec::new());
    }

    #[test]
    fn each_structure_is_found_for_either_colour() {
        let iqp = "r1bq1rk1/pp2bppp/2n1pn2/8/3P4/2NB1N2/PP3PPP/R1BQ1RK1 w - - 0 1";
        assert!(Structure::IsolatedQueenPawn.on(&board(iqp)));
        let black_iqp = "r1bq1rk1/pp3ppp/2n2n2/3p4/8/2N1PN2/PP3PPP/R1BQ1RK1 w - - 0 1";
        assert!(Structure::IsolatedQueenPawn.on(&board(black_iqp)));
        let hanging = "r1bq1rk1/pp3ppp/4pn2/8/2PP4/5N2/P4PPP/R1BQ1RK1 w - - 0 1";
        assert!(Structure::HangingPawns.on(&board(hanging)));
        assert!(!Structure::HangingPawns.on(&board(iqp)));
        let carlsbad = "r1bq1rk1/pp2bppp/2p2n2/3p4/3P4/2N1P3/PP3PPP/R1BQKBNR w - - 0 1";
        assert!(Structure::Carlsbad.on(&board(carlsbad)));
        let maroczy = "r1bqk2r/pp2ppbp/2np1np1/8/2P1P3/2N1B3/PP2BPPP/R2QK1NR w - - 0 1";
        assert!(Structure::MaroczyBind.on(&board(maroczy)));
        let dutch = "rnbq1rk1/pp2b1pp/2p1pn2/3p1p2/2PP4/5NP1/PP2PPBP/RNBQ1RK1 w - - 0 1";
        assert!(Structure::Stonewall.on(&board(dutch)));
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        for structure in [
            Structure::IsolatedQueenPawn,
            Structure::HangingPawns,
            Structure::Carlsbad,
            Structure::MaroczyBind,
            Structure::Stonewall,
        ] {
            assert!(!structure.on(&board(start)), "{structure:?}");
        }
    }

    #[test]
    fn a_balance_counts_once_it_lasts() {
        use crate::gamedb::{encode_line, start_of};
        use shakmaty::uci::UciMove;
        let start = start_of(None).unwrap();
        let line = |ucis: &[&str]| {
            let mut pos = start.clone();
            let moves: Vec<shakmaty::Move> = ucis
                .iter()
                .map(|uci| {
                    let m = uci.parse::<UciMove>().unwrap().to_move(&pos).unwrap();
                    pos.play_unchecked(m);
                    m
                })
                .collect();
            encode_line(&start, &moves).unwrap()
        };
        let traded = line(&["e2e4", "d7d5", "e4d5", "d8d5", "g1f3", "g8f6"]);
        let pawn_up = |board: &Board| {
            board.by_piece(Role::Pawn.of(Color::White)).count()
                > board.by_piece(Role::Pawn.of(Color::Black)).count()
        };
        assert_eq!(
            reaches(&start, &traded, changes_material, pawn_up),
            Some(false)
        );
        let kept = line(&["e2e4", "d7d5", "e4d5", "g8f6", "b1c3", "c7c6", "g1f3"]);
        assert_eq!(
            reaches(&start, &kept, changes_material, pawn_up),
            Some(true)
        );
        let last = line(&["e2e4", "d7d5", "e4d5"]);
        assert_eq!(
            reaches(&start, &last, changes_material, pawn_up),
            Some(true)
        );
        assert_eq!(reaches(&start, &[250], changes_material, pawn_up), None);
    }
}
