use super::{MAX_DEPTH, MAX_NODES, TreeNode, continues_line, tree_from_game};
use crate::gamedb::{self, Stored};
use crate::pgn::Game;
use crate::rules;
use crate::variant::Variant;

pub(crate) const MAX_GAMES: usize = 200;

const MOMENT_COMMANDS: [&str; 3] = ["clk", "emt", "eval"];

#[derive(Debug)]
pub struct Merged {
    pub tree: TreeNode,
    pub merged: usize,
    pub elsewhere: usize,
    pub no_room: usize,
}

struct Slot {
    node: TreeNode,
    played: usize,
    children: Vec<usize>,
}

#[derive(Default)]
pub struct Merger {
    slots: Vec<Slot>,
    start: Option<(Variant, String)>,
    merged: usize,
    elsewhere: usize,
    no_room: usize,
}

impl Merger {
    pub fn full(&self) -> bool {
        self.merged >= MAX_GAMES
    }

    pub fn no_room_for(&mut self, count: usize) {
        self.no_room += count;
    }

    pub fn unreadable(&mut self) {
        self.elsewhere += 1;
    }

    pub fn add_stored(&mut self, stored: &Stored) {
        if self.main_line_cannot_fit(stored) {
            self.no_room += 1;
            return;
        }
        match gamedb::game_of(stored) {
            Some(game) => self.add(&game),
            None => self.unreadable(),
        }
    }

    fn main_line_cannot_fit(&self, stored: &Stored) -> bool {
        let room = MAX_NODES.saturating_sub(self.moves());
        if stored.plies <= room
            || stored.plies > MAX_DEPTH
            || stored.fen.is_some()
            || gamedb::stored_header(stored, "Variant").is_some()
        {
            return false;
        }
        let start = rules::default_position(shakmaty::variant::Variant::Chess);
        let starts_here = self.start.as_ref().is_some_and(|(variant, fen)| {
            *variant == Variant::Standard && *fen == rules::make_fen(&start)
        });
        if !starts_here {
            return false;
        }
        let mut at = Some(0);
        let mut missing = 0;
        let readable = gamedb::walk_line(&start, &stored.moves, |_, m| {
            at = at.and_then(|at| self.child(at, &rules::make_uci(m)));
            missing += usize::from(at.is_none());
            true
        });
        readable && missing > room
    }

    pub fn add(&mut self, game: &Game) {
        let Some(tree) = tree_from_game(game) else {
            self.elsewhere += 1;
            return;
        };
        let start = (tree.variant(), tree.fen.clone());
        match &self.start {
            Some(first) if *first != start => {
                self.elsewhere += 1;
                return;
            }
            Some(_) => {}
            None => {
                self.start = Some(start);
                self.slots.push(Slot {
                    node: root_of(&tree),
                    played: 0,
                    children: Vec::new(),
                });
            }
        }
        if self.full() || self.moves() + self.moves_missing_from(&tree) > MAX_NODES {
            self.no_room += 1;
            return;
        }
        self.join(&tree, label(game));
        self.merged += 1;
    }

    pub fn finish(mut self) -> Option<Merged> {
        if self.merged == 0 {
            return None;
        }
        let mut built: Vec<Option<TreeNode>> = (0..self.slots.len()).map(|_| None).collect();
        for at in (0..self.slots.len()).rev() {
            let mut order = std::mem::take(&mut self.slots[at].children);
            order.sort_by_key(|&child| std::cmp::Reverse(self.slots[child].played));
            let mut node = std::mem::take(&mut self.slots[at].node);
            node.children = order
                .into_iter()
                .filter_map(|child| built.get_mut(child).and_then(Option::take))
                .collect();
            continues_line(&mut node.children);
            if let Some(place) = built.get_mut(at) {
                *place = Some(node);
            }
        }
        let tree = built.into_iter().next().flatten()?;
        Some(Merged {
            tree,
            merged: self.merged,
            elsewhere: self.elsewhere,
            no_room: self.no_room,
        })
    }

    fn moves(&self) -> usize {
        self.slots.len().saturating_sub(1)
    }

    fn child(&self, at: usize, uci: &str) -> Option<usize> {
        self.slots[at]
            .children
            .iter()
            .copied()
            .find(|&child| self.slots[child].node.uci == uci)
    }

    fn moves_missing_from(&self, tree: &TreeNode) -> usize {
        let mut count = 0;
        let mut stack: Vec<(Option<usize>, &TreeNode)> = vec![(Some(0), tree)];
        while let Some((at, node)) = stack.pop() {
            for child in &node.children {
                let found = at.and_then(|at| self.child(at, &child.uci));
                count += usize::from(found.is_none());
                stack.push((found, child));
            }
        }
        count
    }

    fn join(&mut self, tree: &TreeNode, label: String) {
        note(&mut self.slots[0].node.comments, tree.comments.as_deref());
        let mut end = 0;
        let mut stack: Vec<(usize, &TreeNode, bool)> = vec![(0, tree, true)];
        while let Some((at, node, on_main_line)) = stack.pop() {
            if on_main_line {
                if at > 0 {
                    self.slots[at].played += 1;
                }
                if node.children.is_empty() {
                    end = at;
                }
            }
            let mut next = Vec::with_capacity(node.children.len());
            for (index, child) in node.children.iter().enumerate() {
                let slot = match self.child(at, &child.uci) {
                    Some(slot) => slot,
                    None => {
                        let slot = self.slots.len();
                        self.slots.push(Slot {
                            node: TreeNode::leaf(
                                child.uci.clone(),
                                child.san.clone(),
                                child.fen.clone(),
                                child.ply,
                            ),
                            played: 0,
                            children: Vec::new(),
                        });
                        self.slots[at].children.push(slot);
                        slot
                    }
                };
                let into = &mut self.slots[slot].node;
                note(&mut into.comments, child.comments.as_deref());
                note(
                    &mut into.starting_comments,
                    child.starting_comments.as_deref(),
                );
                for &nag in child.nags.iter().flatten() {
                    let nags = into.nags.get_or_insert_with(Vec::new);
                    if !nags.contains(&nag) {
                        nags.push(nag);
                    }
                }
                next.push((slot, child, on_main_line && index == 0));
            }
            stack.extend(next.into_iter().rev());
        }
        if !label.is_empty() {
            self.slots[end]
                .node
                .comments
                .get_or_insert_with(Vec::new)
                .push(label);
        }
    }
}

pub fn merge_games<'a>(games: impl IntoIterator<Item = &'a Game>) -> Option<Merged> {
    let mut merger = Merger::default();
    for game in games {
        merger.add(game);
    }
    merger.finish()
}

fn root_of(tree: &TreeNode) -> TreeNode {
    let mut root = TreeNode::leaf(String::new(), String::new(), tree.fen.clone(), tree.ply);
    root.headers = Some(
        tree.headers
            .iter()
            .flat_map(super::Headers::iter)
            .filter(|(name, _)| *name == "Variant")
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
    );
    root
}

fn note(into: &mut Option<Vec<String>>, from: Option<&[String]>) {
    for comment in from.into_iter().flatten() {
        let Some(comment) = without_moment(comment) else {
            continue;
        };
        let list = into.get_or_insert_with(Vec::new);
        if !list.contains(&comment) {
            list.push(comment);
        }
    }
}

fn without_moment(comment: &str) -> Option<String> {
    let mut kept = String::new();
    let mut dropped = false;
    let mut rest = comment;
    while let Some(at) = rest.find("[%") {
        let Some(end) = rest[at..].find(']') else {
            break;
        };
        let command = &rest[at + 2..at + end];
        let name = command.split_whitespace().next().unwrap_or_default();
        kept.push_str(&rest[..at]);
        if MOMENT_COMMANDS.contains(&name) {
            dropped = true;
            kept.push(' ');
        } else {
            kept.push_str(&rest[at..at + end + 1]);
        }
        rest = &rest[at + end + 1..];
    }
    kept.push_str(rest);
    let kept = if dropped {
        kept.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        kept
    };
    (!kept.trim().is_empty()).then_some(kept)
}

pub(crate) fn label(game: &Game) -> String {
    let known = |name: &str| {
        game.header(name)
            .map(str::trim)
            .filter(|value| !value.is_empty() && !value.starts_with('?'))
    };
    let mut parts = vec![format!(
        "{} – {}",
        known("White").unwrap_or("?"),
        known("Black").unwrap_or("?")
    )];
    let result = known("Result").map(crate::result::GameResult::parse);
    if let Some(result) = result.filter(|result| result.is_decided()) {
        parts.push(result.to_string());
    }
    let year = known("Date")
        .and_then(|date| date.get(..4))
        .filter(|year| year.chars().all(|c| c.is_ascii_digit()));
    match (known("Event"), year) {
        (Some(event), Some(year)) => parts.push(format!("{event} {year}")),
        (Some(event), None) => parts.push(event.to_string()),
        (None, Some(year)) => parts.push(year.to_string()),
        (None, None) => {}
    }
    parts.join(", ").replace(['{', '}'], "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pgn::parse_pgn;
    use crate::tree::tree_from_pgn;
    use kchess_testkit::random::Rng;
    use shakmaty::Position as _;

    fn game(white: &str, black: &str, result: &str, moves: &str) -> String {
        format!(
            "[Event \"Open\"]\n[Date \"2024.05.01\"]\n[White \"{white}\"]\n[Black \"{black}\"]\n\
             [Result \"{result}\"]\n\n{moves} {result}\n\n"
        )
    }

    fn merged(pgn: &str) -> Merged {
        merge_games(&parse_pgn(pgn)).expect("games merged")
    }

    fn moves_at(tree: &TreeNode, path: &str) -> Vec<String> {
        tree.node_at(path)
            .children
            .iter()
            .map(|child| child.san.clone())
            .collect()
    }

    fn main_line(tree: &TreeNode) -> Vec<String> {
        let mut line = Vec::new();
        let mut node = tree;
        while let Some(next) = node.children.first() {
            line.push(next.san.clone());
            node = next;
        }
        line
    }

    #[test]
    fn games_sharing_their_first_moves_branch_where_they_part() {
        let pgn = [
            game("Ana", "Ben", "1-0", "1. e4 e5 2. Nf3 Nc6"),
            game("Carl", "Dora", "0-1", "1. e4 e5 2. Bc4"),
        ]
        .concat();
        let merged = merged(&pgn);
        assert_eq!((merged.merged, merged.elsewhere, merged.no_room), (2, 0, 0));
        assert_eq!(moves_at(&merged.tree, ""), ["e4"]);
        assert_eq!(moves_at(&merged.tree, "e2e4"), ["e5"]);
        assert_eq!(moves_at(&merged.tree, "e2e4 e7e5"), ["Nf3", "Bc4"]);
        assert_eq!(main_line(&merged.tree), ["e4", "e5", "Nf3", "Nc6"]);
    }

    #[test]
    fn a_transposition_stays_on_its_own_branch() {
        let pgn = [
            game("A", "B", "1-0", "1. e4 e5 2. Nf3 Nc6"),
            game("C", "D", "1-0", "1. Nf3 Nc6 2. e4 e5"),
        ]
        .concat();
        let tree = merged(&pgn).tree;
        assert_eq!(moves_at(&tree, ""), ["e4", "Nf3"]);
        let one = tree.node_at("e2e4 e7e5 g1f3 b8c6");
        let other = tree.node_at("g1f3 b8c6 e2e4 e7e5");
        let position = |fen: &str| fen.split(' ').take(4).collect::<Vec<_>>().join(" ");
        assert_eq!(position(&one.fen), position(&other.fen), "one position");
        assert_ne!(one.uci, other.uci, "by two lines");
    }

    #[test]
    fn comments_and_nags_are_kept_and_both_games_notes_on_a_shared_move() {
        let pgn = [
            game(
                "A",
                "B",
                "1-0",
                "1. e4 { Best by test [%clk 0:03:00] } e5 2. Nf3 $1 { [%eval 0.3] }",
            ),
            game(
                "C",
                "D",
                "0-1",
                "1. e4 $1 { A good start } e5 2. Nf3 $1 $14",
            ),
        ]
        .concat();
        let tree = merged(&pgn).tree;
        let e4 = tree.node_at("e2e4");
        assert_eq!(
            e4.comments.as_deref(),
            Some(&["Best by test".to_string(), "A good start".to_string()][..])
        );
        assert_eq!(e4.nags.as_deref(), Some(&[1][..]));
        let nf3 = tree.node_at("e2e4 e7e5 g1f3");
        assert_eq!(nf3.nags.as_deref(), Some(&[1, 14][..]));
        let ends: Vec<&str> = nf3.comments.iter().flatten().map(String::as_str).collect();
        assert_eq!(ends, ["A – B, 1-0, Open 2024", "C – D, 0-1, Open 2024"]);
    }

    #[test]
    fn games_from_another_start_or_variant_are_left_out() {
        let elsewhere = "[FEN \"4k3/8/8/8/8/8/4P3/4K3 w - - 0 1\"]\n[SetUp \"1\"]\n\n1. e4 *\n\n";
        let crazyhouse = "[Variant \"Crazyhouse\"]\n\n1. e4 e5 *\n\n";
        let pgn = [
            game("A", "B", "1-0", "1. e4 e5"),
            elsewhere.to_string(),
            crazyhouse.to_string(),
            game("C", "D", "1-0", "1. d4"),
        ]
        .concat();
        let both = merged(&pgn);
        assert_eq!((both.merged, both.elsewhere), (2, 2));
        assert_eq!(moves_at(&both.tree, ""), ["e4", "d4"]);
        let pgn = [elsewhere.to_string(), game("A", "B", "1-0", "1. e4")].concat();
        let merged = merged(&pgn);
        assert_eq!((merged.merged, merged.elsewhere), (1, 1));
        assert!(merged.tree.to_pgn().contains("[FEN \"4k3/"));
    }

    #[test]
    fn the_merged_tree_written_as_pgn_reads_back_the_same() {
        let pgn = [
            game(
                "A",
                "B",
                "1-0",
                "{ Opening note } 1. e4 { Best } e5 (1... c5 { Sicilian } 2. Nf3) 2. Nf3 $1",
            ),
            game("C", "D", "1/2-1/2", "1. e4 c5 2. Nc3 $6 { Closed }"),
            game("E", "F", "0-1", "1. e4 c5 2. Nf3 d6"),
            game("G", "H", "1-0", "1. d4 Nf6"),
        ]
        .concat();
        let tree = merged(&pgn).tree;
        assert_eq!(moves_at(&tree, "e2e4"), ["c5", "e5"]);
        assert_eq!(moves_at(&tree, "e2e4 c7c5"), ["Nf3", "Nc3"]);
        let written = tree.to_pgn();
        let mut read = tree_from_pgn(&written).expect("reads back");
        read.headers = tree.headers.clone();
        assert_eq!(read, tree, "{written}");
        assert_eq!(read.to_pgn(), written);
    }

    fn random_stored(rng: &mut Rng, plies: usize) -> Stored {
        let mut position = rules::default_position(shakmaty::variant::Variant::Chess);
        let mut moves = String::new();
        for ply in 0..plies {
            let legal = position.legal_moves();
            let Some(&played) = rng.pick(&legal) else {
                break;
            };
            let san = rules::san_and_play(&mut position, played);
            moves.push_str(&format!("{san} "));
            if ply == 3 && rng.chance(20) {
                moves.push_str("{ Noted } ");
            }
        }
        let start = match rng.below(20) {
            0 => "[Variant \"Chess960\"]\n",
            _ => "",
        };
        let pgn = format!("{start}[White \"A\"]\n[Black \"B\"]\n\n{moves}*\n");
        gamedb::store(&parse_pgn(&pgn).remove(0)).expect("stored")
    }

    #[test]
    fn stored_games_past_a_full_chapter_are_counted_as_if_each_had_been_built() {
        let mut rng = Rng::new(15);
        let mut games: Vec<Stored> = (0..180)
            .map(|_| {
                let plies = 1 + rng.below(160);
                random_stored(&mut rng, plies)
            })
            .collect();
        games.extend(games[..5].to_vec());
        let (mut stored, mut built) = (Merger::default(), Merger::default());
        let mut refused_unbuilt = 0;
        for game in &games {
            refused_unbuilt += usize::from(stored.main_line_cannot_fit(game));
            stored.add_stored(game);
            built.add(&gamedb::game_of(game).expect("read back"));
        }
        let (stored, built) = (stored.finish().unwrap(), built.finish().unwrap());
        assert!(
            refused_unbuilt > 0,
            "no game was refused by its moves alone"
        );
        assert_eq!(
            (stored.merged, stored.elsewhere, stored.no_room),
            (built.merged, built.elsewhere, built.no_room)
        );
        assert_eq!(refused_unbuilt, stored.no_room);
        assert_eq!(stored.tree, built.tree);
    }
}
