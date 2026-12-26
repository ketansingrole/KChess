use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::decode::{Loose, Object, object, present};
use shakmaty::variant::VariantPosition;
use shakmaty::{Position as _, Role};

use crate::variant::Variant;
use crate::{js, position, rules};

crate::wire_enum!(#[doc = "How far from your Lichess puzzle rating the next puzzle is aimed."] PuzzleDifficulty, PUZZLE_DIFFICULTIES {
    Easiest = "easiest",
    Easier = "easier",
    Normal = "normal",
    Harder = "harder",
    Hardest = "hardest",
});

impl PuzzleDifficulty {
    pub const fn offset(self) -> f64 {
        match self {
            PuzzleDifficulty::Easiest => -600.0,
            PuzzleDifficulty::Easier => -300.0,
            PuzzleDifficulty::Normal => 0.0,
            PuzzleDifficulty::Harder => 300.0,
            PuzzleDifficulty::Hardest => 600.0,
        }
    }
}

crate::wire_enum!(#[doc = "Where a training puzzle came from: Lichess unrated, the downloaded database, or Lichess rated."] PuzzleTrainMode, PUZZLE_TRAIN_MODES {
    Practice = "practice",
    Offline = "offline",
    Rated = "rated",
});

crate::union!(
    PuzzleColor {
        Random = "random",
        White = "white",
        Black = "black",
    }
);

impl PuzzleColor {
    pub const fn side(self) -> Option<shakmaty::Color> {
        match self {
            PuzzleColor::Random => None,
            PuzzleColor::White => Some(shakmaty::Color::White),
            PuzzleColor::Black => Some(shakmaty::Color::Black),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Puzzle {
    pub id: String,
    pub fen: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_move: Option<String>,
    pub solution: Vec<String>,
    #[serde(with = "crate::js::number")]
    #[schemars(with = "f64")]
    pub rating: f64,
    pub themes: Vec<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::js::number::option"
    )]
    #[schemars(with = "Option<f64>")]
    pub plays: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    #[serde(default, skip_serializing_if = "Variant::is_standard")]
    pub variant: Variant,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum PuzzleStatus {
    #[default]
    Playing,
    Solved,
    Failed,
    Revealed,
}

impl PuzzleStatus {
    pub fn is_over(self) -> bool {
        self != PuzzleStatus::Playing
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleState {
    pub fen: String,
    pub index: f64,
    pub status: PuzzleStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_move: Option<Vec<String>>,
    pub sans: Vec<String>,
    #[serde(default, skip_serializing_if = "Variant::is_standard")]
    pub variant: Variant,
}

fn position_of(state: &PuzzleState) -> Option<VariantPosition> {
    rules::setup_start(state.variant, &state.fen)
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayerMove {
    pub state: PuzzleState,
    pub correct: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<String>,
}

type Strings = Loose<Vec<Loose<String>>>;

fn strings_of(strings: Strings) -> Vec<String> {
    strings
        .0
        .into_iter()
        .flatten()
        .filter_map(|item| item.0)
        .collect()
}

#[derive(Deserialize)]
struct ApiAnswer {
    puzzle: Object<ApiPuzzle>,
    #[serde(default)]
    game: Object<ApiGame>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiPuzzle {
    #[serde(default)]
    id: Value,
    #[serde(default)]
    fen: Loose<String>,
    #[serde(default)]
    last_move: Loose<String>,
    #[serde(default, deserialize_with = "present")]
    initial_ply: Option<Value>,
    #[serde(default)]
    solution: Strings,
    #[serde(default)]
    rating: Value,
    #[serde(default)]
    themes: Strings,
    #[serde(default)]
    plays: Option<Value>,
}

#[derive(Deserialize)]
struct ApiGame {
    #[serde(default)]
    pgn: Loose<String>,
    #[serde(default)]
    id: Option<Value>,
}

fn is_move_number(token: &str) -> bool {
    let digits = token.trim_start_matches(|c: char| c.is_ascii_digit());
    digits.len() < token.len() && !digits.is_empty() && digits.bytes().all(|b| b == b'.')
}

fn expected_at<S: AsRef<str>>(solution: &[S], index: f64) -> Option<&str> {
    if index < 0.0 || index.fract() != 0.0 {
        return None;
    }
    solution
        .get(index as usize)
        .map(|uci| uci.as_ref())
        .filter(|uci| !uci.is_empty())
}

pub fn from_api(raw: &Value) -> Option<Value> {
    let answer: ApiAnswer = object(raw)?;
    let puzzle = answer.puzzle.0?;
    let game = answer.game.0;
    let mut fen = puzzle.fen.0;
    let mut last_move = puzzle.last_move.0;
    if fen.as_deref().is_none_or(str::is_empty) || last_move.as_deref().is_none_or(str::is_empty) {
        let start = rules::standard_from_fen(rules::INITIAL_FEN)?;
        let pgn = game.as_ref().and_then(|g| g.pgn.0.as_deref()).unwrap_or("");
        let sans: Vec<&str> = pgn
            .split(js::is_space)
            .filter(|token| !token.is_empty() && !is_move_number(token))
            .collect();
        let initial_ply = js::to_number(puzzle.initial_ply.as_ref());
        let end = super::js_slice_end(sans.len(), initial_ply + 1.0);
        let wanted = &sans[..end];
        let (_, line) = position::line(start.clone(), wanted, true);
        if line.len() < wanted.len() {
            return None;
        }
        last_move = line.last().map(|step| step.uci.clone()).or(last_move);
        fen = Some(
            line.last()
                .map_or_else(|| rules::make_fen(&start), |step| step.fen.clone()),
        );
    }
    let solution = strings_of(puzzle.solution);
    if solution.is_empty() {
        return None;
    }
    let mut out = Map::new();
    out.insert("id".into(), puzzle.id);
    out.insert("fen".into(), json!(fen));
    if let Some(last) = last_move {
        out.insert("lastMove".into(), json!(last));
    }
    out.insert("solution".into(), json!(solution));
    out.insert("rating".into(), puzzle.rating);
    out.insert("themes".into(), json!(strings_of(puzzle.themes)));
    if let Some(plays) = puzzle.plays {
        out.insert("plays".into(), plays);
    }
    if let Some(game_id) = game.and_then(|g| g.id) {
        out.insert("gameId".into(), game_id);
    }
    Some(Value::Object(out))
}

fn uci_squares(uci: &str) -> Option<(&str, &str)> {
    let b = uci.as_bytes();
    let square_ok =
        |file: u8, rank: u8| (b'a'..=b'h').contains(&file) && (b'1'..=b'8').contains(&rank);
    if !(b.len() == 4 || b.len() == 5) || !square_ok(b[0], b[1]) || !square_ok(b[2], b[3]) {
        return None;
    }
    if b.len() == 5 && !b"pnbrqkPNBRQK".contains(&b[4]) {
        return None;
    }
    Some((&uci[0..2], &uci[2..4]))
}

fn coords(square: &str) -> (i32, i32) {
    let mut bytes = square.bytes();
    let file = bytes.next().unwrap_or(b'a');
    let rank = bytes.next().unwrap_or(b'1');
    (
        i32::from(file) - i32::from(b'a'),
        i32::from(rank) - i32::from(b'1'),
    )
}

fn castling_side(pos: &VariantPosition, from: &str, to: &str) -> Option<char> {
    let board = pos.board();
    let piece = |square: &str| rules::parse_square(square).and_then(|sq| board.piece_at(sq));
    let (to_file, to_rank) = coords(to);
    let (from_file, from_rank) = coords(from);
    let delta = (to_file + 8 * to_rank) - (from_file + 8 * from_rank);
    if delta.abs() != 2 && piece(to).map(|p| p.color) != Some(pos.turn()) {
        return None;
    }
    if piece(from).map(|p| p.role) != Some(Role::King) {
        return None;
    }
    Some(if delta > 0 { 'h' } else { 'a' })
}

fn squares_for(pos: Option<&VariantPosition>, uci: &str) -> Option<Vec<String>> {
    let (from, to) = uci_squares(uci)?;
    match pos.and_then(|pos| castling_side(pos, from, to)) {
        None => Some(vec![from.to_string(), to.to_string()]),
        Some(side) => {
            let file = if side == 'h' { 'g' } else { 'c' };
            Some(vec![from.to_string(), format!("{file}{}", &from[1..2])])
        }
    }
}

fn drill_squares(
    state: &PuzzleState,
    pos: Option<&VariantPosition>,
    uci: &str,
) -> Option<Vec<String>> {
    match uci.split_once('@') {
        Some((_, to)) if !state.variant.is_standard() && rules::parse_square(to).is_some() => {
            Some(vec![to.to_string(), to.to_string()])
        }
        _ => squares_for(pos, uci),
    }
}

pub fn move_squares(fen: &str, uci: &str) -> Option<Vec<String>> {
    let pos = rules::standard_from_fen(fen);
    squares_for(pos.as_ref(), uci)
}

pub fn start_puzzle(fen: &str, last_move: Option<&str>, variant: Variant) -> PuzzleState {
    PuzzleState {
        fen: fen.to_string(),
        index: 0.0,
        status: PuzzleStatus::Playing,
        last_move: last_move
            .filter(|uci| !uci.is_empty())
            .and_then(|uci| move_squares(fen, uci)),
        sans: Vec::new(),
        variant,
    }
}

fn apply_move(state: &PuzzleState, uci: &str) -> Option<PuzzleState> {
    let pos = position_of(state)?;
    apply_move_at(&pos, state, uci)
}

fn apply_move_at(pos: &VariantPosition, state: &PuzzleState, uci: &str) -> Option<PuzzleState> {
    let played = position::play_uci(pos, uci)?;
    let mut sans = state.sans.clone();
    sans.push(played.san);
    Some(PuzzleState {
        fen: played.position.fen,
        last_move: drill_squares(state, Some(pos), uci),
        sans,
        index: state.index,
        status: state.status,
        variant: state.variant,
    })
}

pub fn player_move(solution: &[String], state: PuzzleState, uci: &str) -> PlayerMove {
    let wrong = |state| PlayerMove {
        state,
        correct: false,
        reply: None,
    };
    let Some(expected) = expected_at(solution, state.index) else {
        return wrong(state);
    };
    if state.status != PuzzleStatus::Playing || state.index % 2.0 != 0.0 {
        return wrong(state);
    }
    let Some(pos) = position_of(&state) else {
        return wrong(state);
    };
    let Some(played) = position::play_uci(&pos, uci) else {
        return wrong(state);
    };
    let mates = played.position.checkmate;
    let same_move = position::play_uci(&pos, expected).is_some_and(|other| other.uci == played.uci);
    if !same_move && !mates {
        return wrong(state);
    }
    let Some(next) = apply_move_at(&pos, &state, uci) else {
        return wrong(state);
    };
    let index = state.index + 1.0;
    if mates || index >= solution.len() as f64 {
        return PlayerMove {
            state: PuzzleState {
                index,
                status: PuzzleStatus::Solved,
                ..next
            },
            correct: true,
            reply: None,
        };
    }
    PlayerMove {
        reply: solution.get(index as usize).cloned(),
        state: PuzzleState { index, ..next },
        correct: true,
    }
}

pub fn opponent_reply(state: PuzzleState, uci: &str) -> PuzzleState {
    match apply_move(&state, uci) {
        Some(next) => PuzzleState {
            index: state.index + 1.0,
            ..next
        },
        None => state,
    }
}

pub fn next_solution_squares(solution: &[String], state: &PuzzleState) -> Option<Vec<String>> {
    expected_at(solution, state.index)
        .and_then(|uci| drill_squares(state, position_of(state).as_ref(), uci))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_puzzle_without_its_last_move_starts_from_its_games_moves() {
        let raw = json!({
            "puzzle": {
                "id": "p1",
                "fen": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
                "initialPly": 1,
                "solution": ["g1f3"],
            },
            "game": { "pgn": "1. e4 e5 2. Nf3" },
        });
        let puzzle = from_api(&raw).unwrap();
        assert_eq!(puzzle["lastMove"], "e7e5");
        assert_eq!(
            puzzle["fen"],
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2"
        );
    }

    #[test]
    fn a_variant_drill_is_solved_by_its_rules() {
        let state = start_puzzle(
            "rnb1kbnr/ppp1pppp/8/q7/8/2N5/PPPP1PPP/R1BQKBNR[Pp] w KQkq - 2 4",
            None,
            Variant::Crazyhouse,
        );
        let squares = next_solution_squares(&["P@d4".to_string()], &state);
        assert_eq!(squares, Some(vec!["d4".to_string(), "d4".to_string()]));
        let played = player_move(&["P@d4".to_string()], state.clone(), "P@d4");
        assert!(played.correct);
        assert_eq!(played.state.status, PuzzleStatus::Solved);
        assert_eq!(played.state.sans, ["P@d4"]);
        assert_eq!(played.state.last_move, Some(vec!["d4".into(), "d4".into()]));
        let standard = PuzzleState {
            variant: Variant::Standard,
            ..state
        };
        assert!(!player_move(&["P@d4".to_string()], standard.clone(), "P@d4").correct);
        assert!(json!(standard).get("variant").is_none());
    }

    #[test]
    fn a_puzzle_whose_game_moves_are_illegal_is_refused() {
        let raw = json!({
            "puzzle": { "id": "p1", "initialPly": 3, "solution": ["g1f3"] },
            "game": { "pgn": "1. e4 e5 2. Nf6 Nc6" },
        });
        assert!(from_api(&raw).is_none());
    }

    #[test]
    fn both_squares_of_a_move_must_be_on_the_board() {
        for bad in ["e9e4", "z1e4", "e4e9", "e4i5", "e0e4", "e4", "e2e4qq"] {
            assert_eq!(uci_squares(bad), None, "{bad}");
        }
        assert_eq!(uci_squares("a1h8"), Some(("a1", "h8")));
    }

    #[test]
    fn a_king_two_squares_over_castles_on_either_side_for_either_colour() {
        let white = rules::standard_from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap();
        assert_eq!(castling_side(&white, "e1", "g1"), Some('h'));
        assert_eq!(castling_side(&white, "e1", "c1"), Some('a'));
        assert_eq!(castling_side(&white, "e1", "h1"), Some('h'));
        assert_eq!(castling_side(&white, "e1", "a1"), Some('a'));
        assert_eq!(castling_side(&white, "e1", "e2"), None);
        assert_eq!(castling_side(&white, "a1", "a3"), None);
        let black = rules::standard_from_fen("r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1").unwrap();
        assert_eq!(castling_side(&black, "e8", "g8"), Some('h'));
        assert_eq!(castling_side(&black, "e8", "c8"), Some('a'));
        assert_eq!(
            move_squares("r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1", "e8c8"),
            Some(vec!["e8".to_string(), "c8".to_string()])
        );
    }
}
