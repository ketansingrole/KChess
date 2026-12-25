use shakmaty::variant::VariantPosition;
use shakmaty::{Color, Move, Position as _, Role, Square};

const SQUARE_BITS: u32 = 7;
const ON_THE_TRAIL: u64 = 1 << 6;
pub const MOST_SQUARES: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manoeuvre {
    role: Role,
    trails: [u64; 2],
    mask: u64,
}

fn step(trail: u64, square: Square) -> u64 {
    trail << SQUARE_BITS | ON_THE_TRAIL | u64::from(u8::from(square))
}

impl Manoeuvre {
    pub fn parse(text: &str) -> Option<Manoeuvre> {
        let mut letters = text.chars().filter(|c| c.is_alphanumeric());
        let role = match letters.next()? {
            'N' | 'n' => Role::Knight,
            'B' => Role::Bishop,
            'R' | 'r' => Role::Rook,
            'Q' | 'q' => Role::Queen,
            'K' | 'k' => Role::King,
            _ => return None,
        };
        let rest: Vec<char> = letters.map(|c| c.to_ascii_lowercase()).collect();
        if !rest.len().is_multiple_of(2) {
            return None;
        }
        let squares: Vec<Square> = rest
            .chunks(2)
            .map(|pair| pair.iter().collect::<String>().parse().ok())
            .collect::<Option<_>>()?;
        if !(2..=MOST_SQUARES).contains(&squares.len())
            || squares.windows(2).any(|pair| pair[0] == pair[1])
        {
            return None;
        }
        let trail = |seen: fn(Square) -> Square| {
            squares
                .iter()
                .fold(0, |trail, &square| step(trail, seen(square)))
        };
        Some(Manoeuvre {
            role,
            trails: [trail(|square| square), trail(Square::flip_vertical)],
            mask: (1 << (SQUARE_BITS * squares.len() as u32)) - 1,
        })
    }

    fn wanted(&self, color: Color) -> u64 {
        self.trails[usize::from(color.is_black())]
    }

    pub fn played(
        &self,
        start: &VariantPosition,
        code: &[u8],
        by: impl Fn(Color) -> bool,
    ) -> Option<bool> {
        let mut trails = [0u64; 64];
        let mut found = false;
        let read = super::walk_line(start, code, |pos, m| {
            let color = pos.turn();
            let travelled = travelled(m, color)
                .into_iter()
                .map(|(role, from, to)| {
                    let before = match std::mem::take(&mut trails[usize::from(from)]) {
                        0 => step(0, from),
                        trail => trail,
                    };
                    (role, to, step(before, to))
                })
                .collect::<Vec<_>>();
            for (role, to, after) in travelled {
                trails[usize::from(to)] = after;
                found |= role == self.role && after & self.mask == self.wanted(color) && by(color);
            }
            if m.is_promotion() {
                trails[usize::from(m.to())] = 0;
            }
            !found
        });
        read.then_some(found)
    }
}

fn travelled(m: &Move, color: Color) -> Vec<(Role, Square, Square)> {
    match (m.castling_side(), *m) {
        (Some(side), Move::Castle { king, rook }) => vec![
            (Role::King, king, side.king_to(color)),
            (Role::Rook, rook, side.rook_to(color)),
        ],
        _ => m
            .from()
            .map(|from| (m.role(), from, m.to()))
            .into_iter()
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamedb::{encode_line, start_of};
    use crate::rules;

    fn played(manoeuvre: &str, sans: &str) -> bool {
        played_from(&start_of(None).unwrap(), manoeuvre, sans)
    }

    fn played_from(start: &VariantPosition, manoeuvre: &str, sans: &str) -> bool {
        let mut pos = start.clone();
        let moves: Vec<Move> = sans
            .split(' ')
            .map(|san| {
                let m = rules::parse_san(&pos, san).unwrap();
                pos.play_unchecked(m);
                m
            })
            .collect();
        Manoeuvre::parse(manoeuvre)
            .unwrap()
            .played(start, &encode_line(start, &moves).unwrap(), |_| true)
            .unwrap()
    }

    #[test]
    fn a_manoeuvre_is_one_piece_going_from_square_to_square() {
        let ruy = "e4 e5 Nf3 Nc6 Bb5 a6 Ba4 Nf6 O-O Be7 Re1 b5 Bb3 d6 c3 O-O h3 Nb8 d4 Nbd7 \
                   Nbd2 Bb7 Bc2 Re8 Nf1 Bf8 Ng3 g6";
        assert!(played("Nb1-d2-f1-g3", ruy));
        assert!(played("Nd2 f1 g3", ruy));
        assert!(played("Bb5a4b3c2", ruy));
        assert!(!played("Nf3-d2-f1", ruy));
        assert!(!played("Nb1-d2-g3", ruy));
    }

    #[test]
    fn it_is_found_for_black_with_the_board_turned() {
        let breyer = "e4 e5 Nf3 Nc6 Bb5 a6 Ba4 Nf6 O-O Be7 Re1 b5 Bb3 O-O h3 Nb8 d4 d6 c3 Nbd7";
        assert!(played("Nb1-c3-b1-d2", breyer));
        assert!(played("Rh1-f1-e1", breyer));
    }

    #[test]
    fn a_captured_piece_leaves_no_trail() {
        let traded = "e4 d5 exd5 Qxd5 Nc3 Qa5 Nf3 Nf6 d4 Bg4 Bd2 Bxf3 Qxf3 Nc6 Qe2";
        assert!(played("Qd1-f3-e2", traded));
        assert!(!played("Bc1-g5-f3", traded));
        assert!(!played("Bc8-g4-f3-e2", traded));
    }

    #[test]
    fn a_king_castling_onto_its_rooks_square_keeps_its_own_trail() {
        let start = start_of(Some("4k3/8/8/8/8/8/8/5KR1 w G - 0 1")).unwrap();
        let castled = "O-O Ke7 Kh1 Kd7 Re1";
        assert!(played_from(&start, "Kf1-g1-h1", castled));
        assert!(played_from(&start, "Rg1-f1-e1", castled));
        assert!(!played_from(&start, "Rf1-g1-f1", castled));
    }

    #[test]
    fn what_is_not_a_manoeuvre_is_refused() {
        for text in [
            "",
            "N",
            "Nf3",
            "Nf3-f3",
            "Nf3-d",
            "e2-e4",
            "Xf3-d2",
            "Nf3-j9",
            "Na1b3a1b3a1b3a1b3a1",
        ] {
            assert_eq!(Manoeuvre::parse(text), None, "{text}");
        }
        assert!(Manoeuvre::parse("nf3 → d2 → f1").is_some());
    }
}
