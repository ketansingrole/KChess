use serde::{Deserialize, Serialize};
use serde_json::Value;
use shakmaty::Position;
use shakmaty::variant::VariantPosition;

use crate::js;
use crate::keyed::Keyed;
use crate::pgn::{Game, PgnNode, make_pgn, parse_pgn};
use crate::position::starting_position;
use crate::rules;
use crate::trainer::analysis_tree::{self, moves_of, path_of};
use crate::variant::Variant;

pub mod merge;

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Headers(Keyed<String>);

impl Headers {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    pub fn insert(&mut self, name: &str, value: &str) {
        self.0.insert(name.to_string(), value.to_string());
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(name, value)| (name, value.as_str()))
    }
}

impl FromIterator<(String, String)> for Headers {
    fn from_iter<I: IntoIterator<Item = (String, String)>>(headers: I) -> Headers {
        let mut keyed = Keyed::default();
        for (name, value) in headers {
            keyed.insert(name, value);
        }
        Headers(keyed)
    }
}

impl<'de> Deserialize<'de> for Headers {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let stored = Keyed::<Value>::deserialize(deserializer)?;
        Ok(stored
            .0
            .into_iter()
            .filter_map(|(name, value)| match value {
                Value::String(value) => Some((name, value)),
                _ => None,
            })
            .collect())
    }
}

impl schemars::JsonSchema for Headers {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        Keyed::<String>::schema_name()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        Keyed::<String>::json_schema(generator)
    }
}

#[derive(Debug, Default, Serialize, Deserialize, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TreeNode {
    pub uci: String,
    pub san: String,
    pub fen: String,
    pub ply: u32,
    pub children: Vec<TreeNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<Headers>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comments: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starting_comments: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nags: Option<Vec<u32>>,
}

impl Drop for TreeNode {
    fn drop(&mut self) {
        let mut below = std::mem::take(&mut self.children);
        while let Some(mut node) = below.pop() {
            below.append(&mut node.children);
        }
    }
}

const MAX_TEXT: usize = 2_000_000;
const MAX_NODES: usize = 10_000;
const MAX_DEPTH: usize = 1024;

fn root_position(start: &VariantPosition) -> VariantPosition {
    if start.variant() == shakmaty::variant::Variant::Chess {
        rules::standard_from_fen(&rules::make_fen(start))
            .unwrap_or_else(|| rules::default_position(shakmaty::variant::Variant::Chess))
    } else {
        start.clone()
    }
}

pub fn tree_from_pgn(text: &str) -> Option<TreeNode> {
    if js::utf16_len(text) > MAX_TEXT {
        return None;
    }
    let mut games = parse_pgn(text);
    if games.len() != 1 {
        return None;
    }
    tree_from_game(&games.pop()?)
}

pub(crate) fn tree_from_game(game: &Game) -> Option<TreeNode> {
    let start = starting_position(game)?;
    let root_pos = root_position(&start);
    let root = TreeNode {
        uci: String::new(),
        san: String::new(),
        fen: rules::make_fen(&root_pos),
        ply: rules::ply_of(&root_pos),
        children: Vec::new(),
        headers: Some(game.headers.iter().cloned().collect()),
        comments: game.comments.clone(),
        starting_comments: None,
        nags: None,
    };
    walk(game, root, start)
}

struct Building {
    node: TreeNode,
    position: VariantPosition,
    moves: Vec<usize>,
    next: usize,
}

fn adopt(siblings: &mut Vec<TreeNode>, node: TreeNode) {
    let mut work: Vec<(Vec<usize>, TreeNode)> = vec![(Vec::new(), node)];
    while let Some((path, mut node)) = work.pop() {
        let mut list = &mut *siblings;
        for &at in &path {
            list = &mut list[at].children;
        }
        let Some(at) = list.iter().position(|sibling| sibling.uci == node.uci) else {
            list.push(node);
            continue;
        };
        let same = &mut list[at];
        let starting = node.starting_comments.take();
        let comments = node.comments.take();
        let (comments, starting) = if at == 0 {
            let joined: Vec<String> = starting.into_iter().chain(comments).flatten().collect();
            ((!joined.is_empty()).then_some(joined), None)
        } else {
            (comments, starting)
        };
        for (into, from) in [
            (&mut same.comments, comments),
            (&mut same.starting_comments, starting),
        ] {
            if let Some(from) = from {
                into.get_or_insert_with(Vec::new).extend(from);
            }
        }
        if let Some(nags) = node.nags.take() {
            let into = same.nags.get_or_insert_with(Vec::new);
            for nag in nags {
                if !into.contains(&nag) {
                    into.push(nag);
                }
            }
        }
        let mut inner = path;
        inner.push(at);
        for child in std::mem::take(&mut node.children).into_iter().rev() {
            work.push((inner.clone(), child));
        }
    }
}

fn walk(game: &Game, root: TreeNode, start: VariantPosition) -> Option<TreeNode> {
    let mut count = 0;
    let mut stack = vec![Building {
        node: root,
        position: start,
        moves: game.children(0).collect(),
        next: 0,
    }];
    loop {
        let depth = stack.len();
        let top = stack.last_mut()?;
        let Some(&child) = top.moves.get(top.next) else {
            let done = stack.pop()?;
            match stack.last_mut() {
                Some(parent) => adopt(&mut parent.node.children, done.node),
                None => return Some(done.node),
            }
            continue;
        };
        top.next += 1;
        count += 1;
        if count > MAX_NODES || depth > MAX_DEPTH {
            return None;
        }
        let data = &game.nodes[child];
        let m = rules::parse_san(&top.position, data.san.as_str())?;
        let mut position = top.position.clone();
        let uci = rules::make_uci(&m);
        let san = rules::san_and_play(&mut position, m);
        let node = TreeNode {
            uci,
            san,
            fen: rules::make_fen(&position),
            ply: top.node.ply + 1,
            children: Vec::new(),
            headers: None,
            comments: data.comments.clone(),
            starting_comments: data.starting_comments.clone(),
            nags: data.nags.clone(),
        };
        stack.push(Building {
            node,
            position,
            moves: game.children(child).collect(),
            next: 0,
        });
    }
}

pub fn valid_pgn(text: &str) -> bool {
    if js::utf16_len(text) > MAX_TEXT {
        return false;
    }
    let games = parse_pgn(text);
    let [game] = games.as_slice() else {
        return false;
    };
    let Some(start) = starting_position(game) else {
        return false;
    };
    check(game, &start)
}

pub(crate) struct PgnSummary {
    pub fen: String,
    pub plies: u32,
    pub comments: usize,
    pub variations: usize,
    pub headers: Vec<(String, String)>,
}

pub(crate) fn summarize_pgn(text: &str) -> Option<PgnSummary> {
    if js::utf16_len(text) > MAX_TEXT {
        return None;
    }
    let mut games = parse_pgn(text);
    if games.len() != 1 {
        return None;
    }
    let game = games.pop()?;
    let start = starting_position(&game)?;
    if !check(&game, &start) {
        return None;
    }
    let commented =
        |comments: &Option<Vec<String>>| comments.as_ref().is_some_and(|c| !c.is_empty());
    let mut comments = usize::from(commented(&game.comments));
    let mut variations = 0usize;
    let mut stack = vec![0];
    while let Some(node) = stack.pop() {
        let children: Vec<usize> = game.children(node).collect();
        variations += children.len().saturating_sub(1);
        for child in children {
            comments += usize::from(commented(&game.nodes[child].comments));
            stack.push(child);
        }
    }
    let mut position = start.clone();
    let mut plies = 0u32;
    for next in game.main_line() {
        let m = rules::parse_san(&position, game.nodes[next].san.as_str())?;
        position.play_unchecked(m);
        plies += 1;
    }
    let fen = if plies == 0 {
        rules::make_fen(&root_position(&start))
    } else {
        rules::make_fen(&position)
    };
    Some(PgnSummary {
        fen,
        plies,
        comments,
        variations,
        headers: game.headers,
    })
}

fn check(game: &Game, start: &VariantPosition) -> bool {
    let mut count = 0;
    let mut stack: Vec<(usize, VariantPosition, usize)> = game
        .children(0)
        .map(|child| (child, start.clone(), 1))
        .collect();
    stack.reverse();
    while let Some((node, mut position, depth)) = stack.pop() {
        count += 1;
        if count > MAX_NODES || depth > MAX_DEPTH {
            return false;
        }
        let Some(m) = rules::parse_san(&position, game.nodes[node].san.as_str()) else {
            return false;
        };
        position.play_unchecked(m);
        let children: Vec<usize> = game.children(node).collect();
        stack.extend(
            children
                .into_iter()
                .rev()
                .map(|child| (child, position.clone(), depth + 1)),
        );
    }
    true
}

pub fn tree_root(fen: &str) -> (String, u32) {
    let pos = rules::standard_from_fen(fen)
        .unwrap_or_else(|| rules::default_position(shakmaty::variant::Variant::Chess));
    (rules::make_fen(&pos), rules::ply_of(&pos))
}

#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct PvMove {
    pub san: String,
    pub uci: String,
    pub label: String,
    pub fen: String,
}

pub(crate) fn numbered<'a>(
    moves: impl IntoIterator<Item = (u32, &'a str)>,
) -> Vec<(Option<String>, &'a str)> {
    moves
        .into_iter()
        .enumerate()
        .map(|(index, (ply, san))| {
            let number = analysis_tree::move_number(f64::from(ply), index == 0);
            ((!number.is_empty()).then_some(number), san)
        })
        .collect()
}

pub fn numbered_line<'a>(moves: impl IntoIterator<Item = (u32, &'a str)>) -> String {
    numbered(moves)
        .into_iter()
        .map(|(number, san)| match number {
            Some(number) => format!("{number} {san}"),
            None => san.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn pv_san<S: AsRef<str>>(fen: &str, pv: &[S], max: usize, variant: Variant) -> Vec<PvMove> {
    let Some(mut pos) = rules::setup_start(variant, fen) else {
        return Vec::new();
    };
    let mut moves = Vec::new();
    for (ply, uci) in (rules::ply_of(&pos)..).zip(pv.iter().take(max)) {
        let uci = uci.as_ref();
        let Some(m) = rules::parse_uci(uci).and_then(|u| rules::legal_move(&pos, u)) else {
            break;
        };
        let number = analysis_tree::move_number(f64::from(ply), moves.is_empty());
        let san = rules::san_and_play(&mut pos, m);
        let label = if number.is_empty() {
            san.clone()
        } else {
            format!("{number} {san}")
        };
        moves.push(PvMove {
            san,
            uci: uci.to_string(),
            label,
            fen: rules::make_fen(&pos),
        });
    }
    moves
}

pub fn tree_to_pgn(root: &TreeNode, headers: Option<&Headers>) -> String {
    let mut game = Game::empty();
    for (key, value) in headers.into_iter().flat_map(Headers::iter) {
        game.put_header(key, value.to_string());
    }
    game.comments = root.comments.clone();
    let fen = root.fen.as_str();
    let variant = rules::pgn_variant(game.header("Variant"))
        .filter(|variant| *variant != shakmaty::variant::Variant::Chess);
    if let Some(variant) = variant {
        if let Some(pos) =
            rules::parse_fen(fen).and_then(|setup| rules::setup_position(variant, setup))
        {
            let start = rules::make_fen(&pos);
            if start == rules::make_fen(&rules::default_position(variant)) {
                game.remove_header("FEN");
            } else {
                game.put_header("FEN", start);
            }
        }
    } else if fen != rules::INITIAL_FEN
        && let Some(pos) = rules::standard_from_fen(fen)
    {
        if crate::variant::Variant::from_pgn_name(game.header("Variant"))
            != Some(crate::variant::Variant::Chess960)
        {
            game.remove_header("Variant");
        }
        let start = rules::make_fen(&pos);
        if start == rules::INITIAL_FEN {
            game.remove_header("FEN");
        } else {
            game.put_header("FEN", start);
        }
    }
    let mut stack: Vec<(&TreeNode, usize)> = vec![(root, 0)];
    while let Some((node, index)) = stack.pop() {
        let mut added = Vec::with_capacity(node.children.len());
        for child in &node.children {
            let move_node = PgnNode::with(
                &child.san,
                child.comments.clone(),
                child.starting_comments.clone(),
                child.nags.clone(),
            );
            added.push((child, game.add_move(index, move_node)));
        }
        stack.extend(added.into_iter().rev());
    }
    make_pgn(&game)
}

impl TreeNode {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.as_ref()?.get(name)
    }

    pub fn set_header(&mut self, name: &str, value: &str) {
        self.headers
            .get_or_insert_with(Default::default)
            .insert(name, value);
    }

    pub fn new(fen: Option<&str>) -> TreeNode {
        let (fen, ply) = tree_root(fen.unwrap_or(rules::INITIAL_FEN));
        TreeNode::leaf(String::new(), String::new(), fen, ply)
    }

    pub fn from_pgn(text: &str) -> Option<TreeNode> {
        tree_from_pgn(text)
    }

    pub fn leaf(uci: String, san: String, fen: String, ply: u32) -> TreeNode {
        TreeNode {
            uci,
            san,
            fen,
            ply,
            children: Vec::new(),
            headers: None,
            comments: None,
            starting_comments: None,
            nags: None,
        }
    }

    pub fn variant(&self) -> crate::variant::Variant {
        let name = self.header("Variant");
        crate::variant::Variant::from_pgn_name(name).unwrap_or(crate::variant::Variant::Standard)
    }

    pub fn to_pgn(&self) -> String {
        tree_to_pgn(self, self.headers.as_ref())
    }

    pub fn line_to(&self, path: &str) -> TreeNode {
        let alone = |node: &TreeNode, children: Vec<TreeNode>| TreeNode {
            uci: node.uci.clone(),
            san: node.san.clone(),
            fen: node.fen.clone(),
            ply: node.ply,
            children,
            headers: None,
            comments: node.comments.clone(),
            starting_comments: node.starting_comments.clone(),
            nags: node.nags.clone(),
        };
        let nodes = self.nodes_along(path);
        let mut line = Vec::new();
        for node in nodes.iter().skip(1).rev() {
            let mut next = vec![alone(node, line)];
            continues_line(&mut next);
            line = next;
        }
        let mut root = alone(self, line);
        root.headers = self
            .header("Variant")
            .map(|variant| Headers::from_iter([("Variant".to_string(), variant.to_string())]));
        root
    }

    pub fn nodes_along(&self, path: &str) -> Vec<&TreeNode> {
        let mut nodes = vec![self];
        for uci in moves_of(path) {
            let Some(parent) = nodes.last() else { break };
            match parent.children.iter().find(|child| child.uci == uci) {
                Some(next) => nodes.push(next),
                None => break,
            }
        }
        nodes
    }

    pub fn node_at(&self, path: &str) -> &TreeNode {
        self.nodes_along(path).last().copied().unwrap_or(self)
    }

    pub fn node_at_mut(&mut self, path: &str) -> &mut TreeNode {
        let mut node = self;
        for uci in moves_of(path) {
            let Some(index) = node.children.iter().position(|child| child.uci == uci) else {
                break;
            };
            node = &mut node.children[index];
        }
        node
    }

    pub fn existing_path(&self, path: &str) -> String {
        let moves: Vec<String> = self
            .nodes_along(path)
            .iter()
            .skip(1)
            .map(|node| node.uci.clone())
            .collect();
        path_of(&moves)
    }

    pub fn add_move(&mut self, path: &str, uci: &str) -> Option<String> {
        let variant = self.variant();
        let parent = self.node_at(path);
        let child_ucis: Vec<String> = parent
            .children
            .iter()
            .map(|child| child.uci.clone())
            .collect();
        let plan = analysis_tree::add_move_plan(&analysis_tree::MoveInput {
            path,
            uci,
            fen: &parent.fen,
            ply: f64::from(parent.ply),
            child_ucis: &child_ucis,
            variant,
        })?;
        if let Some(child) = plan.child {
            let child = TreeNode::leaf(child.uci, child.san, child.fen, child.ply as u32);
            self.node_at_mut(path).children.push(child);
        }
        Some(plan.child_path)
    }

    pub fn line_end(&self, path: &str) -> String {
        let mut chain = Vec::new();
        let mut node = self.node_at(path);
        while let Some(child) = node.children.first() {
            chain.push(child.uci.clone());
            node = child;
        }
        analysis_tree::line_end(path, &chain)
    }

    fn indices_along(&self, path: &str) -> Vec<u64> {
        let nodes = self.nodes_along(path);
        nodes
            .windows(2)
            .map(|pair| {
                pair[0]
                    .children
                    .iter()
                    .position(|child| child.uci == pair[1].uci)
                    .unwrap_or_default() as u64
            })
            .collect()
    }

    pub fn fork_before(&self, path: &str) -> Option<String> {
        let moves = moves_of(&self.existing_path(path));
        let last = self
            .indices_along(path)
            .iter()
            .rposition(|&index| index > 0)?;
        Some(path_of(&moves[..last]))
    }

    pub fn on_mainline(&self, path: &str) -> bool {
        analysis_tree::on_mainline(&self.indices_along(path))
    }

    pub fn delete_at(&mut self, path: &str) -> String {
        let plan = analysis_tree::delete_at_plan(path);
        if let Some(uci) = plan.uci {
            let children = &mut self.node_at_mut(&plan.parent_path).children;
            children.retain(|child| child.uci != uci);
            continues_line(children);
        }
        plan.parent_path
    }

    pub fn promote_one_level(&mut self, path: &str) {
        let plan = analysis_tree::promote_plan(&self.indices_along(path));
        self.move_first(path, &plan[plan.len().saturating_sub(1)..]);
    }

    pub fn promote(&mut self, path: &str) {
        let plan = analysis_tree::promote_plan(&self.indices_along(path));
        self.move_first(path, &plan);
    }

    fn move_first(&mut self, path: &str, plan: &[(usize, u64)]) {
        let moves = moves_of(path);
        for &(depth, from) in plan {
            let from = from as usize;
            let holder = self.node_at_mut(&path_of(&moves[..depth.min(moves.len())]));
            if from < holder.children.len() {
                let child = holder.children.remove(from);
                holder.children.insert(0, child);
                continues_line(&mut holder.children);
            }
        }
    }
}

fn continues_line(children: &mut [TreeNode]) {
    let Some(first) = children.first_mut() else {
        return;
    };
    let Some(mut notes) = first.starting_comments.take() else {
        return;
    };
    notes.extend(first.comments.take().into_iter().flatten());
    first.comments = Some(notes);
}

#[cfg(test)]
mod tests {
    #[test]
    fn headers_read_back_in_order_and_leave_out_what_is_not_text() {
        let tree: super::TreeNode = serde_json::from_str(
            r#"{"uci":"","san":"","fen":"8/8/8/8/8/8/8/8 w - - 0 1","ply":0,"children":[],
                "headers":{"White":"A","Round":3,"Black":"B"}}"#,
        )
        .expect("a stored tree");
        let headers: Vec<_> = tree.headers.iter().flat_map(super::Headers::iter).collect();
        assert_eq!(headers, [("White", "A"), ("Black", "B")]);
        assert_eq!(tree.header("Black"), Some("B"));
        assert_eq!(tree.header("Round"), None);
        let written = serde_json::to_value(&tree).expect("the tree as JSON");
        assert_eq!(
            written["headers"],
            serde_json::json!({ "White": "A", "Black": "B" })
        );
    }

    #[test]
    fn a_variant_tree_is_written_in_its_variant() {
        let written = |pgn: &str| tree_from_pgn(pgn).unwrap().to_pgn();
        let pgn = written("[Variant \"Crazyhouse\"]\n\n1. e4 d5 2. exd5 Qxd5 3. P@e3 *");
        assert!(pgn.contains("[Variant \"Crazyhouse\"]"), "{pgn}");
        assert!(!pgn.contains("[FEN"), "{pgn}");
        assert!(pgn.contains("3. P@e3"), "{pgn}");
        let held = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[Pp] w KQkq - 0 1";
        let pgn = written(&format!(
            "[Variant \"Crazyhouse\"]\n[FEN \"{held}\"]\n\n1. P@e4 *"
        ));
        assert!(pgn.contains(&format!("[FEN \"{held}\"]")), "{pgn}");
        assert!(pgn.contains("[Variant \"Crazyhouse\"]"), "{pgn}");
    }

    #[test]
    fn a_chess960_tree_keeps_its_variant() {
        let start = "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1";
        let tree = tree_from_pgn(&format!(
            "[Variant \"Chess960\"]\n[FEN \"{start}\"]\n\n1. e4 *"
        ))
        .unwrap();
        assert_eq!(tree.variant(), crate::variant::Variant::Chess960);
        let pgn = tree.to_pgn();
        assert!(pgn.contains("[Variant \"Chess960\"]"), "{pgn}");
        assert!(pgn.contains("[FEN \""), "{pgn}");
        assert_eq!(
            tree_from_pgn(&pgn).unwrap().variant(),
            crate::variant::Variant::Chess960
        );
    }

    #[test]
    fn the_deepest_tree_round_trips_on_a_small_stack() {
        let moves = ["Nf3", "Nf6", "Ng1", "Ng8"].repeat(256).join(" ");
        let pgn = format!("{moves} *");
        let small = std::thread::Builder::new().stack_size(256 * 1024);
        let written = small
            .spawn(move || {
                let tree = tree_from_pgn(&pgn).unwrap();
                let line = tree.line_to(&tree.line_end(""));
                let written = tree.to_pgn();
                drop((tree, line));
                written
            })
            .unwrap()
            .join()
            .unwrap();
        assert!(
            written.trim_end().ends_with("512. Ng1 Ng8 *"),
            "{}",
            &written[written.len() - 80..]
        );
    }

    use super::*;

    #[test]
    fn a_variation_repeating_its_main_move_joins_it() {
        let tree =
            TreeNode::from_pgn("1. e4 {Main} $1 (1. e4 {Alternative} $1 $3 e5) c5 *").unwrap();
        assert_eq!(tree.children.len(), 1);
        let e4 = &tree.children[0];
        assert_eq!(
            e4.comments.as_deref(),
            Some(&["Main".to_string(), "Alternative".to_string()][..])
        );
        assert_eq!(e4.nags.as_deref(), Some(&[1, 3][..]));
        let replies: Vec<&str> = e4.children.iter().map(|c| c.uci.as_str()).collect();
        assert_eq!(replies, ["c7c5", "e7e5"]);
        assert_eq!(tree.existing_path("e2e4 e7e5"), "e2e4 e7e5");
        let tree = TreeNode::from_pgn("1. e4 e5 2. Nf3 (2. Nf3 Nc6 (2... Nc6 3. Bb5)) *").unwrap();
        let nf3 = &tree.children[0].children[0].children;
        assert_eq!(nf3.len(), 1);
        assert_eq!(nf3[0].children.len(), 1);
        assert_eq!(nf3[0].children[0].children[0].uci, "f1b5");
    }

    #[test]
    fn a_promoted_variations_note_stays_on_its_move_when_saved() {
        let mut tree = TreeNode::from_pgn("1. e4 e5 ( {Sicilian idea} 1... c5 ) *").unwrap();
        tree.promote("e2e4 c7c5");
        assert_eq!(tree.children[0].children[0].uci, "c7c5");
        let saved = tree_to_pgn(&tree, None);
        let reopened = TreeNode::from_pgn(&saved).unwrap();
        assert_eq!(reopened.children[0].comments, None, "{saved}");
        let c5 = &reopened.children[0].children[0];
        assert_eq!(c5.uci, "c7c5");
        assert_eq!(
            c5.comments.as_deref(),
            Some(&["Sicilian idea".to_string()][..])
        );
        let mut tree = TreeNode::from_pgn("1. e4 e5 ( {Sicilian idea} 1... c5 ) *").unwrap();
        tree.delete_at("e2e4 e7e5");
        let saved = tree_to_pgn(&tree, None);
        let reopened = TreeNode::from_pgn(&saved).unwrap();
        assert_eq!(reopened.children[0].comments, None, "{saved}");
    }

    #[test]
    fn promoting_one_level_leaves_the_outer_variation_where_it_was() {
        let written = "1. e4 e5 ( 1... c5 2. Nf3 ( 2. c3 ) ) *";
        let first = |tree: &TreeNode| {
            let black = &tree.children[0].children;
            let sicilian = black.iter().find(|reply| reply.uci == "c7c5").unwrap();
            [black[0].uci.clone(), sicilian.children[0].uci.clone()]
        };
        let mut tree = TreeNode::from_pgn(written).unwrap();
        tree.promote_one_level("e2e4 c7c5 c2c3");
        assert_eq!(first(&tree), ["e7e5", "c2c3"]);
        tree.promote_one_level("e2e4 c7c5 c2c3");
        assert_eq!(first(&tree), ["c7c5", "c2c3"]);
        let mut tree = TreeNode::from_pgn(written).unwrap();
        tree.promote("e2e4 c7c5 c2c3");
        assert_eq!(first(&tree), ["c7c5", "c2c3"]);
    }

    #[test]
    fn a_merged_variations_note_stays_on_its_move_when_saved() {
        let tree = TreeNode::from_pgn("1. e4 e5 ( {Black's idea} 1... e5 2. Nf3 ) *").unwrap();
        let note = Some(&["Black's idea".to_string()][..]);
        let e5 = &tree.children[0].children[0];
        assert_eq!(e5.comments.as_deref(), note);
        let saved = tree_to_pgn(&tree, None);
        let reopened = TreeNode::from_pgn(&saved).unwrap();
        assert_eq!(reopened.children[0].comments, None, "{saved}");
        assert_eq!(reopened.children[0].children[0].comments.as_deref(), note);
        let tree = TreeNode::from_pgn("1. e4 e5 ( {Sharp} 1... c5 ) ( {Solid} 1... c5 2. Nf3 ) *")
            .unwrap();
        let c5 = &tree.children[0].children[1];
        assert_eq!(
            c5.starting_comments.as_deref(),
            Some(&["Sharp".to_string(), "Solid".to_string()][..])
        );
        let saved = tree_to_pgn(&tree, None);
        assert_eq!(TreeNode::from_pgn(&saved).unwrap(), tree, "{saved}");
    }

    #[test]
    fn a_copied_lines_note_stays_on_its_move() {
        let tree = TreeNode::from_pgn("1. e4 e5 ( {Sicilian idea} 1... c5 ) *").unwrap();
        let c5 = &tree.children[0].children[1];
        let path = format!("{} {}", tree.children[0].uci, c5.uci);
        let copied = tree_to_pgn(&tree.line_to(&path), None);
        let reopened = TreeNode::from_pgn(&copied).unwrap();
        assert_eq!(reopened.children[0].comments, None, "{copied}");
        assert_eq!(
            reopened.children[0].children[0].comments.as_deref(),
            Some(&["Sicilian idea".to_string()][..]),
            "{copied}"
        );
    }

    #[test]
    fn a_copied_lines_first_note_stays_on_its_move() {
        let tree = TreeNode::from_pgn("1. e4 ( {Queen's Pawn idea} 1. d4 ) *").unwrap();
        let d4 = &tree.children[1];
        let copied = tree_to_pgn(&tree.line_to(&d4.uci), None);
        let reopened = TreeNode::from_pgn(&copied).unwrap();
        assert_eq!(reopened.comments, None, "{copied}");
        assert_eq!(
            reopened.children[0].comments.as_deref(),
            Some(&["Queen's Pawn idea".to_string()][..]),
            "{copied}"
        );
    }

    fn shuffle(plies: usize) -> String {
        let knights = ["Nf3", "Nf6", "Ng1", "Ng8"];
        (0..plies)
            .map(|ply| match ply % 2 {
                0 => format!("{}. {}", ply / 2 + 1, knights[ply % 4]),
                _ => knights[ply % 4].to_string(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn accepted(pgn: &str) -> bool {
        let built = tree_from_pgn(pgn).is_some();
        assert_eq!(valid_pgn(pgn), built, "the two readers agree");
        built
    }

    #[test]
    fn a_document_is_read_up_to_its_length_limit() {
        let game = "1. e4 *";
        let padded = |len: usize| format!("{game}{}", " ".repeat(len - game.len()));
        assert!(accepted(&padded(MAX_TEXT)));
        assert!(!accepted(&padded(MAX_TEXT + 1)));
    }

    #[test]
    fn a_tree_is_read_up_to_its_node_limit() {
        let with = |nodes: usize| format!("1. e4 {} *", "(1. d4) ".repeat(nodes - 1));
        assert!(accepted(&with(MAX_NODES)));
        assert!(!accepted(&with(MAX_NODES + 1)));
    }

    #[test]
    fn a_tree_is_read_up_to_its_depth_limit() {
        let deepest = tree_from_pgn(&shuffle(MAX_DEPTH)).unwrap();
        let mut node = &deepest;
        while let Some(next) = node.children.first() {
            node = next;
        }
        assert_eq!(node.ply, MAX_DEPTH as u32);
        assert!(accepted(&shuffle(MAX_DEPTH)));
        assert!(!accepted(&shuffle(MAX_DEPTH + 1)));
    }

    #[test]
    fn deeply_nested_variations_are_held_to_the_depth_limit() {
        let nested = |levels: usize| {
            let moves = ["Nf3", "Nf6", "Ng1", "Ng8"];
            let mut pgn = String::from(moves[0]);
            for level in 0..levels {
                pgn.push_str(&format!(
                    " ( {} {}",
                    moves[level % 4],
                    moves[(level + 1) % 4]
                ));
            }
            pgn.push_str(&" )".repeat(levels));
            pgn.push_str(" *");
            pgn
        };
        let deepest = |pgn: &str| {
            let tree = tree_from_pgn(pgn)?;
            let mut deepest = 0;
            let mut stack = vec![&tree];
            while let Some(node) = stack.pop() {
                deepest = deepest.max(node.ply);
                stack.extend(&node.children);
            }
            Some(deepest)
        };
        assert_eq!(deepest(&nested(MAX_DEPTH - 1)), Some(MAX_DEPTH as u32));
        assert_eq!(deepest(&nested(MAX_DEPTH)), None);
        let hostile = nested(4 * MAX_DEPTH);
        let refused = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || (tree_from_pgn(&hostile).is_none(), valid_pgn(&hostile)))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(refused, (true, false));
    }
}
