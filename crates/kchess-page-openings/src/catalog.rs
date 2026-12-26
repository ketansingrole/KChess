use super::*;
use kchess_domain::position::LineMove;

#[derive(Clone)]
pub(super) struct Entry {
    pub(super) name: String,
    pub(super) eco: String,
    pub(super) moves: Vec<String>,
    pub(super) fen: String,
    pub(super) san: String,
}

pub(super) fn line_of(moves: &[String]) -> Vec<LineMove> {
    let start = kchess_domain::rules::setup_start(Variant::Standard, STANDARD_FEN);
    start.map_or_else(Vec::new, |start| {
        kchess_domain::position::line(start, moves, false).1
    })
}

pub(super) fn opening_at(moves: &[String]) -> Option<(String, String)> {
    let named = kchess_domain::training::openings::opening_at(
        "standard",
        STANDARD_FEN,
        moves,
        moves.len() as f64,
    )?;
    Some((named.name, named.eco))
}

pub(super) fn entry(moves: &[String], name: Option<&str>) -> Option<Entry> {
    let steps = line_of(moves);
    let fen = steps.last()?.fen.clone();
    let line: Vec<String> = steps.iter().map(|step| step.uci.clone()).collect();
    let (opening, eco) = opening_at(&line)?;
    let san = steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            if index % 2 == 0 {
                format!("{}.{}", index / 2 + 1, step.san)
            } else {
                step.san.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    Some(Entry {
        name: name.map_or(opening, str::to_string),
        eco,
        moves: line,
        fen,
        san,
    })
}

pub(super) fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|letter| match letter {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            '’' | '`' => '\'',
            letter => letter,
        })
        .collect()
}

pub(super) fn fold_char(letter: char) -> char {
    let folded = fold(letter.encode_utf8(&mut [0; 4]));
    let mut chars = folded.chars();
    match (chars.next(), chars.next()) {
        (Some(one), None) => one,
        _ => letter,
    }
}

pub(super) fn first_move(node: &OpeningNode) -> Option<&str> {
    node.moves
        .as_ref()
        .and_then(|moves| moves.first().map(String::as_str))
        .or_else(|| node.children.iter().find_map(first_move))
}

pub(super) fn group_of(node: &OpeningNode) -> OpeningsGroup {
    let first = first_move(node);
    GROUPS
        .iter()
        .find(|(_, _, moves)| first.is_some_and(|first| moves.contains(&first)))
        .map_or(OpeningsGroup::Other, |(group, _, _)| *group)
}

pub(super) fn named(tree: &[OpeningNode]) -> Vec<(String, String, Vec<String>, String)> {
    fn walk(nodes: &[OpeningNode], out: &mut Vec<(String, String, Vec<String>, String)>) {
        for node in nodes {
            if let Some(moves) = &node.moves {
                let eco = node.eco.clone().unwrap_or_default();
                out.push((
                    node.name.clone(),
                    eco.clone(),
                    moves.clone(),
                    fold(&format!("{} {eco}", node.name)),
                ));
            }
            walk(&node.children, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, &mut out);
    out.sort_by(|a, b| a.2.len().cmp(&b.2.len()).then_with(|| a.3.cmp(&b.3)));
    out
}

pub(super) struct Catalog {
    pub(super) tree: &'static [OpeningNode],
    pub(super) named: Vec<(String, String, Vec<String>, String)>,
    pub(super) popular: Vec<Entry>,
}

pub(super) fn catalog() -> Arc<Catalog> {
    static CATALOG: OnceLock<Arc<Catalog>> = OnceLock::new();
    CATALOG
        .get_or_init(|| {
            let tree = opening_tree();
            let named = named(tree);
            let popular = kchess_domain::training::openings::POPULAR
                .iter()
                .filter_map(|line| {
                    let moves: Vec<String> = line.split(' ').map(str::to_string).collect();
                    entry(&moves, None)
                })
                .collect();
            Arc::new(Catalog {
                tree,
                named,
                popular,
            })
        })
        .clone()
}
