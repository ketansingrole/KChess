use std::collections::VecDeque;

use crate::game::tree::TreeNode;

const UNDO_STEPS_KEPT: usize = 200;

pub(super) struct Snapshot {
    pub root: TreeNode,
    pub path: String,
}

struct Step {
    changes: Vec<Change>,
    path: String,
}

struct Change {
    at: Vec<usize>,
    into: Replacement,
}

enum Replacement {
    Fields(Box<TreeNode>),
    Children(Vec<Child>),
}

enum Child {
    Kept(usize),
    New(Box<TreeNode>),
}

struct Pair<'a> {
    from: &'a TreeNode,
    to: &'a TreeNode,
    parent: usize,
    index: usize,
}

fn without_children(node: &TreeNode) -> TreeNode {
    TreeNode {
        uci: node.uci.clone(),
        san: node.san.clone(),
        fen: node.fen.clone(),
        ply: node.ply,
        children: Vec::new(),
        headers: node.headers.clone(),
        comments: node.comments.clone(),
        starting_comments: node.starting_comments.clone(),
        nags: node.nags.clone(),
    }
}

fn same_fields(one: &TreeNode, other: &TreeNode) -> bool {
    let TreeNode {
        uci,
        san,
        fen,
        ply,
        children: _,
        headers,
        comments,
        starting_comments,
        nags,
    } = one;
    *uci == other.uci
        && *san == other.san
        && *fen == other.fen
        && *ply == other.ply
        && *headers == other.headers
        && *comments == other.comments
        && *starting_comments == other.starting_comments
        && *nags == other.nags
}

fn same_moves(one: &[TreeNode], other: &[TreeNode]) -> bool {
    one.len() == other.len()
        && one
            .iter()
            .zip(other)
            .all(|(one, other)| one.uci == other.uci)
}

fn rearranged(from: &[TreeNode], to: &[TreeNode]) -> Vec<Child> {
    let mut taken = vec![false; from.len()];
    to.iter()
        .map(|child| {
            let kept = from
                .iter()
                .zip(&taken)
                .position(|(old, taken)| !taken && old.uci == child.uci);
            match kept {
                Some(index) => {
                    taken[index] = true;
                    Child::Kept(index)
                }
                None => Child::New(Box::new(child.clone())),
            }
        })
        .collect()
}

fn place_of(pairs: &[Pair<'_>], mut at: usize) -> Vec<usize> {
    let mut place = Vec::new();
    while at > 0 {
        place.push(pairs[at].index);
        at = pairs[at].parent;
    }
    place.reverse();
    place
}

fn changes_between(from: &TreeNode, to: &TreeNode) -> Vec<Change> {
    let mut changes = Vec::new();
    let mut pairs = vec![Pair {
        from,
        to,
        parent: 0,
        index: 0,
    }];
    let mut at = 0;
    while let Some(&Pair { from, to, .. }) = pairs.get(at) {
        if !same_fields(from, to) {
            changes.push(Change {
                at: place_of(&pairs, at),
                into: Replacement::Fields(Box::new(without_children(to))),
            });
        }
        let pair = |index: usize, old: usize| Pair {
            from: &from.children[old],
            to: &to.children[index],
            parent: at,
            index,
        };
        if same_moves(&from.children, &to.children) {
            pairs.extend((0..to.children.len()).map(|index| pair(index, index)));
        } else {
            let children = rearranged(&from.children, &to.children);
            for (index, child) in children.iter().enumerate() {
                if let Child::Kept(old) = child {
                    pairs.push(pair(index, *old));
                }
            }
            changes.push(Change {
                at: place_of(&pairs, at),
                into: Replacement::Children(children),
            });
        }
        at += 1;
    }
    changes
}

fn replace_fields(node: &mut TreeNode, mut fields: Box<TreeNode>) -> Replacement {
    fields.children = std::mem::take(&mut node.children);
    std::mem::swap(node, &mut fields);
    Replacement::Fields(fields)
}

fn replace_children(node: &mut TreeNode, children: Vec<Child>) -> Replacement {
    let mut old: Vec<Option<TreeNode>> = std::mem::take(&mut node.children)
        .into_iter()
        .map(Some)
        .collect();
    let mut kept_at = vec![None; old.len()];
    for (index, child) in children.into_iter().enumerate() {
        let child = match child {
            Child::Kept(from) => {
                kept_at[from] = Some(index);
                old[from].take()
            }
            Child::New(child) => Some(*child),
        };
        node.children.extend(child);
    }
    Replacement::Children(
        old.into_iter()
            .zip(kept_at)
            .filter_map(|(gone, kept)| match kept {
                Some(index) => Some(Child::Kept(index)),
                None => gone.map(|gone| Child::New(Box::new(gone))),
            })
            .collect(),
    )
}

fn apply(root: &mut TreeNode, changes: Vec<Change>) -> Vec<Change> {
    let mut back: Vec<Change> = changes
        .into_iter()
        .map(|Change { at, into }| {
            let node = at
                .iter()
                .fold(&mut *root, |node, &index| &mut node.children[index]);
            let into = match into {
                Replacement::Fields(fields) => replace_fields(node, fields),
                Replacement::Children(children) => replace_children(node, children),
            };
            Change { at, into }
        })
        .collect();
    back.reverse();
    back
}

pub(super) struct Edits {
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    root: TreeNode,
    path: String,
    typing: Option<String>,
}

impl Edits {
    pub(crate) fn new(root: &TreeNode, path: &str) -> Edits {
        Edits {
            undo: VecDeque::new(),
            redo: Vec::new(),
            root: root.clone(),
            path: path.to_string(),
            typing: None,
        }
    }

    pub(crate) fn reset(&mut self, root: &TreeNode, path: &str) {
        *self = Edits::new(root, path);
    }

    pub(crate) fn track(&mut self, root: &TreeNode, path: &str, typing: Option<String>) {
        let mut changes = changes_between(&self.root, root);
        if changes.is_empty() {
            self.path = path.to_string();
            if typing.is_none() {
                self.typing = None;
            }
            return;
        }
        if typing.is_some()
            && typing == self.typing
            && let Some(joined) = self.undo.pop_back()
        {
            self.step(joined);
            changes = changes_between(&self.root, root);
        }
        let back = self.step(Step {
            changes,
            path: path.to_string(),
        });
        self.undo.push_back(back);
        if self.undo.len() > UNDO_STEPS_KEPT {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.typing = typing;
    }

    fn step(&mut self, Step { changes, path }: Step) -> Step {
        Step {
            changes: apply(&mut self.root, changes),
            path: std::mem::replace(&mut self.path, path),
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            root: self.root.clone(),
            path: self.path.clone(),
        }
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub(crate) fn undo(&mut self) -> Option<Snapshot> {
        let previous = self.undo.pop_back()?;
        let forward = self.step(previous);
        self.redo.push(forward);
        self.typing = None;
        Some(self.snapshot())
    }

    pub(crate) fn redo(&mut self) -> Option<Snapshot> {
        let next = self.redo.pop()?;
        let back = self.step(next);
        self.undo.push_back(back);
        self.typing = None;
        Some(self.snapshot())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kchess_testkit::random::{self, Rng};

    fn tree(moves: &[&str]) -> TreeNode {
        let mut root = TreeNode::new(None);
        let mut path = String::new();
        for uci in moves {
            path = root.add_move(&path, uci).expect("a legal move");
        }
        root
    }

    #[test]
    fn moves_are_undone_and_redone_in_order() {
        let empty = tree(&[]);
        let mut edits = Edits::new(&empty, "");
        assert!(!edits.can_undo());
        let one = tree(&["e2e4"]);
        edits.track(&one, "e2e4", None);
        let two = tree(&["e2e4", "e7e5"]);
        edits.track(&two, "e2e4 e7e5", None);

        edits.track(&two, "", None);

        let back = edits.undo().expect("a step");
        assert!(back.root == one && back.path == "e2e4");
        let back = edits.undo().expect("a step");
        assert!(back.root == empty && back.path.is_empty());
        assert!(edits.undo().is_none());

        let again = edits.redo().expect("a step");
        assert!(again.root == one);

        edits.track(&tree(&["d2d4"]), "d2d4", None);
        assert!(!edits.can_redo());
        assert!(edits.undo().expect("a step").root == one);
    }

    #[test]
    fn typing_one_comment_is_one_step() {
        let start = tree(&["e2e4"]);
        let mut edits = Edits::new(&start, "e2e4");
        for text in ["G", "Go", "Good"] {
            let mut root = start.clone();
            root.node_at_mut("e2e4").comments = Some(vec![text.into()]);
            edits.track(&root, "e2e4", Some("e2e4".into()));
        }
        assert!(edits.undo().expect("a step").root == start);
        assert!(!edits.can_undo());
    }

    #[test]
    fn a_comment_typed_again_later_is_a_step_of_its_own() {
        let start = tree(&["e2e4"]);
        let mut edits = Edits::new(&start, "e2e4");
        let mut first = start.clone();
        first.node_at_mut("e2e4").comments = Some(vec!["Good".into()]);
        edits.track(&first, "e2e4", Some("e2e4".into()));
        edits.track(&first, "", None);
        let mut second = first.clone();
        second.node_at_mut("e2e4").comments = Some(vec!["Good move".into()]);
        edits.track(&second, "e2e4", Some("e2e4".into()));
        assert!(edits.undo().expect("a step").root == first);
        assert!(edits.undo().expect("a step").root == start);
    }

    struct WholeCopies {
        undo: Vec<(TreeNode, String)>,
        redo: Vec<(TreeNode, String)>,
        current: (TreeNode, String),
        typing: Option<String>,
    }

    impl WholeCopies {
        fn track(&mut self, root: &TreeNode, path: &str, typing: Option<String>) {
            if *root == self.current.0 {
                self.current.1 = path.to_string();
                if typing.is_none() {
                    self.typing = None;
                }
                return;
            }
            if typing.is_none() || typing != self.typing {
                self.undo.push(self.current.clone());
                if self.undo.len() > UNDO_STEPS_KEPT {
                    self.undo.remove(0);
                }
            }
            self.redo.clear();
            self.current = (root.clone(), path.to_string());
            self.typing = typing;
        }

        fn undo(&mut self) -> Option<(TreeNode, String)> {
            let previous = self.undo.pop()?;
            let left = std::mem::replace(&mut self.current, previous);
            self.redo.push(left);
            self.typing = None;
            Some(self.current.clone())
        }

        fn redo(&mut self) -> Option<(TreeNode, String)> {
            let next = self.redo.pop()?;
            let left = std::mem::replace(&mut self.current, next);
            self.undo.push(left);
            self.typing = None;
            Some(self.current.clone())
        }
    }

    struct Board {
        root: TreeNode,
        path: String,
        edits: Edits,
        model: WholeCopies,
    }

    impl Board {
        fn new() -> Board {
            let root = tree(&[]);
            Board {
                edits: Edits::new(&root, ""),
                model: WholeCopies {
                    undo: Vec::new(),
                    redo: Vec::new(),
                    current: (root.clone(), String::new()),
                    typing: None,
                },
                root,
                path: String::new(),
            }
        }

        fn track(&mut self, typing: Option<String>) {
            self.edits.track(&self.root, &self.path, typing.clone());
            self.model.track(&self.root, &self.path, typing);
            assert!(self.edits.root == self.root);
            assert_eq!(self.edits.undo.len(), self.model.undo.len());
            assert_eq!(self.edits.redo.len(), self.model.redo.len());
        }

        fn undo(&mut self) -> bool {
            let (step, expected) = (self.edits.undo(), self.model.undo());
            self.restore(step, expected)
        }

        fn redo(&mut self) -> bool {
            let (step, expected) = (self.edits.redo(), self.model.redo());
            self.restore(step, expected)
        }

        fn restore(
            &mut self,
            step: Option<Snapshot>,
            expected: Option<(TreeNode, String)>,
        ) -> bool {
            let Some((root, path)) = expected else {
                assert!(step.is_none());
                return false;
            };
            let step = step.expect("the step the whole copies kept");
            assert!(step.root == root);
            assert_eq!(step.path, path);
            self.path = root.existing_path(&path);
            self.root = root;
            self.track(None);
            true
        }

        fn undo_all_then_redo_all(&mut self) {
            while self.undo() {}
            while self.redo() {}
        }

        fn edit(&mut self, rng: &mut Rng) {
            let mut typing = None;
            let path = any_path(&self.root, rng);
            match rng.below(12) {
                0..=3 => {
                    for _ in 0..=rng.below(4) {
                        play_any(&mut self.root, &mut self.path, rng);
                    }
                }
                4 => self.path = self.root.delete_at(&path),
                5 => self.root.promote(&path),
                6 => self.root.promote_one_level(&path),
                7 => {
                    let at = if rng.chance(70) { &self.path } else { &path };
                    let text = (!rng.chance(20)).then(|| vec![format!("{}", rng.below(5))]);
                    self.root.node_at_mut(at).comments = text;
                    typing = Some(at.clone());
                }
                8 => {
                    let node = self.root.node_at_mut(&path);
                    node.nags = (!rng.chance(30)).then(|| vec![rng.below(6) as u32]);
                    node.starting_comments = rng.chance(50).then(|| vec!["before".into()]);
                }
                9 => self.root.set_header("White", &rng.below(3).to_string()),
                10 => {
                    typing = Some("many places in one step".into());
                    for _ in 0..3 {
                        let mut from = any_path(&self.root, rng);
                        self.root.node_at_mut(&from).comments = Some(vec!["deep".into()]);
                        play_any(&mut self.root, &mut from, rng);
                    }
                }
                _ if rng.chance(30) => {
                    let fen = "4k3/8/8/8/8/8/PPPPPPPP/4K3 w - - 0 1";
                    self.root = TreeNode::new(rng.chance(50).then_some(fen));
                    self.path.clear();
                    let mut path = String::new();
                    for _ in 0..rng.below(20) {
                        play_any(&mut self.root, &mut path, rng);
                    }
                }
                _ => self.path = path,
            }
            self.path = self.root.existing_path(&self.path);
            self.track(typing);
        }
    }

    fn any_path(root: &TreeNode, rng: &mut Rng) -> String {
        let mut moves = Vec::new();
        let mut node = root;
        while let Some(next) = rng.pick(&node.children) {
            if rng.chance(15) {
                break;
            }
            moves.push(next.uci.as_str());
            node = next;
        }
        moves.join(" ")
    }

    fn play_any(root: &mut TreeNode, path: &mut String, rng: &mut Rng) {
        use shakmaty::Position as _;
        let position = crate::position::position_of(root.variant(), &root.node_at(path).fen)
            .expect("a position of the tree");
        if let Some(played) = rng.pick(&position.legal_moves()) {
            let uci = kchess_domain::rules::make_uci(played);
            *path = root.add_move(path, &uci).expect("a legal move");
        }
    }

    #[test]
    fn every_kind_of_edit_is_undone_and_redone_as_whole_copies_would() {
        random::check(20, |rng| {
            let mut board = Board::new();
            for _ in 0..250 {
                board.edit(rng);
                if rng.chance(8) {
                    for _ in 0..rng.below(12) {
                        board.undo();
                    }
                    for _ in 0..rng.below(8) {
                        board.redo();
                    }
                }
            }
            board.undo_all_then_redo_all();
            for _ in 0..rng.below(100) {
                board.undo();
            }
            board.edit(rng);
            board.undo_all_then_redo_all();
        });
    }

    fn moves_in(root: &TreeNode) -> usize {
        1 + root.children.iter().map(moves_in).sum::<usize>()
    }

    fn moves_kept(edits: &Edits) -> usize {
        let kept = |change: &Change| match &change.into {
            Replacement::Fields(_) => 1,
            Replacement::Children(children) => children
                .iter()
                .map(|child| match child {
                    Child::Kept(_) => 0,
                    Child::New(child) => moves_in(child),
                })
                .sum(),
        };
        let steps = edits.undo.iter().chain(&edits.redo);
        steps.flat_map(|step| &step.changes).map(kept).sum()
    }

    #[test]
    fn a_step_keeps_only_the_moves_it_changed() {
        let mut rng = Rng::new(1);
        let mut root = tree(&[]);
        while moves_in(&root) < 1000 {
            let mut path = any_path(&root, &mut rng);
            play_any(&mut root, &mut path, &mut rng);
        }
        let mut edits = Edits::new(&root, "");
        for step in 0..UNDO_STEPS_KEPT {
            let mut path = any_path(&root, &mut rng);
            if step % 2 == 0 {
                root.promote(&path);
            } else {
                play_any(&mut root, &mut path, &mut rng);
            }
            root.node_at_mut(&path).comments = Some(vec![step.to_string()]);
            edits.track(&root, &path, None);
        }
        assert_eq!(edits.undo.len(), UNDO_STEPS_KEPT);
        assert!(moves_kept(&edits) <= 2 * UNDO_STEPS_KEPT);
        while edits.undo().is_some() {}
        assert!(moves_kept(&edits) <= 2 * UNDO_STEPS_KEPT);
    }
}
