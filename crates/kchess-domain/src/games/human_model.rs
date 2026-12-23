use serde::{Deserialize, Serialize};
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Color, Move, Position as _, Role, Square};

pub const SQUARES: usize = 64;
pub const PLANES: usize = 12;
pub const TOKENS: usize = SQUARES * PLANES;
pub const POLICY: usize = SQUARES * SQUARES + PROMOTIONS;
const PROMOTIONS: usize = 8 * 8 * PROMOTED.len();
const PROMOTED: [Role; 4] = [Role::Queen, Role::Rook, Role::Bishop, Role::Knight];
const LOWEST: u32 = 600;
const HIGHEST: u32 = 2600;
const TOO_RARE_TO_PLAY: f64 = 0.01;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HumanChance {
    pub uci: String,
    pub san: String,
    pub share: f64,
}

pub fn rating(rating: u32) -> f32 {
    rating.clamp(LOWEST, HIGHEST) as f32
}

pub fn position(fen: Option<&str>, moves: &[String]) -> Option<Chess> {
    let mut pos = match fen {
        None => Chess::default(),
        Some(fen) => fen
            .parse::<Fen>()
            .ok()?
            .into_position(CastlingMode::Standard)
            .ok()?,
    };
    for uci in moves {
        let played = uci.parse::<UciMove>().ok()?.to_move(&pos).ok()?;
        pos.play_unchecked(played);
    }
    Some(pos)
}

fn seen_by(mover: Color, square: Square) -> usize {
    usize::from(match mover {
        Color::White => square,
        Color::Black => square.flip_vertical(),
    })
}

pub fn tokens(pos: &Chess) -> Vec<f32> {
    let mover = pos.turn();
    let mut tokens = vec![0.; TOKENS];
    for (square, piece) in pos.board() {
        let side = if piece.color == mover { 0 } else { PLANES / 2 };
        let plane = side + usize::from(piece.role) - 1;
        tokens[seen_by(mover, square) * PLANES + plane] = 1.;
    }
    tokens
}

fn policy_index(played: Move, mover: Color) -> Option<usize> {
    let UciMove::Normal {
        from,
        to,
        promotion,
    } = played.to_uci(CastlingMode::Standard)
    else {
        return None;
    };
    let Some(promotion) = promotion else {
        return Some(seen_by(mover, from) * SQUARES + seen_by(mover, to));
    };
    let piece = PROMOTED.iter().position(|role| *role == promotion)?;
    let files = usize::from(from.file()) * 8 + usize::from(to.file());
    Some(SQUARES * SQUARES + files * PROMOTED.len() + piece)
}

pub fn chances(pos: &Chess, policy: &[f32]) -> Vec<HumanChance> {
    let scored: Vec<(Move, f64)> = pos
        .legal_moves()
        .into_iter()
        .filter_map(|played| {
            let score = *policy.get(policy_index(played, pos.turn())?)?;
            score.is_finite().then_some((played, f64::from(score)))
        })
        .collect();
    let highest = scored
        .iter()
        .map(|(_, score)| *score)
        .fold(f64::NEG_INFINITY, f64::max);
    let total: f64 = scored
        .iter()
        .map(|(_, score)| (score - highest).exp())
        .sum();
    let mut chances: Vec<HumanChance> = scored
        .into_iter()
        .map(|(played, score)| HumanChance {
            uci: played.to_uci(CastlingMode::Standard).to_string(),
            san: shakmaty::san::SanPlus::from_move(pos.clone(), played).to_string(),
            share: (score - highest).exp() / total,
        })
        .collect();
    chances.sort_by(|a, b| b.share.total_cmp(&a.share));
    chances
}

pub fn choose(chances: &[HumanChance], roll: f64) -> Option<&str> {
    let played: Vec<&HumanChance> = chances
        .iter()
        .enumerate()
        .filter(|(at, chance)| *at == 0 || chance.share >= TOO_RARE_TO_PLAY)
        .map(|(_, chance)| chance)
        .collect();
    let total: f64 = played.iter().map(|chance| chance.share).sum();
    let mut left = roll.clamp(0., 1.) * total;
    for chance in &played {
        if left < chance.share {
            return Some(&chance.uci);
        }
        left -= chance.share;
    }
    played.last().map(|chance| chance.uci.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(fen: &str) -> Chess {
        position(Some(fen), &[]).expect("a legal position")
    }

    fn favouring(indices: &[usize]) -> Vec<f32> {
        let mut policy = vec![0.; POLICY];
        for index in indices {
            policy[*index] = 20.;
        }
        policy
    }

    fn square(name: &str) -> usize {
        usize::from(name.parse::<Square>().expect("a square"))
    }

    #[test]
    fn both_sides_see_the_start_from_their_own_edge() {
        let white = tokens(&Chess::default());
        let black = tokens(&at(
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1",
        ));
        assert_eq!(white, black);
        assert_eq!(white.iter().sum::<f32>(), 32.);
        assert_eq!(white[square("e1") * PLANES + 5], 1., "the mover's king");
        assert_eq!(white[square("d8") * PLANES + 10], 1., "the other queen");
    }

    #[test]
    fn a_move_is_read_from_the_movers_side() {
        let e4 = favouring(&[square("e2") * 64 + square("e4")]);
        assert_eq!(chances(&Chess::default(), &e4)[0].san, "e4");
        let after = position(None, &["e2e4".into()]).expect("legal");
        assert_eq!(chances(&after, &e4)[0].uci, "e7e5");
    }

    #[test]
    fn castling_and_each_promotion_have_their_own_place() {
        let castling = at("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1");
        let short = favouring(&[square("e1") * 64 + square("g1")]);
        assert_eq!(chances(&castling, &short)[0].san, "O-O");
        let promoting = at("3r4/2P4k/8/8/8/8/6K1/8 w - - 0 1");
        for (piece, san) in ["cxd8=Q", "cxd8=R", "cxd8=B", "cxd8=N"].iter().enumerate() {
            let policy = favouring(&[4096 + (2 * 8 + 3) * 4 + piece]);
            assert_eq!(chances(&promoting, &policy)[0].san, *san);
        }
    }

    #[test]
    fn only_legal_moves_share_the_chances() {
        let found = chances(&Chess::default(), &vec![1.; POLICY]);
        assert_eq!(found.len(), 20);
        assert!((found.iter().map(|chance| chance.share).sum::<f64>() - 1.).abs() < 1e-9);
        let mated = at("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1");
        assert!(chances(&mated, &vec![1.; POLICY]).is_empty());
        assert!(chances(&Chess::default(), &[f32::NAN; POLICY]).is_empty());
    }

    #[test]
    fn a_move_is_drawn_by_its_share_and_a_freak_move_never() {
        let chance = |uci: &str, share| HumanChance {
            uci: uci.into(),
            san: uci.into(),
            share,
        };
        let offered = [
            chance("e2e4", 0.6),
            chance("d2d4", 0.395),
            chance("a2a3", 0.005),
        ];
        assert_eq!(choose(&offered, 0.), Some("e2e4"));
        assert_eq!(choose(&offered, 0.59), Some("e2e4"));
        assert_eq!(choose(&offered, 0.7), Some("d2d4"));
        assert_eq!(choose(&offered, 1.), Some("d2d4"));
        assert_eq!(choose(&[], 0.5), None);
        assert_eq!(choose(&[chance("a2a3", 0.001)], 0.5), Some("a2a3"));
    }
}
