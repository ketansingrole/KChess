use serde::Serialize;
use shakmaty::variant::VariantPosition;
use shakmaty::{Color, Position};
use std::sync::OnceLock;

use crate::js;
use crate::position::{self, LegalMove};
use crate::squares::FILES;

const RANK_WORDS: [&str; 8] = [
    "one", "two", "three", "four", "five", "six", "seven", "eight",
];
const PHONETICS: [&str; 8] = [
    "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel",
];
const ROLE_WORDS: [&str; 9] = [
    "pawn", "pawns", "pond", "knight", "night", "bishop", "rook", "queen", "king",
];
const CONFIRM_WORDS: [&str; 4] = ["confirm", "yes", "yeah", "okay"];
const CANCEL_WORDS: [&str; 2] = ["cancel", "no"];
const CONFIRM_FILLER: [&str; 2] = ["play", "move"];
const REMOVE_WORDS: [&str; 4] = ["remove", "clear", "delete", "empty"];
crate::union!(
    GameCommand {
        Takeback = "takeback",
        NewGame = "newGame",
        Resign = "resign",
        Flip = "flip",
    }
);
crate::union!(
    AnalysisCommand {
        Back = "back",
        Forward = "forward",
        Start = "start",
        End = "end",
        Best = "best",
        Flip = "flip",
        Engine = "engine",
    }
);
const GAME_COMMANDS: [(&str, GameCommand); 6] = [
    ("take back", GameCommand::Takeback),
    ("undo", GameCommand::Takeback),
    ("new game", GameCommand::NewGame),
    ("resign", GameCommand::Resign),
    ("flip board", GameCommand::Flip),
    ("switch sides", GameCommand::Flip),
];
const ANALYSIS_COMMANDS: [(&str, AnalysisCommand); 18] = [
    ("back", AnalysisCommand::Back),
    ("go back", AnalysisCommand::Back),
    ("previous", AnalysisCommand::Back),
    ("undo", AnalysisCommand::Back),
    ("take back", AnalysisCommand::Back),
    ("forward", AnalysisCommand::Forward),
    ("next", AnalysisCommand::Forward),
    ("go forward", AnalysisCommand::Forward),
    ("first move", AnalysisCommand::Start),
    ("go to start", AnalysisCommand::Start),
    ("last move", AnalysisCommand::End),
    ("go to end", AnalysisCommand::End),
    ("best move", AnalysisCommand::Best),
    ("play best move", AnalysisCommand::Best),
    ("flip board", AnalysisCommand::Flip),
    ("toggle engine", AnalysisCommand::Engine),
    ("engine on", AnalysisCommand::Engine),
    ("engine off", AnalysisCommand::Engine),
];
crate::union!(
    PuzzleCommand {
        Next = "next",
        Retry = "retry",
        Hint = "hint",
        Back = "back",
        ShowMove = "showMove",
        RestartLine = "restartLine",
    }
);
const PUZZLE_COMMANDS: [(&str, PuzzleCommand); 12] = [
    ("next", PuzzleCommand::Next),
    ("next puzzle", PuzzleCommand::Next),
    ("retry", PuzzleCommand::Retry),
    ("try again", PuzzleCommand::Retry),
    ("restart", PuzzleCommand::Retry),
    ("hint", PuzzleCommand::Hint),
    ("show hint", PuzzleCommand::Hint),
    ("back", PuzzleCommand::Back),
    ("go back", PuzzleCommand::Back),
    ("previous", PuzzleCommand::Back),
    ("show move", PuzzleCommand::ShowMove),
    ("restart line", PuzzleCommand::RestartLine),
];
const EDITOR_PHRASE_KEYS: [&str; 15] = [
    "clear board",
    "empty board",
    "clear the board",
    "starting position",
    "start position",
    "reset board",
    "reset the board",
    "white to move",
    "white to play",
    "black to move",
    "black to play",
    "flip board",
    "flip the board",
    "analyze",
    "analysis",
];

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grammar {
    Coordinate,
    Move,
    Game,
    Editor,
    Analysis,
    Puzzle,
}

pub fn grammar(grammar: Grammar) -> &'static [String] {
    static LISTS: [OnceLock<Vec<String>>; 6] = [const { OnceLock::new() }; 6];
    let (index, build): (usize, fn() -> Vec<String>) = match grammar {
        Grammar::Coordinate => (0, coordinate_grammar),
        Grammar::Move => (1, move_grammar),
        Grammar::Game => (2, game_grammar),
        Grammar::Editor => (3, editor_grammar),
        Grammar::Analysis => (4, analysis_grammar),
        Grammar::Puzzle => (5, puzzle_grammar),
    };
    LISTS[index].get_or_init(build)
}

fn coordinate_grammar() -> Vec<String> {
    let mut out = Vec::new();
    for (file_index, file) in FILES.iter().enumerate() {
        for rank in 1..=8usize {
            let rank_word = RANK_WORDS[rank - 1];
            out.push(format!("{file} {rank_word}"));
            out.push(format!("{} {rank_word}", PHONETICS[file_index]));
        }
    }
    out.push("[unk]".into());
    out
}

fn move_role_words() -> Vec<String> {
    ROLE_WORDS
        .iter()
        .filter(|word| !matches!(**word, "night" | "pawns"))
        .map(|word| word.to_string())
        .collect()
}

fn move_grammar() -> Vec<String> {
    let mut out = coordinate_grammar();
    out.extend(move_role_words());
    out.extend(strings(&[
        "to",
        "from",
        "takes",
        "captures",
        "move",
        "play",
        "castle",
        "king side",
        "queen side",
        "promote",
        "promotion",
        "equals",
    ]));
    out.extend(strings(&CONFIRM_WORDS));
    out.extend(strings(&CANCEL_WORDS));
    out.extend(strings(&RANK_WORDS));
    out
}

fn game_grammar() -> Vec<String> {
    let mut out = move_grammar();
    out.extend(GAME_COMMANDS.iter().map(|(phrase, _)| phrase.to_string()));
    out
}

fn editor_grammar() -> Vec<String> {
    let mut out = coordinate_grammar();
    out.extend(move_role_words());
    out.extend(strings(&["white", "black", "on", "to"]));
    out.extend(strings(&REMOVE_WORDS));
    out.extend(strings(&EDITOR_PHRASE_KEYS));
    out
}

fn analysis_grammar() -> Vec<String> {
    let mut out = move_grammar();
    out.extend(
        ANALYSIS_COMMANDS
            .iter()
            .map(|(phrase, _)| phrase.to_string()),
    );
    out
}

fn puzzle_grammar() -> Vec<String> {
    commands_grammar(PuzzleCommand::ALL)
}

pub fn commands_grammar(commands: &[PuzzleCommand]) -> Vec<String> {
    let mut out = move_grammar();
    out.extend(
        PUZZLE_COMMANDS
            .iter()
            .filter(|(_, command)| commands.contains(command))
            .map(|(phrase, _)| phrase.to_string()),
    );
    out
}

fn file_word(word: &str) -> Option<&'static str> {
    Some(match word {
        "a" | "alpha" | "alfa" | "ay" => "a",
        "b" | "bravo" | "bee" => "b",
        "c" | "charlie" | "see" => "c",
        "d" | "delta" | "dee" => "d",
        "e" | "echo" => "e",
        "f" | "foxtrot" => "f",
        "g" | "golf" | "gee" => "g",
        "h" | "hotel" | "aitch" => "h",
        _ => return None,
    })
}

fn rank_word(word: &str) -> Option<&'static str> {
    Some(match word {
        "one" => "1",
        "two" => "2",
        "three" => "3",
        "four" => "4",
        "five" => "5",
        "six" => "6",
        "seven" => "7",
        "eight" => "8",
        _ => return None,
    })
}

fn role_word(word: &str) -> Option<&'static str> {
    Some(match word {
        "pawn" | "pawns" | "pond" => "pawn",
        "knight" | "night" => "knight",
        "bishop" => "bishop",
        "rook" => "rook",
        "queen" => "queen",
        "king" => "king",
        _ => return None,
    })
}

fn is_square(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 2 && (b'a'..=b'h').contains(&b[0]) && (b'1'..=b'8').contains(&b[1])
}

fn is_rank_digit(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 1 && (b'1'..=b'8').contains(&b[0])
}

fn is_source(s: &str) -> bool {
    let b = s.as_bytes();
    is_square(s)
        || (b.len() == 1 && ((b'a'..=b'h').contains(&b[0]) || (b'1'..=b'8').contains(&b[0])))
}

fn split_words(text: &str) -> Vec<String> {
    let cleaned: String = text
        .to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '.' | ',' | '!' | '?'))
        .collect();
    cleaned
        .split(js::is_space)
        .filter(|word| !word.is_empty() && *word != "[unk]")
        .map(String::from)
        .collect()
}

fn phrase(words: &[String]) -> String {
    words.join(" ")
}

fn tokens(text: &str) -> Vec<String> {
    let words = split_words(text);
    let mut out = Vec::new();
    let mut rest = &words[..];
    while let [word, tail @ ..] = rest {
        let word = word.as_str();
        let next = tail.first().map(String::as_str);
        let after = tail.get(1).map(String::as_str);
        let file = if word == "eight"
            && next.and_then(rank_word).is_some()
            && after.and_then(file_word).is_none()
        {
            Some("a")
        } else {
            file_word(word)
        };
        let rank = next
            .and_then(rank_word)
            .map(String::from)
            .or_else(|| next.filter(|n| is_rank_digit(n)).map(String::from));
        match (file, rank) {
            (Some(file), Some(rank)) => {
                out.push(format!("{file}{rank}"));
                rest = tail.get(1..).unwrap_or_default();
            }
            (file, _) => {
                out.push(
                    file.map(String::from)
                        .or_else(|| rank_word(word).map(String::from))
                        .unwrap_or_else(|| word.to_string()),
                );
                rest = tail;
            }
        }
    }
    out
}

pub fn game_command(text: &str) -> Option<GameCommand> {
    let mut key = phrase(&split_words(text));
    if key == "takeback" {
        key = "take back".into();
    }
    GAME_COMMANDS
        .iter()
        .find(|(phrase, _)| *phrase == key)
        .map(|(_, command)| *command)
}

pub fn analysis_command(text: &str) -> Option<AnalysisCommand> {
    let mut key = phrase(&split_words(text));
    if key == "takeback" {
        key = "take back".into();
    }
    ANALYSIS_COMMANDS
        .iter()
        .find(|(phrase, _)| *phrase == key)
        .map(|(_, command)| *command)
}

pub fn puzzle_command(text: &str) -> Option<PuzzleCommand> {
    let key = phrase(&split_words(text));
    PUZZLE_COMMANDS
        .iter()
        .find(|(phrase, _)| *phrase == key)
        .map(|(_, command)| *command)
}

pub fn spoken_choice(text: &str) -> Option<u8> {
    let normalized = js::trim(text).to_lowercase();
    let rank = rank_word(&normalized).map_or(normalized.clone(), String::from);
    is_rank_digit(&rank).then(|| rank.as_bytes()[0] - b'0')
}

pub fn spoken_square(text: &str) -> Option<String> {
    let words = tokens(text);
    match words.as_slice() {
        [only] if is_square(only) => Some(only.clone()),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum EditorAction {
    Clear,
    Start,
    Turn {
        color: String,
    },
    Flip,
    Analyze,
    Remove {
        square: String,
    },
    Place {
        square: String,
        color: String,
        role: &'static str,
    },
}

fn editor_phrase(key: &str) -> Option<EditorAction> {
    let turn = |color: &str| EditorAction::Turn {
        color: color.to_string(),
    };
    Some(match key {
        "clear board" | "empty board" | "clear the board" => EditorAction::Clear,
        "starting position" | "start position" | "reset board" | "reset the board" => {
            EditorAction::Start
        }
        "white to move" | "white to play" => turn("white"),
        "black to move" | "black to play" => turn("black"),
        "flip board" | "flip the board" => EditorAction::Flip,
        "analyze" | "analysis" => EditorAction::Analyze,
        _ => return None,
    })
}

pub fn spoken_edit(text: &str, color: &str) -> Option<EditorAction> {
    if let Some(fixed) = editor_phrase(&phrase(&split_words(text))) {
        return Some(fixed);
    }
    let mut words: Vec<String> = tokens(text)
        .into_iter()
        .filter(|w| !matches!(w.as_str(), "on" | "to" | "at" | "the"))
        .collect();
    let square = words.pop()?;
    if !is_square(&square) {
        return None;
    }
    let mut rest = words;
    if rest.len() == 1 && REMOVE_WORDS.contains(&rest[0].as_str()) {
        return Some(EditorAction::Remove { square });
    }
    let mut spoken_color: Option<String> = None;
    if matches!(rest.first().map(String::as_str), Some("white" | "black")) {
        spoken_color = Some(rest.remove(0));
    }
    match rest.as_slice() {
        [piece] => Some(EditorAction::Place {
            square,
            color: spoken_color.unwrap_or_else(|| color.to_string()),
            role: role_word(piece)?,
        }),
        _ => None,
    }
}

fn promotion_letter(role: &str) -> Option<&'static str> {
    Some(match role {
        "queen" => "q",
        "rook" => "r",
        "bishop" => "b",
        "knight" => "n",
        "king" => "k",
        _ => return None,
    })
}

#[derive(Clone, Copy)]
struct Spoken<'a> {
    castle_side: Option<&'static str>,
    dest: Option<&'a str>,
    role: Option<&'static str>,
    source: Option<&'a str>,
    capture: bool,
    promotion: Option<&'static str>,
}

fn matching_moves(pos: &VariantPosition, spoken: Spoken) -> Vec<(String, String)> {
    let white = pos.turn() == Color::White;
    let mut choices: Vec<(String, String)> = Vec::new();
    for LegalMove {
        from,
        to,
        role,
        promotion: promoted,
        san,
    } in position::legal_moves(pos)
    {
        if let Some(side) = spoken.castle_side {
            let bare = if san.ends_with('+') || san.ends_with('#') {
                &san[..san.len() - 1]
            } else {
                san.as_str()
            };
            let wanted = if side == "king" { "O-O" } else { "O-O-O" };
            if bare != wanted {
                continue;
            }
        } else {
            let castle_dest = san.starts_with("O-O").then(|| {
                format!(
                    "{}{}",
                    if san.starts_with("O-O-O") { 'c' } else { 'g' },
                    if white { '1' } else { '8' }
                )
            });
            let to_differs = Some(to.as_str()) != spoken.dest;
            let castle_differs = castle_dest.as_deref() != spoken.dest;
            if (to_differs && castle_differs) || spoken.role.is_some_and(|r| r != role) {
                continue;
            }
            if spoken.source.is_some_and(|source| !from.contains(source)) {
                continue;
            }
            if spoken.capture && !san.contains('x') {
                continue;
            }
            if spoken.promotion.is_some_and(|p| promoted != Some(p)) {
                continue;
            }
        }
        let standard_castle = from.starts_with('e') && (to.starts_with('a') || to.starts_with('h'));
        let uci = if san.starts_with("O-O") && standard_castle {
            format!(
                "{from}{}{}",
                if san.starts_with("O-O-O") { 'c' } else { 'g' },
                &from[1..2]
            )
        } else {
            format!(
                "{from}{to}{}",
                promoted.and_then(promotion_letter).unwrap_or("")
            )
        };
        if !choices.iter().any(|(existing, _)| *existing == uci) {
            choices.push((uci, san));
        }
    }
    choices
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SpokenMove {
    Confirm,
    Cancel,
    Invalid,
    Move { choices: Vec<MoveChoice> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct MoveChoice {
    pub uci: String,
    pub san: String,
}

pub fn spoken_move(text: &str, pos: &VariantPosition) -> SpokenMove {
    let mut words = tokens(text);
    if words.iter().any(|w| CONFIRM_WORDS.contains(&w.as_str()))
        && words
            .iter()
            .all(|w| CONFIRM_WORDS.contains(&w.as_str()) || CONFIRM_FILLER.contains(&w.as_str()))
    {
        return SpokenMove::Confirm;
    }
    if !words.is_empty() && words.iter().all(|w| CANCEL_WORDS.contains(&w.as_str())) {
        return SpokenMove::Cancel;
    }
    if matches!(words.first().map(String::as_str), Some("move" | "play")) {
        words.remove(0);
    }
    let castle = phrase(&words).replacen("castling", "castle", 1);
    let castle_side = match castle.as_str() {
        "castle kingside" | "castle king side" => Some("king"),
        "castle queenside" | "castle queen side" => Some("queen"),
        _ => None,
    };

    let mut promotion: Option<&'static str> = None;
    if let Some(last) = words.last().and_then(|w| role_word(w))
        && matches!(last, "queen" | "rook" | "bishop" | "knight" | "king")
    {
        promotion = Some(last);
        words.pop();
        if words.last().map(String::as_str) == Some("to") {
            words.pop();
        }
        if matches!(
            words.last().map(String::as_str),
            Some("promote" | "promotion" | "equals")
        ) {
            words.pop();
        }
    }
    let dest = words.pop();
    let capture = words.iter().any(|w| w == "takes" || w == "captures");
    let mut role: Option<&'static str> = None;
    if let Some(piece) = words.first().and_then(|w| role_word(w)) {
        role = Some(piece);
        words.remove(0);
    }
    if words.first().map(String::as_str) == Some("from") {
        words.remove(0);
    }
    if words.len() == 2 && is_square(&words[0]) && words[1] == "2" {
        words.pop();
    }
    if matches!(
        words.last().map(String::as_str),
        Some("to" | "takes" | "captures")
    ) {
        words.pop();
    }
    let source = words.first().cloned();
    if castle_side.is_none()
        && (dest.as_deref().is_none_or(|d| !is_square(d))
            || words.len() > 1
            || source.as_deref().is_some_and(|s| !is_source(s)))
    {
        return SpokenMove::Invalid;
    }
    if castle_side.is_none() && role.is_none() && source.is_none() {
        role = Some("pawn");
    }
    let spoken = Spoken {
        castle_side,
        dest: dest.as_deref(),
        role,
        source: source.as_deref(),
        capture,
        promotion,
    };
    let mut choices = matching_moves(pos, spoken);
    if choices.is_empty() && source.as_deref() == Some("2") && role.is_some() {
        choices = matching_moves(
            pos,
            Spoken {
                source: None,
                ..spoken
            },
        );
    }
    if choices.is_empty() {
        return SpokenMove::Invalid;
    }
    SpokenMove::Move {
        choices: choices
            .into_iter()
            .map(|(uci, san)| MoveChoice { uci, san })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_lone_two_that_fits_no_move_was_a_to() {
        use super::{SpokenMove, spoken_move};
        let after_e4 = crate::rules::standard_from_fen(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        )
        .unwrap();
        assert!(matches!(
            spoken_move("pawn two e five", &after_e4),
            SpokenMove::Move { choices } if choices.len() == 1 && choices[0].uci == "e7e5"
        ));
    }

    fn say(text: &str, fen: &str) -> super::SpokenMove {
        super::spoken_move(text, &crate::rules::standard_from_fen(fen).unwrap())
    }

    fn choices(text: &str, fen: &str) -> Vec<(String, String)> {
        match say(text, fen) {
            super::SpokenMove::Move { choices } => {
                choices.into_iter().map(|c| (c.uci, c.san)).collect()
            }
            other => panic!("{text:?} was read as {other:?}"),
        }
    }

    fn ucis(text: &str, fen: &str) -> Vec<String> {
        choices(text, fen).into_iter().map(|(uci, _)| uci).collect()
    }

    const BOTH_CASTLES: &str = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1";
    const PROMOTION: &str = "8/4P3/8/8/8/8/k7/4K3 w - - 0 1";

    #[test]
    fn castling_is_said_as_a_side() {
        for (text, uci, san) in [
            ("castle kingside", "e1g1", "O-O"),
            ("castle king side", "e1g1", "O-O"),
            ("castling kingside", "e1g1", "O-O"),
            ("castle queenside", "e1c1", "O-O-O"),
            ("castle queen side", "e1c1", "O-O-O"),
            ("play castle queenside", "e1c1", "O-O-O"),
        ] {
            assert_eq!(
                choices(text, BOTH_CASTLES),
                [(uci.to_string(), san.to_string())],
                "{text}"
            );
        }
    }

    #[test]
    fn castling_with_check_is_still_castling() {
        assert_eq!(
            choices("castle kingside", "5k2/8/8/8/8/8/8/4K2R w K - 0 1"),
            [("e1g1".to_string(), "O-O+".to_string())]
        );
    }

    #[test]
    fn a_chess960_castle_stays_king_takes_rook() {
        assert_eq!(
            ucis("castle kingside", "1k6/8/8/8/8/8/8/1K5R w H - 0 1"),
            ["b1h1"]
        );
    }

    #[test]
    fn a_promotion_offers_only_the_named_piece() {
        for phrase in ["e eight queen", "e eight to queen", "e eight promote queen"] {
            assert_eq!(ucis(phrase, PROMOTION), ["e7e8q"], "{phrase}");
        }
        assert_eq!(ucis("e eight knight", PROMOTION), ["e7e8n"]);
        assert!(matches!(
            say("e eight king", PROMOTION),
            super::SpokenMove::Invalid
        ));
        let antichess = crate::rules::setup_position(
            shakmaty::variant::Variant::Antichess,
            crate::rules::parse_fen("8/P7/8/8/8/8/8/K6k w - - 0 1").unwrap(),
        )
        .unwrap();
        assert!(matches!(
            super::spoken_move("a eight king", &antichess),
            super::SpokenMove::Move { choices } if choices.len() == 1 && choices[0].uci == "a7a8k"
        ));
    }
}
