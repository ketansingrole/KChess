#![cfg_attr(not(test), deny(clippy::indexing_slicing))]

mod parser;

use std::fmt::Write as _;

use crate::js;
use crate::result::GameResult;
use crate::rules;
use parser::Parser;
pub(crate) use parser::match_header;
#[cfg(test)]
use parser::tokens;

pub mod tag {
    pub const EVENT: &str = "Event";
    pub const DATE: &str = "Date";
    pub const WHITE: &str = "White";
    pub const BLACK: &str = "Black";
    pub const RESULT: &str = "Result";
    pub const OPENING: &str = "Opening";
    pub const VARIANT: &str = "Variant";
    pub const TERMINATION: &str = "Termination";
    pub const ANNOTATOR: &str = "Annotator";
    pub const TIME_CONTROL: &str = "TimeControl";
    pub const WHITE_TIME_CONTROL: &str = "WhiteTimeControl";
    pub const BLACK_TIME_CONTROL: &str = "BlackTimeControl";
}

pub const HISTORY_COMPUTER_EVENT: &str = "KChess computer game";
pub const HISTORY_OTB_EVENT: &str = "KChess over-the-board game";
pub const UNKNOWN_DATE: &str = "????.??.??";

pub fn utc_date(millis: f64) -> String {
    let day = (millis / 86_400_000.0).floor();
    day.is_finite()
        .then(|| crate::calendar::civil_from_days(day as i64))
        .flatten()
        .filter(|(year, _, _)| (0..=9999).contains(year))
        .map_or_else(
            || UNKNOWN_DATE.to_string(),
            |(year, month, day)| format!("{year:04}.{month:02}.{day:02}"),
        )
}

pub fn played_game_pgn(game: &crate::library::PlayedGame) -> Option<String> {
    let mut clocks = game.time_control.split(" / ");
    let white_clock = clocks.next().unwrap_or_default();
    let black_clock = clocks.next().filter(|black| *black != white_clock);
    let date = utc_date(game.started_at);
    let event = if game.source == crate::misc::constants::HistoryKind::Computer {
        HISTORY_COMPUTER_EVENT
    } else {
        HISTORY_OTB_EVENT
    };
    let termination = if game.result.is_decided() {
        game.reason.as_str()
    } else {
        "unterminated"
    };
    let mut headers = vec![
        (tag::EVENT, event),
        (tag::WHITE, game.white.as_str()),
        (tag::BLACK, game.black.as_str()),
        (tag::RESULT, game.result.as_str()),
        (tag::DATE, date.as_str()),
        (
            tag::TIME_CONTROL,
            if black_clock.is_some() {
                "-"
            } else {
                white_clock
            },
        ),
        (tag::TERMINATION, termination),
    ];
    if let Some(black_clock) = black_clock {
        headers.push((tag::WHITE_TIME_CONTROL, white_clock));
        headers.push((tag::BLACK_TIME_CONTROL, black_clock));
    }
    setup_pgn(game.setup.variant, &game.setup.fen, &game.moves, &headers).ok()
}

#[derive(Clone)]
pub enum San {
    Inline([u8; 15], u8),
    Heap(Box<str>),
}

impl Default for San {
    fn default() -> San {
        San::Inline([0; 15], 0)
    }
}

impl San {
    pub(crate) fn new(text: &str) -> San {
        if text.len() > 15 {
            return San::Heap(text.into());
        }
        let mut bytes = [0; 15];
        for (slot, byte) in bytes.iter_mut().zip(text.bytes()) {
            *slot = byte;
        }
        San::Inline(bytes, text.len() as u8)
    }

    pub(crate) fn as_str(&self) -> &str {
        match self {
            San::Inline(bytes, len) => {
                let text = bytes.get(..usize::from(*len)).unwrap_or_default();
                std::str::from_utf8(text).unwrap_or_default()
            }
            San::Heap(text) => text,
        }
    }
}

impl std::fmt::Debug for San {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_str().fmt(f)
    }
}

#[derive(Debug, Default, Clone)]
pub struct PgnNode {
    pub san: San,
    pub comments: Option<Vec<String>>,
    pub starting_comments: Option<Vec<String>>,
    pub nags: Option<Vec<u32>>,
    first_child: Option<usize>,
    last_child: Option<usize>,
    next_sibling: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct Game {
    pub headers: Vec<(String, String)>,
    pub comments: Option<Vec<String>>,
    pub nodes: Vec<PgnNode>,
}

impl PgnNode {
    pub fn with(
        san: &str,
        comments: Option<Vec<String>>,
        starting_comments: Option<Vec<String>>,
        nags: Option<Vec<u32>>,
    ) -> PgnNode {
        PgnNode {
            san: San::new(san),
            comments,
            starting_comments,
            nags,
            ..PgnNode::default()
        }
    }
}

impl Game {
    pub fn empty() -> Game {
        Game {
            headers: [
                ("Event", "?"),
                ("Site", "?"),
                ("Date", "????.??.??"),
                ("Round", "?"),
                ("White", "?"),
                ("Black", "?"),
                ("Result", "*"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
            comments: None,
            nodes: vec![PgnNode::default()],
        }
    }

    pub fn add_move(&mut self, parent: usize, node: PgnNode) -> usize {
        let index = self.nodes.len();
        self.nodes.push(node);
        self.append_child(parent, index);
        index
    }

    #[allow(clippy::indexing_slicing)]
    pub(crate) fn node(&self, id: usize) -> &PgnNode {
        &self.nodes[id]
    }

    #[allow(clippy::indexing_slicing)]
    fn node_mut(&mut self, id: usize) -> &mut PgnNode {
        &mut self.nodes[id]
    }

    pub(crate) fn children(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.node(node).first_child, |&child| {
            self.node(child).next_sibling
        })
    }

    pub fn main_line(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.children(0).next(), |&node| self.children(node).next())
    }

    pub fn main_line_sans(&self) -> Vec<String> {
        self.main_line()
            .map(|node| self.node(node).san.as_str().to_string())
            .collect()
    }

    fn append_child(&mut self, parent: usize, child: usize) {
        match self.node(parent).last_child {
            Some(last) => self.node_mut(last).next_sibling = Some(child),
            None => self.node_mut(parent).first_child = Some(child),
        }
        self.node_mut(parent).last_child = Some(child);
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn put_header(&mut self, name: &str, value: String) {
        match self.headers.iter_mut().find(|(k, _)| k == name) {
            Some(entry) => entry.1 = value,
            None => self.headers.push((name.to_string(), value)),
        }
    }

    pub(crate) fn remove_header(&mut self, name: &str) {
        self.headers.retain(|(k, _)| k != name);
    }

    pub(crate) fn set_header(&mut self, name: &str, value: String) {
        let value = if name == "Result" {
            GameResult::parse(&value).as_str().to_string()
        } else {
            value
        };
        self.put_header(name, value);
    }
}

struct Tokens {
    text: String,
    first: bool,
}

impl Tokens {
    fn push(&mut self, token: &str) {
        if !self.first {
            self.text.push(' ');
        }
        self.first = false;
        self.text.push_str(token);
    }

    fn comment(&mut self, comment: &str) {
        self.push("{");
        self.push("");
        self.text.extend(comment.chars().filter(|&c| c != '}'));
        self.push("}");
    }
}

enum Step {
    Pre,
    Sidelines,
    End,
}

struct WriteFrame {
    step: Step,
    ply: u32,
    node: usize,
    next_sideline: Option<usize>,
    in_variation: bool,
}

fn write_headers(out: &mut String, game: &Game) {
    if game.headers.is_empty() {
        return;
    }
    for (key, value) in &game.headers {
        out.push('[');
        out.push_str(key);
        out.push_str(" \"");
        for c in value.chars() {
            if c == '\\' || c == '"' {
                out.push('\\');
            }
            out.push(c);
        }
        out.push_str("\"]\n");
    }
    out.push('\n');
}

fn write_move(tokens: &mut Tokens, data: &PgnNode, ply: u32, mut force_number: bool) -> bool {
    for comment in data.starting_comments.iter().flatten() {
        tokens.comment(comment);
        force_number = true;
    }
    if force_number || ply.is_multiple_of(2) {
        tokens.push("");
        let number = ply / 2 + 1;
        let _ = write!(tokens.text, "{number}");
        tokens.text.push_str(if ply % 2 == 1 { "..." } else { "." });
        force_number = false;
    }
    tokens.push(data.san.as_str());
    for nag in data.nags.iter().flatten() {
        tokens.push("$");
        let _ = write!(tokens.text, "{}", *nag);
        force_number = true;
    }
    for comment in data.comments.iter().flatten() {
        tokens.comment(comment);
    }
    force_number
}

pub fn make_pgn(game: &Game) -> String {
    let mut out = String::with_capacity(64 + game.nodes.len() * 8);
    write_headers(&mut out, game);
    let mut tokens = Tokens {
        text: out,
        first: true,
    };
    for comment in game.comments.iter().flatten() {
        tokens.comment(comment);
    }
    let initial_ply = crate::position::setup_fen(game)
        .and_then(rules::parse_fen)
        .map_or(0, |setup| {
            (setup.fullmoves.get() - 1) * 2 + u32::from(!setup.turn.is_white())
        });
    let mut stack: Vec<WriteFrame> = Vec::new();
    if let Some(first) = game.node(0).first_child {
        stack.push(WriteFrame {
            step: Step::Pre,
            ply: initial_ply,
            node: first,
            next_sideline: game.node(first).next_sibling,
            in_variation: false,
        });
    }
    let mut force_number = true;
    while let Some(frame) = stack.last_mut() {
        if frame.in_variation {
            tokens.push(")");
            frame.in_variation = false;
            force_number = true;
        }
        if let Step::Pre = frame.step {
            force_number = write_move(&mut tokens, game.node(frame.node), frame.ply, force_number);
            frame.step = Step::Sidelines;
        }
        match frame.step {
            Step::Sidelines => match frame.next_sideline {
                None => {
                    frame.step = Step::End;
                    let (node, ply) = (frame.node, frame.ply);
                    if let Some(first) = game.node(node).first_child {
                        stack.push(WriteFrame {
                            step: Step::Pre,
                            ply: ply + 1,
                            node: first,
                            next_sideline: game.node(first).next_sibling,
                            in_variation: false,
                        });
                    }
                }
                Some(child) => {
                    frame.next_sideline = game.node(child).next_sibling;
                    tokens.push("(");
                    force_number = true;
                    frame.in_variation = true;
                    let ply = frame.ply;
                    stack.push(WriteFrame {
                        step: Step::Pre,
                        ply,
                        node: child,
                        next_sideline: None,
                        in_variation: false,
                    });
                }
            },
            Step::End => {
                stack.pop();
            }
            Step::Pre => unreachable!("handled above"),
        }
    }
    tokens.push(GameResult::parse(game.header("Result").unwrap_or("")).as_str());
    let mut out = tokens.text;
    out.push('\n');
    out
}

pub fn study_document_pgn<S: AsRef<str>>(chapters: &[(S, S)]) -> Option<String> {
    let mut parts = Vec::with_capacity(chapters.len());
    for (name, pgn) in chapters {
        let mut game = parse_pgn(pgn.as_ref()).into_iter().next()?;
        game.put_header("ChapterName", name.as_ref().to_string());
        parts.push(make_pgn(&game));
    }
    Some(parts.join("\n\n"))
}

pub fn study_matches<S: AsRef<str>>(chapters: &[(S, S)], downloaded: &str) -> Option<bool> {
    Some(study_content(&study_document_pgn(chapters)?) == study_content(downloaded))
}

pub(crate) fn study_content(pgn: &str) -> String {
    parse_pgn(pgn)
        .into_iter()
        .map(|mut game| {
            game.remove_header("Site");
            game.remove_header("ChapterName");
            make_pgn(&game)
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn pgn_lines(pgn: &str) -> impl Iterator<Item = &str> {
    let mut lines = pgn.split('\n').peekable();
    std::iter::from_fn(move || {
        let line = lines.next()?;
        Some(match lines.peek() {
            Some(_) => line.strip_suffix('\r').unwrap_or(line),
            None => line,
        })
    })
}

pub fn parse_pgn(pgn: &str) -> Vec<Game> {
    let mut parser = Parser::new();
    for line in pgn_lines(pgn) {
        parser.handle_line(line);
    }
    parser.emit();
    parser.games
}

pub fn first_game_before_its_moves(pgn: &str) -> Option<Game> {
    let mut parser = Parser::new();
    let _moves = pgn_lines(pgn).find_map(|line| parser.read_headers(line));
    parser.found.then_some(parser.game)
}

pub(crate) const MAX_GAME_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug)]
pub enum PgnItem {
    Game(Game),
    TooLarge,
}

pub struct PgnReader<R> {
    input: R,
    parser: Parser,
    line: Vec<u8>,
    bytes_read: u64,
    game_bytes: usize,
    skipping: bool,
    after_blank: bool,
    ended: bool,
}

impl<R: std::io::BufRead> PgnReader<R> {
    pub fn new(input: R) -> PgnReader<R> {
        PgnReader {
            input,
            parser: Parser::new(),
            line: Vec::new(),
            bytes_read: 0,
            game_bytes: 0,
            skipping: false,
            after_blank: false,
            ended: false,
        }
    }

    pub fn bytes_read(&self) -> u64 {
        self.bytes_read
    }

    fn read_line(&mut self) -> std::io::Result<bool> {
        self.line.clear();
        let mut any = false;
        loop {
            let buffer = match self.input.fill_buf() {
                Ok(buffer) => buffer,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            if buffer.is_empty() {
                return Ok(any);
            }
            any = true;
            let (taken, ended) = match memchr::memchr(b'\n', buffer) {
                Some(at) => (at + 1, true),
                None => (buffer.len(), false),
            };
            let room = MAX_GAME_BYTES.saturating_sub(self.line.len());
            let kept = taken.min(room);
            self.line
                .extend_from_slice(buffer.get(..kept).unwrap_or_default());
            if kept < taken {
                self.skipping = true;
            }
            self.input.consume(taken);
            self.bytes_read += taken as u64;
            if ended {
                if self.line.last() == Some(&b'\n') {
                    self.line.pop();
                    if self.line.last() == Some(&b'\r') {
                        self.line.pop();
                    }
                }
                return Ok(true);
            }
        }
    }

    fn text(line: &[u8]) -> std::borrow::Cow<'_, str> {
        match std::str::from_utf8(line) {
            Ok(text) => std::borrow::Cow::Borrowed(text),
            Err(_) => std::borrow::Cow::Owned(line.iter().map(|&b| char::from(b)).collect()),
        }
    }
}

impl<R: std::io::BufRead> Iterator for PgnReader<R> {
    type Item = std::io::Result<PgnItem>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if !self.parser.games.is_empty() {
                self.game_bytes = 0;
                return Some(Ok(PgnItem::Game(self.parser.games.remove(0))));
            }
            if self.ended {
                return None;
            }
            match self.read_line() {
                Err(error) => {
                    self.ended = true;
                    return Some(Err(error));
                }
                Ok(false) => {
                    self.ended = true;
                    if self.skipping {
                        self.skipping = false;
                        return Some(Ok(PgnItem::TooLarge));
                    }
                    self.parser.emit();
                }
                Ok(true) => {
                    let blank = self.line.iter().all(u8::is_ascii_whitespace);
                    if self.skipping {
                        let next_game = self.after_blank && self.line.first() == Some(&b'[');
                        self.after_blank = blank;
                        if !next_game {
                            continue;
                        }
                        self.skipping = false;
                        self.parser.reset_game();
                        self.game_bytes = self.line.len();
                        let line = std::mem::take(&mut self.line);
                        self.parser.handle_line(&Self::text(&line));
                        self.line = line;
                        return Some(Ok(PgnItem::TooLarge));
                    }
                    self.after_blank = blank;
                    if self.parser.found {
                        self.game_bytes += self.line.len() + 1;
                        if self.game_bytes > MAX_GAME_BYTES {
                            self.skipping = true;
                            continue;
                        }
                    }
                    let line = std::mem::take(&mut self.line);
                    self.parser.handle_line(&Self::text(&line));
                    self.line = line;
                    if !self.parser.found {
                        self.game_bytes = 0;
                    }
                }
            }
        }
    }
}

pub fn san_history<S: AsRef<str>>(moves: &[S]) -> Vec<String> {
    let start = shakmaty::variant::VariantPosition::Chess(shakmaty::Chess::default());
    crate::replay::replay_from(start, moves)
        .played
        .into_iter()
        .map(|m| m.san)
        .collect()
}

pub fn pgn_from_san<S: AsRef<str>>(sans: &[S]) -> String {
    let mut game = Game::empty();
    let mut parent = 0;
    for san in sans {
        parent = game.add_move(parent, PgnNode::with(san.as_ref(), None, None, None));
    }
    make_pgn(&game)
}

pub fn pgn_from_uci<S: AsRef<str>>(moves: &[S]) -> String {
    pgn_from_san(&san_history(moves))
}

pub fn setup_pgn<S: AsRef<str>>(
    variant: crate::variant::Variant,
    fen: &str,
    moves: &[S],
    headers: &[(&str, &str)],
) -> Result<String, crate::refusal::Refusal> {
    let replay = crate::replay::replay_setup(variant, fen, moves)
        .ok_or(crate::refusal::Refusal::IllegalSetup)?;
    let mut game = Game::empty();
    for (key, value) in headers {
        game.put_header(key, (*value).to_string());
    }
    if !variant.is_standard() {
        game.put_header("Variant", variant.label().to_string());
    }
    if fen != rules::INITIAL_FEN || variant == crate::variant::Variant::Chess960 {
        game.put_header("SetUp", "1".into());
        game.put_header("FEN", fen.to_string());
    }
    let mut parent = 0;
    for played in &replay.played {
        parent = game.add_move(parent, PgnNode::with(&played.san, None, None, None));
    }
    Ok(make_pgn(&game))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_semicolon_comment_is_kept_as_the_moves_comment() {
        let pgn = "1. e4 e5 ; The open game 2. Nf3\r\n2. Nc3 ;\n2... Nc6 *";
        let game = parse_pgn(pgn).into_iter().next().unwrap();
        assert_eq!(game.main_line_sans(), ["e4", "e5", "Nc3", "Nc6"]);
        let e5 = game.main_line().nth(1).unwrap();
        assert_eq!(
            game.nodes[e5].comments.as_deref(),
            Some(&["The open game 2. Nf3".to_string()][..])
        );
        let nc3 = game.main_line().nth(2).unwrap();
        assert_eq!(game.nodes[nc3].comments, None, "an empty one adds nothing");
        let written = make_pgn(&game);
        assert!(written.contains("e5 { The open game 2. Nf3 }"), "{written}");
        let again = parse_pgn(&written).into_iter().next().unwrap();
        assert_eq!(make_pgn(&again), written);
    }

    #[test]
    fn the_main_line_follows_first_children_past_variations() {
        let games = parse_pgn("1. e4 (1. d4 d5) 1... e5 (1... c5 2. Nf3) 2. Nf3 *");
        let game = games.first().unwrap();
        assert_eq!(game.main_line_sans(), ["e4", "e5", "Nf3"]);
        assert_eq!(game.main_line().count(), 3);
        assert_eq!(Game::empty().main_line().count(), 0);
    }

    #[test]
    fn setup_pgns_name_their_variant_as_pgn_readers_know_it() {
        let koth = rules::make_fen(&rules::default_position(
            shakmaty::variant::Variant::KingOfTheHill,
        ));
        let pgn = setup_pgn(
            crate::variant::Variant::KingOfTheHill,
            &koth,
            &["e2e4"],
            &[],
        )
        .unwrap();
        assert!(pgn.contains("[Variant \"King of the Hill\"]"), "{pgn}");
        assert_eq!(
            rules::pgn_variant(Some("King of the Hill")),
            Some(shakmaty::variant::Variant::KingOfTheHill)
        );
    }

    fn played(
        time_control: &str,
        result: GameResult,
        started_at: f64,
    ) -> crate::library::PlayedGame {
        crate::library::PlayedGame {
            id: "one".into(),
            source: crate::misc::constants::HistoryKind::Computer,
            started_at,
            updated_at: started_at,
            white: "You".into(),
            black: "Stockfish".into(),
            result,
            reason: "checkmate".into(),
            finished: true,
            setup: crate::variant::Setup::standard(),
            moves: vec!["e2e4".into(), "e7e5".into()],
            time_control: time_control.into(),
            clock_summary: None,
        }
    }

    #[test]
    fn a_played_game_names_its_clocks_end_and_day() {
        let pgn = played_game_pgn(&played("5+3", GameResult::WhiteWins, 1_790_812_800_000.0))
            .expect("a legal game");
        for header in [
            "[Event \"KChess computer game\"]",
            "[Date \"2026.10.01\"]",
            "[TimeControl \"5+3\"]",
            "[Termination \"checkmate\"]",
            "[Result \"1-0\"]",
        ] {
            assert!(pgn.contains(header), "{header} in {pgn}");
        }
        assert!(!pgn.contains("WhiteTimeControl"), "{pgn}");
        assert!(pgn.contains("1. e4 e5"), "{pgn}");
    }

    #[test]
    fn a_played_game_with_the_same_clock_twice_names_it_once() {
        let pgn = played_game_pgn(&played("300+3 / 300+3", GameResult::WhiteWins, 0.))
            .expect("a legal game");
        assert!(pgn.contains("[TimeControl \"300+3\"]"), "{pgn}");
        assert!(!pgn.contains("WhiteTimeControl"), "{pgn}");
    }

    #[test]
    fn a_played_game_with_uneven_clocks_names_each_sides() {
        let pgn = played_game_pgn(&played("5+3 / 3+2", GameResult::Unknown, f64::NAN))
            .expect("a legal game");
        for header in [
            "[TimeControl \"-\"]",
            "[WhiteTimeControl \"5+3\"]",
            "[BlackTimeControl \"3+2\"]",
            "[Termination \"unterminated\"]",
            "[Date \"????.??.??\"]",
        ] {
            assert!(pgn.contains(header), "{header} in {pgn}");
        }
    }

    #[test]
    fn a_utc_date_is_unknown_past_the_years_pgn_writes() {
        assert_eq!(utc_date(0.0), "1970.01.01");
        assert_eq!(utc_date(-1.0), "1969.12.31");
        assert_eq!(utc_date(1e17), UNKNOWN_DATE);
        assert_eq!(utc_date(f64::INFINITY), UNKNOWN_DATE);
    }

    #[test]
    fn setup_pgns_carry_their_headers_and_start() {
        let pgn = setup_pgn(
            crate::variant::Variant::Standard,
            "4k3/8/8/8/8/8/8/4K2R w K - 0 1",
            &["e1g1"],
            &[("White", "You")],
        )
        .unwrap();
        assert!(pgn.contains("[White \"You\"]"), "{pgn}");
        assert!(
            pgn.contains("[FEN \"4k3/8/8/8/8/8/8/4K2R w K - 0 1\"]"),
            "{pgn}"
        );
        assert!(pgn.contains("1. O-O"), "{pgn}");
        assert_eq!(
            pgn_from_uci(&["e2e4", "e7e5", "e1e3"]),
            pgn_from_san(&["e4", "e5"])
        );
    }

    use super::*;
    use regex::Regex;

    #[test]
    fn result_headers_are_normalized() {
        for (written, read) in [
            ("1-0", "1-0"),
            ("1–0", "1-0"),
            ("0-1", "0-1"),
            ("0—1", "0-1"),
            ("1/2–1/2", "1/2-1/2"),
            ("1/2-1/2", "1/2-1/2"),
            ("draw", "*"),
        ] {
            let game = &parse_pgn(&format!("[Result \"{written}\"]\n\n*"))[0];
            assert_eq!(game.header("Result"), Some(read), "{written}");
        }
    }

    #[test]
    fn a_header_value_escapes_only_quotes_and_backslashes() {
        let line = r#"[Event "a \"b\" \\c"]"#;
        assert_eq!(match_header(line), Some(("Event", r#"a \"b\" \\c"#, "")));
        assert_eq!(match_header(r#"[Event "a\x"]"#), None);
        assert!(!header_regex().is_match(r#"[Event "a\x"]"#));
    }

    #[test]
    fn a_result_inside_a_variation_is_not_the_games() {
        let game = &parse_pgn("1. e4 (1. d4 0-1) e5")[0];
        assert_ne!(game.header("Result"), Some("0-1"));
        let game = &parse_pgn("1. e4 (1. d4) e5 0-1")[0];
        assert_eq!(game.header("Result"), Some("0-1"));
        let game = &parse_pgn("[Result \"1-0\"]\n\n1. e4 *")[0];
        assert_eq!(game.header("Result"), Some("1-0"));
    }

    #[test]
    fn a_study_matches_its_download_without_the_headers_lichess_adds() {
        let chapters = [("Main line", "[Event \"Study\"]\n\n1. e4 e5 *")];
        let downloaded = "[Event \"Study\"]\n[Site \"https://lichess.org/study/x/y\"]\n[ChapterName \"Renamed\"]\n\n1. e4 e5 *";
        assert_eq!(study_matches(&chapters, downloaded), Some(true));
        let changed = "[Event \"Study\"]\n[Site \"https://lichess.org/study/x/y\"]\n\n1. e4 c5 *";
        assert_eq!(study_matches(&chapters, changed), Some(false));
    }

    const SPACE: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

    fn header_regex() -> Regex {
        Regex::new(&format!(
            r#"^{SPACE}*\[([A-Za-z0-9][A-Za-z0-9_+#=:-]*){SPACE}+"((?:[^"\\]|\\"|\\\\)*)"\]"#
        ))
        .unwrap()
    }

    fn token_regex() -> Regex {
        Regex::new(concat!(
            r"(?:[NBKRQ]?[a-h]?[1-8]?[-x]?[a-h][1-8](?:=?[nbrqkNBRQK])?|[pnbrqkPNBRQK]?@[a-h][1-8]|[O0o][-–—][O0o](?:[-–—][O0o])?)[+#]?",
            r"|--|Z0|0000|@@@@|\{|;|\$[0-9]{1,4}|[?!]{1,2}|\(|\)|\*|1[-–—]0|0[-–—]1|1/2[-–—]1/2"
        ))
        .unwrap()
    }

    #[test]
    fn lexer_agrees_with_the_chessops_patterns() {
        let header = header_regex();
        let token = token_regex();
        let alphabet: Vec<char> =
            "NBKRQabcdefgh12345678xX=+#-–—O0oZ@{};$?!()*/ \"[]\u{A0}é\\tnbrqkpPEv"
                .chars()
                .collect();
        let mut seed = 0x1234_5678u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for _ in 0..200_000 {
            let len = (next() % 24) as usize;
            let text: String = (0..len)
                .map(|_| alphabet[(next() as usize) % alphabet.len()])
                .collect();
            let expected: Vec<(usize, usize)> = token
                .find_iter(&text)
                .map(|m| (m.start(), m.end()))
                .collect();
            let actual: Vec<(usize, usize)> = tokens(&text).collect();
            assert_eq!(actual, expected, "tokens of {text:?}");
            let expected = header
                .captures(&text)
                .map(|c| (c[1].to_string(), c[2].to_string(), c.get(0).unwrap().end()));
            let actual = match_header(&text)
                .map(|(n, v, rest)| (n.to_string(), v.to_string(), text.len() - rest.len()));
            assert_eq!(actual, expected, "header of {text:?}");
        }
        for text in [
            "[Event \"a\\\"b\"]",
            "  [A_1 \"x\\\\\"] rest",
            "[Event\u{A0}\"v\"]",
            "[E \"x\\\"]",
        ] {
            let expected = header.captures(text).map(|c| c.get(0).unwrap().end());
            let end = match_header(text).map(|h| text.len() - h.2.len());
            assert_eq!(end, expected, "{text:?}");
        }
    }

    #[test]
    fn parses_variations_comments_and_nags() {
        let games = parse_pgn(
            "[Event \"Test\"]\n\n{ start } 1. e4 $1 { best } (1. d4 { queen } d5) e5 2. Nf3 *\n",
        );
        assert_eq!(games.len(), 1);
        let game = &games[0];
        assert_eq!(game.header("Event"), Some("Test"));
        assert_eq!(game.comments.as_deref(), Some(&["start".to_string()][..]));
        let children: Vec<usize> = game.children(0).collect();
        assert_eq!(children.len(), 2);
        let e4 = &game.nodes[children[0]];
        assert_eq!(e4.san.as_str(), "e4");
        assert_eq!(e4.nags.as_deref(), Some(&[1][..]));
        assert_eq!(e4.comments.as_deref(), Some(&["best".to_string()][..]));
        assert_eq!(game.nodes[children[1]].san.as_str(), "d4");
    }

    #[test]
    fn a_game_before_its_moves_has_the_headers_parse_pgn_gives_the_first_game() {
        let fen = "[FEN \"8/8/8/4k3/8/4K3/4P3/8 w - - 0 1\"]";
        let cases = [
            String::new(),
            "\u{FEFF}".to_string(),
            " \n\n% only an escape\n".to_string(),
            "1. e4 e5 *".to_string(),
            format!("{fen}\n\n1. Kd3 *"),
            format!("{fen}\r\n\r\n1. Kd3 *\r\n"),
            format!("{fen}\r"),
            format!("\u{FEFF}\n% escape\n\n{fen}\n% escape\n\n\n1. Kd3 *"),
            format!("\u{FEFF}{fen}\n[Variant \"Crazyhouse\"]\n\n1. Kd3 *"),
            format!("{fen} [Variant \"Atomic\"] 1. Kd3 *\n[Variant \"Horde\"]"),
            format!("  {fen}  \n   \n\t1. Kd3 *"),
            format!("{fen}\n[FEN \"\"]\n\n*"),
            "[FEN \"\"]\n[Variant \"Chess960\"]\n\n{ [FEN \"x\"] } 1. e4".to_string(),
            format!("{{ a comment\n\n{fen}\n}} 1. e4 *"),
            format!("; a comment\n{fen}\n\n1. e4 *"),
            format!("[Event \"a\"]\n\n{{ note }}\n\n{fen}\n\n1. Kd3 *"),
            format!("[Event \"a\"]\n\n{fen}\n\n1. Kd3 *"),
            format!("[Event \"unclosed]\n{fen}\n\n1. e4 *"),
            format!("[Event unquoted]\n{fen}\n\n1. e4 *"),
            format!("[White \"a \\\"b\\\" \\\\ ] c\"]\n{fen}\n\n1. Kd3 *"),
            format!("{fen}\n\n1. e4 ((( }} {{ never closed"),
            format!("{fen}\n\nnot chess at all"),
            format!("[Variant \"Antichess\"]\n\n1. e3 *\n\n{fen}\n\n1. Kd3 *"),
            format!("{fen}\n\n{fen}\n[Variant \"Horde\"]"),
        ];
        for pgn in &cases {
            let parsed = parse_pgn(pgn).into_iter().next();
            let read = first_game_before_its_moves(pgn);
            assert_eq!(
                read.as_ref().map(|game| &game.headers),
                parsed.as_ref().map(|game| &game.headers),
                "{pgn:?}"
            );
            assert!(
                read.is_none_or(|game| game.nodes.len() == 1 && game.comments.is_none()),
                "{pgn:?}"
            );
        }
    }

    #[test]
    fn a_game_before_its_moves_keeps_the_result_its_header_gives() {
        let pgn = "[Result \"*\"]\n\n1. e4 1-0";
        let read = first_game_before_its_moves(pgn).expect("a game");
        assert_eq!(read.header("Result"), Some("*"));
        assert_eq!(parse_pgn(pgn)[0].header("Result"), Some("1-0"));
    }

    #[test]
    fn blank_line_after_moves_ends_the_game() {
        assert_eq!(parse_pgn("1. e4 e5\n\n1. d4 d5").len(), 2);
    }

    use super::{MAX_GAME_BYTES, PgnItem, PgnReader};
    use kchess_testkit::random::{self, Rng};
    use std::io::{BufReader, Read};

    struct Trickle<'a> {
        text: &'a [u8],
        rng: Rng,
    }

    impl Read for Trickle<'_> {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            let n = (1 + self.rng.below(7)).min(out.len()).min(self.text.len());
            out[..n].copy_from_slice(&self.text[..n]);
            self.text = &self.text[n..];
            Ok(n)
        }
    }

    fn label(item: std::io::Result<PgnItem>) -> String {
        match item.unwrap() {
            PgnItem::Game(game) => make_pgn(&game),
            PgnItem::TooLarge => "too large".to_string(),
        }
    }

    const GAMES: &str = "\u{FEFF}[Event \"A\"]\r\n[White \"X\"]\r\n\r\n1. e4 {a comment\r\nover lines} e5 \
        (1... c5 2. Nf3) 2. Nf3 $1 ; rest\r\n1-0\r\n\r\n\r\n[Event \"B\"]\n\n1. d4 d5 *\n\n\
        % escaped\n1. c4 *";

    #[test]
    fn the_reader_reads_what_parse_pgn_reads_however_the_input_splits() {
        let expected: Vec<String> = parse_pgn(GAMES).iter().map(make_pgn).collect();
        assert_eq!(expected.len(), 3);
        random::check(300, |rng| {
            let capacity = 1 + rng.below(16);
            let input = Trickle {
                text: GAMES.as_bytes(),
                rng: rng.clone(),
            };
            let read: Vec<String> = PgnReader::new(BufReader::with_capacity(capacity, input))
                .map(label)
                .collect();
            assert_eq!(read, expected);
        });
    }

    #[test]
    fn latin1_names_are_read_as_latin1() {
        let text: &[u8] = b"[White \"H\xf6bel\"]\n\n1. e4 *\n";
        let games: Vec<String> = PgnReader::new(text).map(label).collect();
        assert!(games[0].contains("H\u{f6}bel"), "{games:?}");
    }

    #[test]
    fn a_game_too_large_is_skipped_and_the_next_one_read() {
        let mut text = String::from("[Event \"Big\"]\n\n1. e4 {");
        text.push_str(&"x".repeat(MAX_GAME_BYTES + 10));
        text.push_str("} e5 *\n\n[Event \"Next\"]\n\n1. d4 *\n\n[Event \"Long line\"]\n\n");
        text.push_str(&"1. e4 e5 ".repeat(MAX_GAME_BYTES / 8));
        text.push_str("*\n");
        let events: Vec<String> = PgnReader::new(text.as_bytes())
            .map(|item| match item.unwrap() {
                PgnItem::Game(game) => game.header("Event").unwrap_or("").to_string(),
                PgnItem::TooLarge => "too large".to_string(),
            })
            .collect();
        assert_eq!(events, ["too large", "Next", "too large"]);
    }
}
