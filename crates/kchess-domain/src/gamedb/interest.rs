use shakmaty::variant::VariantPosition;
use shakmaty::{CastlingSide, Color, Move, Position as _, Role};

use crate::material;
use crate::result::GameResult;

const HELD_PLIES: usize = 4;
const SHORTEST: usize = 20;
const MOST_CHECKS: usize = 10;

#[derive(Clone, Copy, Debug)]
pub struct Played<'a> {
    pub start: &'a VariantPosition,
    pub moves: &'a [u8],
    pub outcome: GameResult,
    pub rating: Option<u16>,
}

#[derive(Default)]
struct Seen {
    leads: Vec<i32>,
    checks: usize,
    castled: [Option<CastlingSide>; 2],
    underpromoted: bool,
}

pub fn interest(game: &Played) -> u16 {
    let mut seen = Seen::default();
    let mut last = game.start.clone();
    super::walk_line(game.start, game.moves, |pos, played| {
        seen.see(pos, played);
        if seen.leads.len() == game.moves.len() {
            last.clone_from(pos);
            last.play_unchecked(*played);
        }
        true
    });
    seen.leads.push(lead(&last));
    let plies = seen.leads.len() - 1;
    if plies < SHORTEST {
        return 0;
    }
    let given = |side: Color| given_up(&seen.leads, side);
    let sacrifice = match game.outcome {
        GameResult::WhiteWins => 6 * given(Color::White).min(9),
        GameResult::BlackWins => 6 * given(Color::Black).min(9),
        _ => 3 * given(Color::White).max(given(Color::Black)).min(9),
    };
    let decisive = matches!(game.outcome, GameResult::WhiteWins | GameResult::BlackWins);
    let opposite = matches!(seen.castled, [Some(white), Some(black)] if white != black);
    let strength = i32::from(game.rating.unwrap_or(0)).saturating_sub(1000) / 100;
    let points = sacrifice
        + if decisive { 10 } else { 0 }
        + if last.is_checkmate() { 10 } else { 0 }
        + if opposite { 6 } else { 0 }
        + if seen.underpromoted { 8 } else { 0 }
        + seen.checks.min(MOST_CHECKS) as i32
        + strength.clamp(0, 18);
    u16::try_from(points).unwrap_or(0)
}

impl Seen {
    fn see(&mut self, pos: &VariantPosition, played: &Move) {
        self.leads.push(lead(pos));
        self.checks += usize::from(pos.is_check());
        let mover = usize::from(pos.turn() == Color::Black);
        if let Some(side) = played.castling_side() {
            self.castled[mover] = Some(side);
        }
        self.underpromoted |= played.promotion().is_some_and(|role| role != Role::Queen);
    }
}

fn lead(pos: &VariantPosition) -> i32 {
    material::of(pos.board(), Color::White) - material::of(pos.board(), Color::Black)
}

fn given_up(leads: &[i32], side: Color) -> i32 {
    let first = leads.first().copied().unwrap_or(0);
    leads
        .windows(HELD_PLIES)
        .map(|held| {
            let behind = |lead: &i32| side.fold_wb(first - lead, lead - first);
            held.iter().map(behind).min().unwrap_or(0)
        })
        .max()
        .unwrap_or(0)
        .max(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(moves: &str, outcome: GameResult, rating: Option<u16>) -> u16 {
        let game = crate::pgn::parse_pgn(moves).remove(0);
        let stored = super::super::store(&game).expect("stored");
        let start = super::super::start_of(None).expect("the start");
        interest(&Played {
            start: &start,
            moves: &stored.moves,
            outcome,
            rating,
        })
    }

    const OPERA: &str = "1. e4 e5 2. Nf3 d6 3. d4 Bg4 4. dxe5 Bxf3 5. Qxf3 dxe5 6. Bc4 Nf6 7. Qb3 Qe7 \
        8. Nc3 c6 9. Bg5 b5 10. Nxb5 cxb5 11. Bxb5+ Nbd7 12. O-O-O Rd8 13. Rxd7 Rxd7 14. Rd1 Qe6 \
        15. Bxd7+ Nxd7 16. Qb8+ Nxb8 17. Rd8# 1-0";
    const QUIET: &str = "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Bxc6 dxc6 5. O-O Bd6 6. d3 Nf6 7. Nbd2 O-O \
        8. Nc4 Re8 9. Re1 Bg4 10. h3 Bh5 11. Bg5 h6 1/2-1/2";

    #[test]
    fn a_game_won_by_sacrifice_outranks_a_quiet_draw_between_stronger_players() {
        let opera = score(OPERA, GameResult::WhiteWins, None);
        let quiet = score(QUIET, GameResult::Draw, Some(2700));
        assert!(opera > quiet, "{opera} {quiet}");
        assert!(opera > score(OPERA, GameResult::Draw, None));
    }

    #[test]
    fn stronger_players_rank_first_among_equal_games_and_a_stub_ranks_last() {
        assert!(
            score(QUIET, GameResult::Draw, Some(2700)) > score(QUIET, GameResult::Draw, Some(1200))
        );
        assert_eq!(
            score("1. f3 e5 2. g4 Qh4# 0-1", GameResult::BlackWins, Some(2700)),
            0
        );
    }

    #[test]
    fn a_trade_in_progress_gives_nothing_up() {
        assert_eq!(given_up(&[0, 0, -9, 0, 0, 0], Color::White), 0);
        assert_eq!(given_up(&[0, -3, -3, -3, -3, 0], Color::White), 3);
        assert_eq!(given_up(&[0, -3, -3, -3, -3, 0], Color::Black), 0);
    }
}
