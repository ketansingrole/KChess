use serde::Serialize;

use crate::js;
use crate::review;
use crate::rules;
use crate::variant::Variant;

pub const MOVE_GLYPHS: [Glyph; 6] = [
    Glyph::new(1, "!", crate::said::GOOD_MOVE),
    Glyph::new(2, "?", crate::said::MISTAKE),
    Glyph::new(3, "!!", crate::said::BRILLIANT_MOVE),
    Glyph::new(4, "??", crate::said::BLUNDER),
    Glyph::new(5, "!?", crate::said::INTERESTING_MOVE),
    Glyph::new(6, "?!", crate::said::DUBIOUS_MOVE),
];

pub(crate) fn comment_parts(comment: &str) -> (String, Vec<&str>) {
    let mut text = String::new();
    let mut commands = Vec::new();
    let mut rest = comment;
    while let Some(at) = rest.find("[%") {
        let Some(end) = rest[at..].find(']') else {
            break;
        };
        text.push_str(&rest[..at]);
        text.push(' ');
        commands.push(&rest[at..at + end + 1]);
        rest = &rest[at + end + 1..];
    }
    text.push_str(rest);
    (text, commands)
}

pub fn comment_text(comment: &str) -> String {
    comment_parts(comment)
        .0
        .split(js::is_space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn with_comment_text(comment: &str, text: &str) -> String {
    let commands = comment_parts(comment).1.join(" ");
    match (
        text.trim_matches(js::is_space).is_empty(),
        commands.is_empty(),
    ) {
        (true, _) => commands,
        (false, true) => text.to_string(),
        (false, false) => format!("{text} {commands}"),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub from: String,
    pub to: String,
    pub brush: char,
}

fn shape_command(command: &str) -> Option<(bool, &str)> {
    let body = command.strip_prefix("[%")?.strip_suffix(']')?;
    let (name, list) = body.split_once(js::is_space)?;
    match name {
        "csl" => Some((false, list)),
        "cal" => Some((true, list)),
        _ => None,
    }
}

fn shape_of(entry: &str, arrow: bool) -> Option<Shape> {
    let mut chars = entry.chars();
    let brush = chars.next().filter(|c| "GRBY".contains(*c))?;
    let squares = chars.as_str();
    let valid = |square: &str| {
        let mut c = square.chars();
        matches!(
            (c.next(), c.next(), c.next()),
            (Some('a'..='h'), Some('1'..='8'), None)
        )
    };
    let (from, to) = if arrow {
        squares.split_at_checked(2)?
    } else {
        (squares, squares)
    };
    (valid(from) && valid(to)).then(|| Shape {
        from: from.to_string(),
        to: to.to_string(),
        brush,
    })
}

pub fn comment_shapes(comments: &[String]) -> Vec<Shape> {
    comments
        .iter()
        .flat_map(|comment| comment_parts(comment).1)
        .filter_map(shape_command)
        .flat_map(|(arrow, list)| {
            list.split(',')
                .filter_map(move |entry| shape_of(entry.trim_matches(js::is_space), arrow))
        })
        .collect()
}

pub fn with_comment_shapes(comment: &str, shapes: &[Shape]) -> String {
    let (text, commands) = comment_parts(comment);
    let mut kept: Vec<String> = commands
        .into_iter()
        .filter(|command| shape_command(command).is_none())
        .map(str::to_string)
        .collect();
    let list = |arrow: bool| {
        shapes
            .iter()
            .filter(|shape| (shape.from != shape.to) == arrow)
            .map(|shape| {
                let to = if arrow { shape.to.as_str() } else { "" };
                format!("{}{}{to}", shape.brush, shape.from)
            })
            .collect::<Vec<_>>()
            .join(",")
    };
    for (name, arrow) in [("csl", false), ("cal", true)] {
        let entries = list(arrow);
        if !entries.is_empty() {
            kept.push(format!("[%{name} {entries}]"));
        }
    }
    let text = text.trim_matches(js::is_space);
    let commands = kept.join(" ");
    match (text.is_empty(), commands.is_empty()) {
        (true, _) => commands,
        (false, true) => text.to_string(),
        (false, false) => format!("{text} {commands}"),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Glyph {
    pub nag: u32,
    pub glyph: &'static str,
    pub label: crate::said::Said,
}

impl Glyph {
    const fn new(nag: u32, glyph: &'static str, label: crate::said::Said) -> Self {
        Self { nag, glyph, label }
    }
}

pub fn move_glyph(nags: &[u32]) -> Option<Glyph> {
    MOVE_GLYPHS
        .iter()
        .find(|glyph| nags.contains(&glyph.nag))
        .cloned()
}

fn is_move_glyph(nag: u32) -> bool {
    MOVE_GLYPHS.iter().any(|glyph| glyph.nag == nag)
}

pub fn set_move_glyph(nags: &[u32], nag: Option<u32>) -> Option<Vec<u32>> {
    let others: Vec<u32> = nags
        .iter()
        .copied()
        .filter(|n| !is_move_glyph(*n))
        .collect();
    let next: Vec<u32> = match nag.filter(|n| *n != 0) {
        Some(glyph) => std::iter::once(glyph).chain(others).collect(),
        None => others,
    };
    (!next.is_empty()).then_some(next)
}

pub fn path_of(moves: &[String]) -> String {
    moves.join(" ")
}

pub fn moves_of(path: &str) -> Vec<String> {
    if path.is_empty() {
        Vec::new()
    } else {
        path.split(' ').map(str::to_string).collect()
    }
}

pub fn move_number(ply: f64, always: bool) -> String {
    let number = js::number_to_string((ply / 2.0).floor() + 1.0);
    if ply % 2.0 == 0.0 {
        format!("{number}.")
    } else if always {
        format!("{number}…")
    } else {
        String::new()
    }
}

pub(crate) fn to_fixed(x: f64, digits: usize) -> String {
    if !x.is_finite() || x >= 1e21 {
        return js::number_to_string(x);
    }
    let exact = format!("{x:.1100}");
    let (whole, fraction) = exact.split_once('.').unwrap_or((exact.as_str(), ""));
    let mut kept: Vec<u8> = whole
        .bytes()
        .chain(fraction.bytes().take(digits))
        .map(|b| b - b'0')
        .collect();
    if fraction.as_bytes().get(digits).is_some_and(|b| *b >= b'5') {
        let mut at = kept.len();
        loop {
            if at == 0 {
                kept.insert(0, 1);
                break;
            }
            at -= 1;
            if kept[at] == 9 {
                kept[at] = 0;
            } else {
                kept[at] += 1;
                break;
            }
        }
    }
    let split = kept.len() - digits;
    let text: String = kept.iter().map(|d| char::from(b'0' + d)).collect();
    let (whole, fraction) = text.split_at(split);
    if digits == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{fraction}")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Score {
    pub cp: Option<f64>,
    pub mate: Option<f64>,
}

pub fn format_eval(line: Option<Score>) -> String {
    let Some(line) = line else {
        return "…".into();
    };
    if let Some(mate) = line.mate {
        let sign = if mate < 0.0 { "−" } else { "" };
        return format!("#{sign}{}", js::number_to_string(mate.abs()));
    }
    let pawns = line.cp.unwrap_or(0.0) / 100.0;
    let sign = if pawns > 0.0 {
        "+"
    } else if pawns < 0.0 {
        "−"
    } else {
        ""
    };
    format!("{sign}{}", to_fixed(pawns.abs(), 1))
}

pub fn winning_chances(line: Option<Score>) -> f64 {
    let Some(line) = line else {
        return 0.0;
    };
    if let Some(mate) = line.mate {
        return if mate > 0.0 {
            1.0
        } else if mate < 0.0 {
            -1.0
        } else {
            0.0
        };
    }
    review::winning_chances(line.cp, None)
}

#[derive(Clone, Debug, Default)]
pub struct MoveInput<'a> {
    pub path: &'a str,
    pub uci: &'a str,
    pub fen: &'a str,
    pub ply: f64,
    pub child_ucis: &'a [String],
    pub variant: Variant,
}

#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AddedMove {
    pub child_path: String,
    pub child: Option<NewNode>,
}

#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct NewNode {
    pub uci: String,
    pub san: String,
    pub fen: String,
    pub ply: f64,
}

pub fn add_move_plan(input: &MoveInput) -> Option<AddedMove> {
    let mut pos = rules::setup_start(input.variant, input.fen)?;
    let played = rules::parse_uci(input.uci).and_then(|u| rules::legal_move(&pos, u))?;
    let played_uci = rules::make_uci(&played);
    let san = rules::san_and_play(&mut pos, played);
    let fen = rules::make_fen(&pos);
    let mut child_path = moves_of(input.path);
    child_path.push(played_uci.clone());
    let child = (!input.child_ucis.contains(&played_uci)).then_some(NewNode {
        uci: played_uci,
        san,
        fen,
        ply: input.ply + 1.0,
    });
    Some(AddedMove {
        child_path: path_of(&child_path),
        child,
    })
}

pub fn child_path(parent: &str, uci: &str) -> String {
    if parent.is_empty() {
        uci.to_string()
    } else {
        format!("{parent} {uci}")
    }
}

pub fn line_end(path: &str, chain: &[String]) -> String {
    let mut moves = moves_of(path);
    moves.extend(chain.iter().cloned());
    path_of(&moves)
}

#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeletePlan {
    pub parent_path: String,
    pub uci: Option<String>,
}

pub fn delete_at_plan(path: &str) -> DeletePlan {
    let mut moves = moves_of(path);
    match moves.pop() {
        Some(uci) if !uci.is_empty() => DeletePlan {
            parent_path: path_of(&moves),
            uci: Some(uci),
        },
        _ => DeletePlan {
            parent_path: String::new(),
            uci: None,
        },
    }
}

pub fn on_mainline(indices: &[u64]) -> bool {
    indices.iter().all(|index| *index == 0)
}

pub fn promote_plan(indices: &[u64]) -> Vec<(usize, u64)> {
    indices
        .iter()
        .enumerate()
        .filter(|(_, index)| **index != 0)
        .map(|(depth, index)| (depth, *index))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_are_read_from_and_written_to_a_comment() {
        let comment = "Strong [%clk 0:10:00] [%csl Ge4,Rd5] [%cal Bg1f3,Zz9z9]".to_string();
        let shapes = comment_shapes(std::slice::from_ref(&comment));
        let shape = |from: &str, to: &str, brush| Shape {
            from: from.into(),
            to: to.into(),
            brush,
        };
        assert_eq!(
            shapes,
            vec![
                shape("e4", "e4", 'G'),
                shape("d5", "d5", 'R'),
                shape("g1", "f3", 'B')
            ]
        );
        assert_eq!(
            with_comment_shapes(&comment, &[shape("e2", "e4", 'Y'), shape("f7", "f7", 'G')]),
            "Strong [%clk 0:10:00] [%csl Gf7] [%cal Ye2e4]"
        );
        assert_eq!(with_comment_shapes("[%cal Ge2e4]", &[]), "");
    }

    #[test]
    fn a_move_is_played_by_its_trees_variant() {
        let fen = "rnb1kbnr/ppp1pppp/8/q7/8/2N5/PPPP1PPP/R1BQKBNR[P] w KQkq - 2 4";
        let input = |variant| MoveInput {
            uci: "P@d4",
            fen,
            ply: 6.0,
            variant,
            ..MoveInput::default()
        };
        let plan = add_move_plan(&input(Variant::Crazyhouse)).unwrap();
        assert_eq!(plan.child.unwrap().san, "P@d4");
        assert_eq!(plan.child_path, "P@d4");
        assert!(add_move_plan(&input(Variant::Standard)).is_none());
    }

    #[test]
    fn a_comment_reads_without_its_commands() {
        assert_eq!(comment_text(" [%clk 0:15:06] "), "");
        assert_eq!(
            comment_text("Good idea [%eval 0.3] here [%clk 0:01:00]"),
            "Good idea here"
        );
        assert_eq!(comment_text("no commands"), "no commands");
        assert_eq!(comment_text("see [%clk"), "see [%clk");
    }

    #[test]
    fn an_edit_keeps_the_commands_and_the_text_as_typed() {
        let clock = " [%clk 0:15:06] ";
        assert_eq!(
            with_comment_text(clock, "Strong "),
            "Strong  [%clk 0:15:06]"
        );
        assert_eq!(with_comment_text(clock, ""), "[%clk 0:15:06]");
        assert_eq!(
            with_comment_text("old [%eval 1] [%clk 0:00:05]", "new"),
            "new [%eval 1] [%clk 0:00:05]"
        );
        assert_eq!(with_comment_text("old", "  "), "");
        assert_eq!(with_comment_text("old", "new"), "new");
        assert_eq!(comment_text(&with_comment_text(clock, "Strong ")), "Strong");
    }
}
