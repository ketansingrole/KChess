use serde::Serialize;
use shakmaty::variant::VariantPosition;
use shakmaty::{CastlingMode, Position};

use crate::js;
use crate::rules;
use crate::variant::Variant;

#[derive(Debug, Serialize, Clone, PartialEq, schemars::JsonSchema)]
pub struct ReplayedMove {
    pub uci: String,
    pub san: String,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Replay {
    pub played: Vec<ReplayedMove>,
    pub fen: String,
}

pub fn replay_setup<S: AsRef<str>>(variant: Variant, fen: &str, moves: &[S]) -> Option<Replay> {
    Some(replay_from(rules::setup_start(variant, fen)?, moves))
}

pub(crate) fn replay_from<S: AsRef<str>>(mut pos: VariantPosition, moves: &[S]) -> Replay {
    let played = play_line(&mut pos, moves, true);
    Replay {
        fen: rules::make_fen(&pos),
        played,
    }
}

pub fn replay_setup_count<S: AsRef<str>>(
    variant: Variant,
    fen: &str,
    moves: &[S],
) -> Option<usize> {
    let mut pos = rules::setup_start(variant, fen)?;
    Some(count_line(&mut pos, moves))
}

pub(crate) fn replay_setup_turn<S: AsRef<str>>(
    variant: Variant,
    fen: &str,
    moves: &[S],
) -> Option<(usize, shakmaty::Color)> {
    let mut pos = rules::setup_start(variant, fen)?;
    let count = count_line(&mut pos, moves);
    Some((count, pos.turn()))
}

fn play_line<S: AsRef<str>>(
    pos: &mut VariantPosition,
    moves: &[S],
    trim: bool,
) -> Vec<ReplayedMove> {
    let mut played = Vec::with_capacity(moves.len());
    for uci in moves {
        let text = uci.as_ref();
        let parsed = if trim { js::trim(text) } else { text };
        let Some(m) = rules::parse_uci(parsed).and_then(|u| rules::legal_move(pos, u)) else {
            break;
        };
        let san = rules::san_and_play(pos, m);
        played.push(ReplayedMove {
            uci: text.to_string(),
            san,
        });
    }
    played
}

fn count_line<S: AsRef<str>>(pos: &mut VariantPosition, moves: &[S]) -> usize {
    for (count, uci) in moves.iter().enumerate() {
        let Some(m) =
            rules::parse_uci(js::trim(uci.as_ref())).and_then(|u| rules::legal_move(pos, u))
        else {
            return count;
        };
        pos.play_unchecked(m);
    }
    moves.len()
}

#[derive(Debug, Serialize, Clone, PartialEq, schemars::JsonSchema)]
pub struct ReplayedPosition {
    pub fen: String,
    pub turn: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<&'static str>,
}

fn end_of(pos: &VariantPosition) -> Option<&'static str> {
    if let Some(end) = variant_end_of(pos) {
        return Some(end);
    }
    let legal_empty = pos.legal_moves().is_empty();
    let checkmate = !pos.is_variant_end() && pos.is_check() && legal_empty;
    let stalemate = !pos.is_variant_end() && !pos.is_check() && legal_empty;
    if checkmate {
        Some("checkmate")
    } else if stalemate || pos.is_insufficient_material() {
        Some("draw")
    } else {
        None
    }
}

fn describe(pos: &VariantPosition) -> ReplayedPosition {
    ReplayedPosition {
        fen: rules::make_fen(pos),
        turn: crate::color::name(pos.turn()),
        end: end_of(pos),
    }
}

fn antichess_side_to_move_has_won(pos: &VariantPosition) -> bool {
    pos.us().is_empty() || pos.legal_moves().is_empty()
}

fn variant_end_of(pos: &VariantPosition) -> Option<&'static str> {
    if matches!(
        pos,
        VariantPosition::Chess(_) | VariantPosition::Crazyhouse(_)
    ) {
        return None;
    }
    let ended = match pos {
        VariantPosition::Antichess(_) => antichess_side_to_move_has_won(pos),
        _ => pos.is_variant_end(),
    };
    if !ended {
        return None;
    }
    if let VariantPosition::Antichess(_) = pos {
        return Some("won");
    }
    Some(match pos.variant_outcome() {
        shakmaty::Outcome::Known(shakmaty::KnownOutcome::Decisive { winner })
            if winner == pos.turn() =>
        {
            "won"
        }
        shakmaty::Outcome::Known(shakmaty::KnownOutcome::Decisive { .. }) => "checkmate",
        _ => "draw",
    })
}

pub fn replay_positions<S: AsRef<str>>(fen: &str, moves: &[S]) -> Vec<ReplayedPosition> {
    replay_positions_in(Variant::Standard, fen, moves)
}

pub fn replay_positions_in<S: AsRef<str>>(
    variant: Variant,
    fen: &str,
    moves: &[S],
) -> Vec<ReplayedPosition> {
    let Some(mut pos) = rules::setup_start(variant, fen) else {
        return Vec::new();
    };
    let mut positions = Vec::with_capacity(moves.len() + 1);
    positions.push(describe(&pos));
    for uci in moves {
        let Some(m) = rules::parse_uci(uci.as_ref()).and_then(|u| rules::legal_move(&pos, u))
        else {
            break;
        };
        pos.play_unchecked(m);
        positions.push(describe(&pos));
    }
    positions
}

pub(crate) fn replay_turns_in<S: AsRef<str>>(
    variant: Variant,
    fen: &str,
    moves: &[S],
    with_end: bool,
) -> Vec<(bool, Option<&'static str>)> {
    let Some(mut pos) = rules::setup_start(variant, fen) else {
        return Vec::new();
    };
    let state = |pos: &VariantPosition| {
        let described = if with_end { end_of(pos) } else { None };
        (pos.turn().is_white(), described)
    };
    let mut turns = Vec::with_capacity(moves.len() + 1);
    turns.push(state(&pos));
    for uci in moves {
        let Some(m) = rules::parse_uci(uci.as_ref()).and_then(|u| rules::legal_move(&pos, u))
        else {
            break;
        };
        pos.play_unchecked(m);
        turns.push(state(&pos));
    }
    turns
}

pub fn fen_after<S: AsRef<str>>(fen: &str, moves: &[S], count: usize) -> Option<String> {
    fen_after_in(Variant::Standard, fen, moves, count)
}

pub fn fen_after_in<S: AsRef<str>>(
    variant: Variant,
    fen: &str,
    moves: &[S],
    count: usize,
) -> Option<String> {
    let mut pos = rules::setup_start(variant, fen)?;
    for uci in moves.iter().take(count) {
        let m = rules::parse_uci(uci.as_ref()).and_then(|u| rules::legal_move(&pos, u))?;
        pos.play_unchecked(m);
    }
    Some(rules::make_fen(&pos))
}

pub fn replay_positions_count<S: AsRef<str>>(fen: &str, moves: &[S]) -> usize {
    replay_positions_count_in(Variant::Standard, fen, moves)
}

pub fn replay_positions_count_in<S: AsRef<str>>(variant: Variant, fen: &str, moves: &[S]) -> usize {
    let Some(mut pos) = rules::setup_start(variant, fen) else {
        return 0;
    };
    for (count, uci) in moves.iter().enumerate() {
        let Some(m) = rules::parse_uci(uci.as_ref()).and_then(|u| rules::legal_move(&pos, u))
        else {
            return count + 1;
        };
        pos.play_unchecked(m);
    }
    moves.len() + 1
}

pub fn engine_line<S: AsRef<str>>(fen: &str, moves: &[S], chess960: bool) -> Option<Vec<String>> {
    let mut pos = rules::standard_from_fen(fen)?;
    let mode = if chess960 {
        CastlingMode::Chess960
    } else {
        CastlingMode::Standard
    };
    moves
        .iter()
        .map(|uci| {
            let m = rules::parse_uci(uci.as_ref()).and_then(|u| rules::legal_move(&pos, u))?;
            let text = m.to_uci(mode).to_string();
            pos.play_unchecked(m);
            Some(text)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    #[test]
    fn replays_until_the_first_illegal_move() {
        let replay =
            replay_setup(Variant::Standard, START, &["e2e4", "e7e5", "e1e3", "d2d4"]).unwrap();
        assert_eq!(
            replay
                .played
                .iter()
                .map(|m| m.san.as_str())
                .collect::<Vec<_>>(),
            ["e4", "e5"]
        );
        assert_eq!(
            replay_setup_count(Variant::Standard, START, &["e2e4", "e7e5", "e1e3"]),
            Some(2)
        );
    }

    #[test]
    fn engine_line_spells_castling_for_the_engine_mode() {
        let line = [
            "e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6", "e1h1", "f8c5", "e1g1",
        ];
        let standard = engine_line(START, &line[..8], false).unwrap();
        assert_eq!(standard[6], "e1g1");
        let chess960 = engine_line(START, &line[..8], true).unwrap();
        assert_eq!(chess960[6], "e1h1");
        let mut typed = line;
        typed[6] = "e1g1";
        assert_eq!(engine_line(START, &typed[..8], true).unwrap()[6], "e1h1");
        assert_eq!(engine_line(START, &line, false), None);
    }

    #[test]
    fn stalemate_and_bare_kings_are_draws() {
        let stalemate = replay_positions("k7/8/1Q6/8/8/8/8/K7 w - - 0 1", &["b6c7"]);
        assert_eq!(stalemate[0].end, None);
        assert_eq!(stalemate[1].end, Some("draw"));
        let bare = replay_positions("k7/8/8/8/8/8/1q6/K7 w - - 0 1", &["a1b2"]);
        assert_eq!(bare[1].end, Some("draw"));
    }

    #[test]
    fn positions_mark_checkmate() {
        let positions = replay_positions(START, &["f2f3", "e7e5", "g2g4", "d8h4"]);
        assert_eq!(positions.len(), 5);
        assert_eq!(positions[4].end, Some("checkmate"));
        assert_eq!(
            replay_positions_count(START, &["f2f3", "e7e5", "g2g4", "d8h4"]),
            5
        );
        assert_eq!(replay_positions_count(START, &["e2e4", "e7e5", "e1e3"]), 3);
        assert_eq!(replay_positions_count("not a fen", &["e2e4"]), 0);
    }
}

#[cfg(test)]
mod variant_tests {
    use super::*;

    const NO_MOVES: &[&str] = &[];

    #[test]
    fn an_exploded_king_is_checkmate_for_the_side_to_move_in_atomic() {
        let fen = "rnbqkbnr/pppp1ppp/8/4p2Q/8/4P3/PPPP1PPP/RNB1KBNR w KQkq - 0 3";
        let atomic = replay_positions_in(Variant::Atomic, fen, &["h5f7"]);
        assert_eq!(atomic.len(), 2);
        assert_eq!(atomic[1].end, Some("checkmate"));
        assert_eq!(replay_positions(fen, &["h5f7"])[1].end, None);
    }

    #[test]
    fn an_antichess_side_left_without_pieces_to_move_has_won() {
        let last = "8/8/8/8/8/1p6/P7/8 w - - 0 1";
        let antichess = replay_positions_in(Variant::Antichess, last, &["a2b3"]);
        assert_eq!(antichess[1].end, Some("won"));
        assert_eq!(antichess[1].turn, "black");
    }

    #[test]
    fn an_antichess_side_left_without_moves_has_won() {
        let blocked = "8/p7/P7/8/8/8/8/8 b - - 0 1";
        assert_eq!(
            replay_positions_in(Variant::Antichess, blocked, NO_MOVES)[0].end,
            Some("won")
        );
    }

    #[test]
    fn antichess_goes_on_while_only_the_side_not_to_move_has_no_pieces() {
        let bare = "8/8/8/8/8/8/8/k7 b - - 0 1";
        assert_eq!(
            replay_positions_in(Variant::Antichess, bare, NO_MOVES)[0].end,
            None
        );
    }

    #[test]
    fn a_king_already_on_the_hill_has_won_for_the_side_to_move() {
        let hill = "8/8/8/8/4K3/8/8/k7 w - - 0 1";
        assert_eq!(
            replay_positions_in(Variant::KingOfTheHill, hill, NO_MOVES)[0].end,
            Some("won")
        );
        assert_eq!(
            crate::records::review::end_eval("won", "black"),
            crate::records::review::Score::Mate(-1.0)
        );
    }

    #[test]
    fn a_drop_replays_in_crazyhouse_and_not_in_standard_chess() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[P] w KQkq - 0 1";
        assert_eq!(
            replay_positions_in(Variant::Crazyhouse, start, &["P@e4"]).len(),
            2
        );
        assert_eq!(replay_positions(start, &["P@e4"]).len(), 1);
    }
}
