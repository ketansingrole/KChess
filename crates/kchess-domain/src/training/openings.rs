use serde::{Deserialize, Serialize};
use shakmaty::Position;
use std::collections::HashMap;
use std::sync::OnceLock;

use super::js_slice_end;
use crate::variant::Variant;
use crate::{position, rules};

const OPENINGS_JSON: &str = include_str!("../../data/openings.json");
use crate::rules::INITIAL_FEN as START;

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct OpeningName {
    pub eco: String,
    pub name: String,
}

struct Line {
    eco: String,
    name: String,
    moves: Vec<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct Data {
    lines: Vec<(String, String, String)>,
}

fn lines() -> &'static [Line] {
    static LINES: OnceLock<Vec<Line>> = OnceLock::new();
    LINES.get_or_init(|| {
        let data: Data = crate::embedded::parse("openings", OPENINGS_JSON);
        data.lines
            .into_iter()
            .map(|(eco, name, moves)| Line {
                eco,
                name,
                moves: moves.split(' ').map(str::to_string).collect(),
            })
            .collect()
    })
}

fn table() -> &'static HashMap<String, usize> {
    static TABLE: OnceLock<HashMap<String, usize>> = OnceLock::new();
    TABLE.get_or_init(|| build_table(lines()))
}

fn build_table(all: &[Line]) -> HashMap<String, usize> {
    let mut table: HashMap<String, usize> = HashMap::new();
    let Some(start) = rules::setup_start(Variant::Standard, START) else {
        return table;
    };
    for (index, line) in all.iter().enumerate() {
        let mut pos = start.clone();
        let played = line.moves.iter().all(|uci| {
            let Some(m) = rules::parse_uci(uci).and_then(|u| rules::legal_move(&pos, u)) else {
                return false;
            };
            pos.play_unchecked(m);
            true
        });
        if !played {
            continue;
        }
        let key = rules::repetition_key(&rules::make_fen(&pos));
        let shorter = table
            .get(&key)
            .is_none_or(|&known| line.moves.len() < all[known].moves.len());
        if shorter {
            table.insert(key, index);
        }
    }
    table
}

fn placement_hash(pos: &impl Position) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    pos.board().hash(&mut hasher);
    pos.turn().hash(&mut hasher);
    hasher.finish()
}

fn placements() -> &'static std::collections::HashSet<u64> {
    static PLACEMENTS: OnceLock<std::collections::HashSet<u64>> = OnceLock::new();
    PLACEMENTS.get_or_init(|| {
        let Some(start) = rules::setup_start(Variant::Standard, START) else {
            return std::collections::HashSet::new();
        };
        let mut placements = std::collections::HashSet::new();
        for line in lines() {
            let mut pos = start.clone();
            placements.insert(placement_hash(&pos));
            for uci in &line.moves {
                let Some(m) = rules::parse_uci(uci).and_then(|u| rules::legal_move(&pos, u)) else {
                    break;
                };
                pos.play_unchecked(m);
            }
            placements.insert(placement_hash(&pos));
        }
        placements
    })
}

pub fn opening_at<S: AsRef<str>>(
    variant: &str,
    fen: &str,
    moves: &[S],
    ply: f64,
) -> Option<OpeningName> {
    if variant != "standard" {
        return None;
    }
    let mut pos = rules::setup_start(Variant::Standard, fen)?;
    let books = table();
    let placements = placements();
    let named = lines();
    let name_of = |pos: &shakmaty::variant::VariantPosition| {
        if !placements.contains(&placement_hash(pos)) {
            return None;
        }
        books
            .get(&rules::repetition_key(&rules::make_fen(pos)))
            .map(|&index| &named[index])
    };
    let end = js_slice_end(moves.len(), ply);
    let mut found = name_of(&pos);
    for text in &moves[..end] {
        let Some(m) = rules::parse_uci(text.as_ref()).and_then(|u| rules::legal_move(&pos, u))
        else {
            break;
        };
        pos.play_unchecked(m);
        if let Some(line) = name_of(&pos) {
            found = Some(line);
        }
    }
    found.map(|line| OpeningName {
        eco: line.eco.clone(),
        name: line.name.clone(),
    })
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct OpeningNode {
    pub name: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eco: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moves: Option<Vec<String>>,
    pub children: Vec<OpeningNode>,
}

impl OpeningNode {
    fn new(name: String, label: String) -> OpeningNode {
        OpeningNode {
            name,
            label,
            eco: None,
            moves: None,
            children: Vec::new(),
        }
    }
    fn child(&mut self, name: String, label: &str) -> &mut OpeningNode {
        let at = match self.children.iter().position(|child| child.name == name) {
            Some(at) => at,
            None => {
                self.children
                    .push(OpeningNode::new(name, label.to_string()));
                self.children.len() - 1
            }
        };
        &mut self.children[at]
    }
    fn sort(&mut self) {
        self.children
            .sort_by_cached_key(|child| child.label.to_lowercase());
        self.children.iter_mut().for_each(OpeningNode::sort);
    }
}

pub fn opening_tree() -> &'static Vec<OpeningNode> {
    static TREE: OnceLock<Vec<OpeningNode>> = OnceLock::new();
    TREE.get_or_init(|| build_opening_tree(lines()))
}

fn build_opening_tree(lines: &[Line]) -> Vec<OpeningNode> {
    let mut families: Vec<OpeningNode> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for line in lines {
        let (family, variations) = match line.name.split_once(": ") {
            Some((family, rest)) => (family, rest.split(", ").collect::<Vec<_>>()),
            None => (line.name.as_str(), Vec::new()),
        };
        let at = *index.entry(family.to_string()).or_insert_with(|| {
            families.push(OpeningNode::new(family.to_string(), family.to_string()));
            families.len() - 1
        });
        let mut node = &mut families[at];
        for (depth, label) in variations.iter().enumerate() {
            let name = format!("{family}: {}", variations[..=depth].join(", "));
            node = node.child(name, label);
        }
        if node
            .moves
            .as_ref()
            .is_none_or(|known| line.moves.len() < known.len())
        {
            node.eco = Some(line.eco.clone());
            node.moves = Some(line.moves.clone());
        }
    }
    let names: Vec<String> = families.iter().map(|family| family.name.clone()).collect();
    let parent_of = |name: &str| {
        names
            .iter()
            .filter(|other| {
                name.starts_with(other.as_str()) && name[other.len()..].starts_with(' ')
            })
            .max_by_key(|other| other.len())
            .cloned()
    };
    let parents: Vec<Option<String>> = names.iter().map(|name| parent_of(name)).collect();
    let mut longest_first: Vec<usize> = (0..families.len()).collect();
    longest_first.sort_by_key(|&i| std::cmp::Reverse(names[i].len()));
    let mut slots: Vec<Option<OpeningNode>> = families.into_iter().map(Some).collect();
    for i in longest_first {
        let Some(parent) = &parents[i] else { continue };
        let Some(mut family) = slots[i].take() else {
            continue;
        };
        family.label = family.name[parent.len() + 1..].to_string();
        if let Some(target) = slots[index[parent]].as_mut() {
            target.children.push(family);
        }
    }
    let mut roots: Vec<OpeningNode> = slots.into_iter().flatten().collect();
    roots.sort_by_cached_key(|root| root.name.to_lowercase());
    roots.iter_mut().for_each(OpeningNode::sort);
    roots
}

pub fn wikibooks_title<S: AsRef<str>>(moves: &[S]) -> Option<String> {
    if moves.is_empty() {
        return None;
    }
    let start = rules::setup_start(Variant::Standard, START)?;
    let (_, line) = position::line(start, moves, false, false);
    if line.len() != moves.len() {
        return None;
    }
    let mut title = String::from("Chess_Opening_Theory");
    for (ply, step) in line.iter().enumerate() {
        let number = ply / 2 + 1;
        let dots = if ply % 2 == 0 { "._" } else { "..." };
        title.push_str(&format!("/{number}{dots}{}", step.san));
    }
    Some(title)
}

pub fn line_fens<S: AsRef<str>>(moves: &[S]) -> Option<Vec<String>> {
    let start = rules::setup_start(Variant::Standard, START)?;
    let first = rules::make_fen(&start);
    let (_, line) = position::line(start, moves, false, false);
    if line.len() != moves.len() {
        return None;
    }
    Some(
        std::iter::once(first)
            .chain(line.into_iter().map(|step| step.fen))
            .collect(),
    )
}

pub const RUY_LOPEZ_CHIGORIN: [&str; 24] = [
    "e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6", "b5a4", "g8f6", "e1g1", "f8e7", "f1e1", "b7b5",
    "a4b3", "d7d6", "c2c3", "e8g8", "h2h3", "c6a5", "b3c2", "c7c5", "d2d4", "d8c7", "b1d2", "c5d4",
];

pub const POPULAR: [&str; 12] = [
    "e2e4 c7c5",
    "e2e4 e7e6",
    "e2e4 c7c6",
    "e2e4 e7e5 g1f3 b8c6 f1b5",
    "e2e4 e7e5 g1f3 b8c6 f1c4",
    "e2e4 d7d5",
    "d2d4 d7d5 c2c4",
    "d2d4 d7d5 c2c4 c7c6",
    "d2d4 g8f6 c2c4 g7g6 b1c3",
    "d2d4 g8f6 c2c4 e7e6 b1c3 f8b4",
    "d2d4 d7d5 g1f3 g8f6 c1f4",
    "c2c4",
];

pub fn popular_positions() -> Vec<(String, String)> {
    POPULAR
        .iter()
        .filter_map(|line| {
            let moves: Vec<&str> = line.split(' ').collect();
            let name = opening_at("standard", START, &moves, moves.len() as f64)?.name;
            let fen = line_fens(&moves)?.pop()?;
            Some((name, fen))
        })
        .collect()
}

pub fn opening_key(name: &str) -> String {
    let (family, rest) = name.split_once(": ").unwrap_or((name, ""));
    let named = match rest
        .split(", ")
        .next()
        .filter(|variation| !variation.is_empty())
    {
        Some(variation) => format!("{family} {variation}"),
        None => family.to_string(),
    };
    let plain: String = named
        .chars()
        .filter_map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => Some('a'),
            'é' | 'è' | 'ê' | 'ë' => Some('e'),
            'í' | 'ì' | 'î' | 'ï' => Some('i'),
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => Some('o'),
            'ú' | 'ù' | 'û' | 'ü' => Some('u'),
            'ć' | 'ç' | 'č' => Some('c'),
            'ñ' | 'ń' => Some('n'),
            c if c.is_ascii_alphanumeric() || c == '-' || c == ' ' => Some(c),
            _ => None,
        })
        .collect();
    plain.split_whitespace().collect::<Vec<_>>().join("_")
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExplorerMove {
    pub uci: String,
    #[serde(default)]
    pub white: f64,
    #[serde(default)]
    pub draws: f64,
    #[serde(default)]
    pub black: f64,
}

const REPLIES_MAX: usize = 3;
const REPLIES_COVER: f64 = 0.8;
const REPLY_SHARE_MIN: f64 = 0.05;

pub fn opening_replies(moves: &[ExplorerMove], yours: bool) -> Vec<String> {
    let games = |entry: &ExplorerMove| entry.white + entry.draws + entry.black;
    let mut played: Vec<&ExplorerMove> = moves.iter().filter(|entry| games(entry) > 0.0).collect();
    played.sort_by(|a, b| games(b).total_cmp(&games(a)));
    let total: f64 = played.iter().map(|entry| games(entry)).sum();
    if yours {
        return played
            .first()
            .map(|entry| entry.uci.clone())
            .into_iter()
            .collect();
    }
    let mut picked = Vec::new();
    let mut covered = 0.0;
    for entry in played {
        let share = games(entry) / total;
        if picked.len() >= REPLIES_MAX
            || (!picked.is_empty() && (covered >= REPLIES_COVER || share < REPLY_SHARE_MIN))
        {
            break;
        }
        covered += share;
        picked.push(entry.uci.clone());
    }
    picked
}
