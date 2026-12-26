use shakmaty::variant::VariantPosition;
use shakmaty::{Bitboard, Board, Color, File, Position, Rank, Role, Square, attacks};

use super::patterns::HOLD;

const ATTACKERS_ON_THE_KING: usize = 3;
const PIECES_IN_A_MIDDLEGAME: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Theme {
    SpaceAdvantage,
    StrongSquare,
    PassedPawn,
    BishopPair,
    OpenFile,
    RookOnSeventh,
    KingAttack,
    ExchangeDown,
    OppositeCastling,
    OppositeBishops,
    QueenlessMiddlegame,
}

fn pieces(board: &Board) -> Bitboard {
    board.occupied() & !board.by_role(Role::Pawn) & !board.by_role(Role::King)
}

fn ahead(square: Square, color: Color) -> Bitboard {
    let ranks = Rank::ALL.into_iter().filter(|rank| {
        if color.is_white() {
            *rank > square.rank()
        } else {
            *rank < square.rank()
        }
    });
    ranks.fold(Bitboard::EMPTY, |seen, rank| {
        seen | Bitboard::from_rank(rank)
    })
}

fn beside(file: File) -> Bitboard {
    [file.offset(-1), file.offset(1)]
        .into_iter()
        .flatten()
        .fold(Bitboard::EMPTY, |seen, file| {
            seen | Bitboard::from_file(file)
        })
}

fn seen_from(color: Color, square: Square) -> Rank {
    if color.is_white() {
        square.rank()
    } else {
        square.flip_vertical().rank()
    }
}

fn wing(square: Square) -> i8 {
    match square.file() {
        File::A | File::B | File::C => -1,
        File::D | File::E => 0,
        File::F | File::G | File::H => 1,
    }
}

impl Theme {
    pub const ALL: [Theme; 11] = [
        Theme::SpaceAdvantage,
        Theme::StrongSquare,
        Theme::PassedPawn,
        Theme::BishopPair,
        Theme::OpenFile,
        Theme::RookOnSeventh,
        Theme::KingAttack,
        Theme::ExchangeDown,
        Theme::OppositeCastling,
        Theme::OppositeBishops,
        Theme::QueenlessMiddlegame,
    ];

    pub fn held_by(self, board: &Board, color: Color) -> bool {
        let ours = |role: Role| board.by_piece(role.of(color));
        let theirs = |role: Role| board.by_piece(role.of(!color));
        match self {
            Theme::SpaceAdvantage => {
                let advanced = |color: Color| {
                    board
                        .by_piece(Role::Pawn.of(color))
                        .into_iter()
                        .any(|square| {
                            (File::C..=File::F).contains(&square.file())
                                && seen_from(color, square) >= Rank::Fifth
                                && !(attacks::pawn_attacks(!color, square)
                                    & board.by_piece(Role::Pawn.of(color)))
                                .is_empty()
                        })
                };
                pieces(board).count() >= PIECES_IN_A_MIDDLEGAME
                    && advanced(color)
                    && !advanced(!color)
            }
            Theme::StrongSquare => ours(Role::Knight).into_iter().any(|square| {
                (Rank::Fifth..=Rank::Sixth).contains(&seen_from(color, square))
                    && !(attacks::pawn_attacks(!color, square) & ours(Role::Pawn)).is_empty()
                    && (ahead(square, color) & beside(square.file()) & theirs(Role::Pawn))
                        .is_empty()
            }),
            Theme::PassedPawn => ours(Role::Pawn).into_iter().any(|square| {
                let lane = beside(square.file()) | Bitboard::from_file(square.file());
                seen_from(color, square) >= Rank::Fifth
                    && (ahead(square, color) & lane & theirs(Role::Pawn)).is_empty()
            }),
            Theme::BishopPair => {
                ours(Role::Bishop).count() >= 2 && theirs(Role::Bishop).count() < 2
            }
            Theme::OpenFile => File::ALL.into_iter().any(|file| {
                let file = Bitboard::from_file(file);
                let heavy = board.by_role(Role::Rook) | board.by_role(Role::Queen);
                (file & board.by_role(Role::Pawn)).is_empty()
                    && !(file & ours(Role::Rook)).is_empty()
                    && (file & heavy & board.by_color(!color)).is_empty()
            }),
            Theme::RookOnSeventh => ours(Role::Rook)
                .into_iter()
                .any(|square| seen_from(color, square) == Rank::Seventh),
            Theme::KingAttack => board.king_of(!color).is_some_and(|king| {
                let around = attacks::king_attacks(king);
                let attackers = pieces(board) & board.by_color(color);
                let near = attackers
                    .into_iter()
                    .filter(|square| !(board.attacks_from(*square) & around).is_empty())
                    .count();
                near >= ATTACKERS_ON_THE_KING
            }),
            Theme::ExchangeDown => {
                let minors = |color: Color| {
                    board.by_piece(Role::Knight.of(color)).count()
                        + board.by_piece(Role::Bishop.of(color)).count()
                };
                ours(Role::Queen).count() == theirs(Role::Queen).count()
                    && ours(Role::Rook).count() + 1 == theirs(Role::Rook).count()
                    && minors(color) == minors(!color) + 1
            }
            Theme::OppositeCastling => {
                let wings = [color, !color].map(|side| {
                    board
                        .king_of(side)
                        .filter(|king| seen_from(side, *king) <= Rank::Second)
                        .map_or(0, wing)
                });
                wings[0] * wings[1] < 0
                    && !ours(Role::Queen).is_empty()
                    && !theirs(Role::Queen).is_empty()
            }
            Theme::OppositeBishops => {
                let bishops = board.by_role(Role::Bishop);
                board.by_role(Role::Knight).is_empty()
                    && ours(Role::Bishop).count() == 1
                    && theirs(Role::Bishop).count() == 1
                    && (bishops & Bitboard::DARK_SQUARES).count() == 1
            }
            Theme::QueenlessMiddlegame => {
                board.by_role(Role::Queen).is_empty()
                    && pieces(board).count() >= PIECES_IN_A_MIDDLEGAME
            }
        }
    }
}

impl Theme {
    pub fn held_in(
        self,
        start: &VariantPosition,
        code: &[u8],
        by: impl Fn(Color) -> bool,
    ) -> Option<bool> {
        let sides: Vec<Color> = Color::ALL.into_iter().filter(|color| by(*color)).collect();
        let mut lasting = [0; 2];
        let mut look = |board: &Board| {
            for (color, lasting) in sides.iter().zip(&mut lasting) {
                *lasting = if self.held_by(board, *color) {
                    *lasting + 1
                } else {
                    0
                };
            }
            lasting
        };
        let mut pos = start.clone();
        let mut held = look(pos.board());
        for &byte in code {
            pos.play_unchecked(super::coded_move(&pos, byte)?);
            held = look(pos.board());
            if held.into_iter().any(|lasting| lasting >= HOLD) {
                return Some(true);
            }
        }
        Some(held.into_iter().any(|lasting| lasting > 0))
    }
}

pub struct Held {
    themes: Vec<(Theme, Color)>,
    lasting: Vec<usize>,
    kept: Vec<bool>,
}

impl Held {
    pub fn starting(board: &Board) -> Held {
        let themes: Vec<(Theme, Color)> = Theme::ALL
            .into_iter()
            .flat_map(|theme| [(theme, Color::White), (theme, Color::Black)])
            .collect();
        let mut held = Held {
            lasting: vec![0; themes.len()],
            kept: vec![false; themes.len()],
            themes,
        };
        held.look(board);
        held
    }

    pub fn look(&mut self, board: &Board) {
        for (index, (theme, color)) in self.themes.iter().enumerate() {
            if self.kept[index] {
                continue;
            }
            self.lasting[index] = if theme.held_by(board, *color) {
                self.lasting[index] + 1
            } else {
                0
            };
            self.kept[index] = self.lasting[index] >= HOLD;
        }
    }

    pub fn lasted(self) -> Vec<(Theme, Color)> {
        self.themes
            .into_iter()
            .zip(self.lasting.into_iter().zip(self.kept))
            .filter(|(_, (lasting, kept))| *kept || *lasting > 0)
            .map(|(theme, _)| theme)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules;
    use kchess_testkit::random;
    use shakmaty::variant::Variant;

    fn on(theme: Theme, fen: &str) -> [bool; 2] {
        let pos = rules::standard_from_fen(fen).unwrap();
        [Color::White, Color::Black].map(|color| theme.held_by(pos.board(), color))
    }

    #[test]
    fn each_theme_belongs_to_the_side_that_has_it() {
        for (theme, fen, wanted) in [
            (
                Theme::SpaceAdvantage,
                "rnbqkbnr/pp3ppp/4p3/2ppP3/3P4/2P5/PP3PPP/RNBQKBNR b KQkq - 0 4",
                [true, false],
            ),
            (
                Theme::SpaceAdvantage,
                "rnbqkbnr/pp3ppp/2p5/3pp3/3PP3/2P5/PP3PPP/RNBQKBNR w KQkq - 0 4",
                [false, false],
            ),
            (
                Theme::StrongSquare,
                "r2q1rk1/pp3ppp/3p4/3Np3/4P3/8/PPP2PPP/R2Q1RK1 w - - 0 1",
                [true, false],
            ),
            (
                Theme::StrongSquare,
                "r2q1rk1/pp3ppp/2pp4/3Np3/4P3/8/PPP2PPP/R2Q1RK1 w - - 0 1",
                [false, false],
            ),
            (
                Theme::PassedPawn,
                "4k3/8/8/8/2p5/8/4PP2/4K3 w - - 0 1",
                [false, true],
            ),
            (
                Theme::BishopPair,
                "2b1kb2/pppp4/8/8/8/8/PPPP4/2B1KN2 w - - 0 1",
                [false, true],
            ),
            (
                Theme::OpenFile,
                "r5k1/pp3ppp/8/8/8/8/PP3PPP/3R2K1 w - - 0 1",
                [true, false],
            ),
            (
                Theme::RookOnSeventh,
                "6k1/8/8/8/8/8/3r4/6K1 w - - 0 1",
                [false, true],
            ),
            (
                Theme::KingAttack,
                "6k1/5ppp/8/6N1/8/3B4/8/6KQ w - - 0 1",
                [true, false],
            ),
            (
                Theme::ExchangeDown,
                "3rr1k1/8/8/8/8/8/8/3RN1K1 w - - 0 1",
                [true, false],
            ),
            (
                Theme::OppositeCastling,
                "2kr3q/8/8/8/8/8/8/Q4RK1 w - - 0 1",
                [true, true],
            ),
            (
                Theme::OppositeBishops,
                "2b3k1/8/8/8/8/8/8/2B3K1 w - - 0 1",
                [true, true],
            ),
            (
                Theme::QueenlessMiddlegame,
                "r1b1kb1r/pppppppp/8/8/8/8/PPPPPPPP/R1B1KB1R w KQkq - 0 1",
                [true, true],
            ),
        ] {
            assert_eq!(on(theme, fen), wanted, "{theme:?} {fen}");
        }
    }

    #[test]
    fn no_theme_holds_at_the_start() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        for theme in Theme::ALL {
            assert_eq!(on(theme, start), [false, false], "{theme:?}");
        }
    }

    fn themes_held(start: &VariantPosition, moves: &[shakmaty::Move]) -> Vec<(Theme, Color)> {
        let mut pos = start.clone();
        let mut held = Held::starting(pos.board());
        for m in moves {
            pos.play_unchecked(*m);
            held.look(pos.board());
        }
        held.lasted()
    }

    #[test]
    fn a_theme_counts_once_it_lasts() {
        let start = rules::standard_from_fen("6k1/5ppp/8/8/8/8/r7/3R2K1 w - - 0 1").unwrap();
        let line = |sans: &[&str]| {
            let mut pos = start.clone();
            let moves: Vec<shakmaty::Move> = sans
                .iter()
                .map(|san| {
                    let m = rules::parse_san(&pos, san).unwrap();
                    pos.play_unchecked(m);
                    m
                })
                .collect();
            themes_held(&start, &moves)
        };
        let seventh = (Theme::RookOnSeventh, Color::White);
        assert!(line(&["Rd7"]).contains(&seventh));
        assert!(!line(&["Rd7", "g6", "Rd1", "Kg7"]).contains(&seventh));
        assert!(line(&["Rd7", "g6", "Kf1", "Kg7", "Rd1"]).contains(&seventh));
    }

    #[test]
    fn looking_for_one_theme_finds_what_listing_them_all_does() {
        random::check(80, |rng| {
            let start = rules::default_position(Variant::Chess);
            let mut pos = start.clone();
            let mut moves = Vec::new();
            for _ in 0..rng.below(150) {
                let Some(m) = rng.pick(&pos.legal_moves()).copied() else {
                    break;
                };
                moves.push(m);
                pos.play_unchecked(m);
            }
            let code = crate::gamedb::encode_line(&start, &moves).unwrap();
            let held = themes_held(&start, &moves);
            for theme in Theme::ALL {
                for color in Color::ALL {
                    assert_eq!(
                        theme.held_in(&start, &code, |side| side == color),
                        Some(held.contains(&(theme, color)))
                    );
                }
                assert_eq!(
                    theme.held_in(&start, &code, |_| true),
                    Some(held.iter().any(|(one, _)| *one == theme))
                );
            }
        });
    }
}
