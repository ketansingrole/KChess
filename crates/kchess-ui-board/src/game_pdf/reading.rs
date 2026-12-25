use kchess_domain::pgn::tag;
use kchess_domain::trainer::analysis_tree::{Shape, comment_shapes, comment_text, move_number};
use kchess_domain::trainer::symbols::symbols_in;
use shakmaty::Color;

use super::drawing::Style;
use crate::game::tree::{TreeNode, move_glyph};

const DIAGRAM: [u32; 2] = [220, 221];
const HALF_MOVES_BETWEEN_DIAGRAMS: u32 = 8;
const LONGEST_PIECE: usize = 24;
const VARIATIONS_ON_THEIR_OWN_LINES: usize = 1;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Word {
    pub style: Style,
    pub text: String,
    pub spaced: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Diagram {
    pub fen: String,
    pub orientation: Color,
    pub shapes: Vec<Shape>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Block {
    Lines { words: Vec<Word>, indent: usize },
    Diagram(Diagram),
}

pub(super) struct Game {
    pub heading: Vec<Vec<Word>>,
    pub blocks: Vec<Block>,
}

fn written_without_spaces(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}')
}

pub(super) fn words(text: &str, style: Style) -> Vec<Word> {
    let mut words = Vec::new();
    for part in text.split_whitespace() {
        let mut piece = String::new();
        let mut spaced = true;
        let mut length = 0;
        for c in part.chars() {
            let alone = written_without_spaces(c);
            if !piece.is_empty() && (alone || length == LONGEST_PIECE) {
                words.push(Word {
                    style,
                    text: std::mem::take(&mut piece),
                    spaced,
                });
                (spaced, length) = (false, 0);
            }
            piece.push(c);
            length = if alone { LONGEST_PIECE } else { length + 1 };
        }
        words.push(Word {
            style,
            text: piece,
            spaced,
        });
    }
    words
}

fn comments_of(comments: Option<&Vec<String>>) -> String {
    comments
        .into_iter()
        .flatten()
        .map(|comment| comment_text(comment))
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn asks_for_diagram(node: &TreeNode) -> bool {
    node.nags.iter().flatten().any(|nag| DIAGRAM.contains(nag))
}

fn any_asks(node: &TreeNode) -> bool {
    let mut waiting = vec![node];
    while let Some(node) = waiting.pop() {
        if asks_for_diagram(node) {
            return true;
        }
        waiting.extend(&node.children);
    }
    false
}

struct Writer {
    orientation: Color,
    marked: bool,
    last_diagram: Option<u32>,
    blocks: Vec<Block>,
    line: Vec<Word>,
    indent: usize,
    opening_brackets: usize,
}

impl Writer {
    fn end_line(&mut self) {
        if !self.line.is_empty() {
            let words = std::mem::take(&mut self.line);
            self.blocks.push(Block::Lines {
                words,
                indent: self.indent,
            });
        }
    }

    fn say(&mut self, text: &str, style: Style) {
        let mut said = words(text, style);
        if let Some(first) = said.first_mut() {
            let brackets = std::mem::take(&mut self.opening_brackets);
            first.text.insert_str(0, &"(".repeat(brackets));
        }
        self.line.extend(said);
    }

    fn close_bracket(&mut self) {
        let last_line = match self.blocks.iter_mut().rev().find_map(|block| match block {
            Block::Lines { words, .. } => Some(words),
            Block::Diagram(_) => None,
        }) {
            Some(written) if self.line.is_empty() => written,
            _ => &mut self.line,
        };
        if let Some(word) = last_line.last_mut() {
            word.text.push(')');
        }
    }

    fn diagram(&mut self, node: &TreeNode) {
        self.end_line();
        self.last_diagram = Some(node.ply);
        self.blocks.push(Block::Diagram(Diagram {
            fen: node.fen.clone(),
            orientation: self.orientation,
            shapes: comment_shapes(node.comments.as_deref().unwrap_or_default()),
        }));
    }

    fn wants_diagram(&self, node: &TreeNode, commented: bool, depth: usize) -> bool {
        if self.marked {
            return asks_for_diagram(node);
        }
        depth == 0
            && commented
            && self
                .last_diagram
                .is_none_or(|last| node.ply >= last + HALF_MOVES_BETWEEN_DIAGRAMS)
    }

    fn played(&mut self, parent: &TreeNode, node: &TreeNode, numbered: bool, style: Style) {
        let mut said = move_number(f64::from(parent.ply), numbered);
        said.push_str(&node.san);
        if let Some((glyph, _)) = move_glyph(node) {
            said.push_str(&glyph);
        }
        self.say(&said, style);
        for symbol in symbols_in(node.nags.as_deref().unwrap_or_default()) {
            self.say(symbol.sign, style);
        }
    }

    fn follow(&mut self, parent: &TreeNode, first: &TreeNode, depth: usize) {
        let style = if depth == 0 {
            Style::Mainline
        } else {
            Style::Text
        };
        let (mut parent, mut node) = (parent, Some(first));
        let mut numbered = true;
        while let Some(current) = node {
            let before = comments_of(current.starting_comments.as_ref());
            if !before.is_empty() {
                self.say(&before, Style::Text);
                numbered = true;
            }
            self.played(parent, current, numbered, style);
            numbered = false;
            let comment = comments_of(current.comments.as_ref());
            if !comment.is_empty() {
                self.say(&comment, Style::Text);
                numbered = true;
            }
            if self.wants_diagram(current, !comment.is_empty(), depth) {
                self.diagram(current);
                numbered = true;
            }
            let main = parent
                .children
                .first()
                .is_some_and(|main| std::ptr::eq(main, current));
            if main && parent.children.len() > 1 {
                for alternative in &parent.children[1..] {
                    self.variation(parent, alternative, depth + 1);
                }
                numbered = true;
            }
            parent = current;
            node = current.children.first();
        }
    }

    fn variation(&mut self, parent: &TreeNode, first: &TreeNode, depth: usize) {
        let apart = depth <= VARIATIONS_ON_THEIR_OWN_LINES;
        let outside = self.indent;
        if apart {
            self.end_line();
            self.indent = depth;
        }
        self.opening_brackets += 1;
        self.follow(parent, first, depth);
        self.close_bracket();
        if apart {
            self.end_line();
            self.indent = outside;
        }
    }
}

fn player(root: &TreeNode, name: &str, elo: &str) -> Option<String> {
    let known = |tag: &str| {
        root.header(tag)
            .map(str::trim)
            .filter(|value| !value.is_empty() && !value.chars().all(|c| c == '?'))
    };
    let name = known(name)?;
    Some(match known(elo).filter(|elo| *elo != "0") {
        Some(elo) => format!("{name} ({elo})"),
        None => name.to_string(),
    })
}

fn heading(root: &TreeNode, chapter: Option<&str>) -> Vec<Vec<Word>> {
    let mut lines = Vec::new();
    let players = (
        player(root, tag::WHITE, "WhiteElo"),
        player(root, tag::BLACK, "BlackElo"),
    );
    let mut title = chapter.map(str::to_string).unwrap_or_default();
    if let (Some(white), Some(black)) = players
        && title.is_empty()
    {
        title = format!("{white} – {black}");
        if let Some(result) = root.header(tag::RESULT).filter(|result| *result != "*") {
            title = format!("{title}   {}", result.replace("1/2", "½"));
        }
    }
    if !title.trim().is_empty() {
        lines.push(words(&title, Style::Heading));
    }
    let known = |name: &str| {
        root.header(name)
            .map(str::trim)
            .filter(|value| !value.is_empty() && !value.starts_with('?'))
    };
    let site = [
        known(tag::EVENT),
        known(tag::DATE),
        known(tag::OPENING),
        known(tag::ANNOTATOR),
    ]
    .into_iter()
    .flatten()
    .map(|value| value.trim_end_matches(".??").to_string())
    .collect::<Vec<_>>()
    .join(", ");
    if !site.is_empty() {
        lines.push(words(&site, Style::Small));
    }
    lines
}

fn turned(root: &TreeNode) -> Option<Color> {
    root.header("Orientation")
        .and_then(|side| side.to_lowercase().parse::<Color>().ok())
}

pub(super) fn game(root: &TreeNode, chapter: Option<&str>, orientation: Color) -> Game {
    let mut writer = Writer {
        orientation: turned(root).unwrap_or(orientation),
        marked: any_asks(root),
        last_diagram: None,
        blocks: Vec::new(),
        line: Vec::new(),
        indent: 0,
        opening_brackets: 0,
    };
    let opening = comments_of(root.comments.as_ref());
    writer.say(&opening, Style::Text);
    writer.end_line();
    if root.fen != crate::game::STANDARD_FEN {
        writer.diagram(root);
    }
    if let Some(first) = root.children.first() {
        writer.follow(root, first, 0);
    }
    if let Some(result) = root
        .header(tag::RESULT)
        .filter(|_| !root.children.is_empty())
    {
        writer.say(&result.replace("1/2", "½"), Style::Mainline);
    }
    writer.end_line();
    if !writer.marked && writer.last_diagram.is_none() {
        let mut last = root;
        while let Some(next) = last.children.first() {
            last = next;
        }
        writer.diagram(last);
    }
    Game {
        heading: heading(root, chapter),
        blocks: writer.blocks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pgn: &str) -> Game {
        let root = TreeNode::from_pgn(pgn).expect("a game");
        game(&root, None, Color::White)
    }

    fn said(words: &[Word]) -> String {
        let mut line = String::new();
        for word in words {
            if word.spaced && !line.is_empty() {
                line.push(' ');
            }
            line.push_str(&word.text);
        }
        line
    }

    fn shown(game: &Game) -> Vec<String> {
        game.blocks
            .iter()
            .map(|block| match block {
                Block::Lines { words, indent } => format!("{indent} {}", said(words)),
                Block::Diagram(_) => "diagram".to_string(),
            })
            .collect()
    }

    #[test]
    fn a_game_reads_like_a_book() {
        let game = read(
            "[White \"Ann\"]\n[Black \"Bob\"]\n[WhiteElo \"2500\"]\n[Result \"1/2-1/2\"]\n\
             [Event \"Club\"]\n[Date \"2026.12.??\"]\n\n\
             1. e4 e5 (1... c5 2. Nf3 (2. c3 d5) 2... d6) 2. Nf3 $1 $16 Nc6 1/2-1/2",
        );
        let heading: Vec<String> = game.heading.iter().map(|line| said(line)).collect();
        assert_eq!(heading, ["Ann (2500) – Bob ½-½", "Club, 2026.12"]);
        assert_eq!(
            shown(&game),
            [
                "0 1.e4 e5",
                "1 (1…c5 2.Nf3 (2.c3 d5) 2…d6)",
                "0 2.Nf3! ± Nc6 ½-½",
                "diagram"
            ]
        );
    }

    #[test]
    fn a_diagram_stands_where_it_is_marked_or_where_a_move_is_explained() {
        let marked = read("1. e4 {Best} e5 $220 2. Nf3 *");
        assert_eq!(shown(&marked), ["0 1.e4 Best 1…e5", "diagram", "0 2.Nf3 *"]);
        let explained = read("1. e4 {Best} e5 {Solid} 2. Nf3 *");
        assert_eq!(
            shown(&explained),
            ["0 1.e4 Best", "diagram", "0 1…e5 Solid 2.Nf3 *"],
            "two diagrams are not crowded together"
        );
    }

    #[test]
    fn a_marked_diagram_leaves_its_variation_in_brackets() {
        let inside = read("1. e4 e5 (1... c5 $220 2. Nf3) 2. Nf3 *");
        assert_eq!(
            shown(&inside),
            ["0 1.e4 e5", "1 (1…c5", "diagram", "1 2.Nf3)", "0 2.Nf3 *"]
        );
        let last = read("1. e4 e5 (1... c5 $220) 2. Nf3 *");
        assert_eq!(
            shown(&last),
            ["0 1.e4 e5", "1 (1…c5)", "diagram", "0 2.Nf3 *"]
        );
    }

    #[test]
    fn a_diagram_marked_in_a_nested_variation_is_drawn() {
        let nested = read("1. e4 {Best} e5 (1... c5 2. Nf3 (2. c3 $220)) 2. Nf3 *");
        assert_eq!(
            shown(&nested),
            [
                "0 1.e4 Best 1…e5",
                "1 (1…c5 2.Nf3 (2.c3))",
                "diagram",
                "0 2.Nf3 *"
            ]
        );
        let read_on = read("1. e4 e5 (1... c5 2. Nf3 (2. c3 $220) 2... d6) 2. Nf3 *");
        assert_eq!(
            shown(&read_on),
            [
                "0 1.e4 e5",
                "1 (1…c5 2.Nf3 (2.c3)",
                "diagram",
                "1 2…d6)",
                "0 2.Nf3 *"
            ]
        );
    }

    #[test]
    fn long_and_unspaced_words_can_be_broken() {
        let broken = words(&"x".repeat(50), Style::Text);
        assert_eq!(broken.len(), 3);
        assert!(broken[0].spaced && !broken[1].spaced);
        let chinese = words("白方优势", Style::Text);
        assert_eq!(chinese.len(), 4);
        assert_eq!(said(&chinese), "白方优势");
    }
}
