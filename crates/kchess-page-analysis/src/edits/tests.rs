use super::*;
use kchess_domain::trainer::analysis_tree::{Score, Shape, with_comment_shapes, with_comment_text};
use kchess_domain::trainer::deep::{Candidate, DeepSearch, Reach};
use kchess_domain::trainer::questions::{Question, with_question};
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

pub(crate) struct WholeCopies {
    pub undo: Vec<(TreeNode, String)>,
    pub redo: Vec<(TreeNode, String)>,
    pub current: (TreeNode, String),
    typing: Option<String>,
}

impl WholeCopies {
    pub(crate) fn new(root: &TreeNode, path: &str) -> WholeCopies {
        WholeCopies {
            undo: Vec::new(),
            redo: Vec::new(),
            current: (root.clone(), path.to_string()),
            typing: None,
        }
    }

    pub(crate) fn track(&mut self, root: &TreeNode, path: &str, typing: Option<String>) {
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

    pub(crate) fn undo(&mut self) -> Option<(TreeNode, String)> {
        let previous = self.undo.pop()?;
        let left = std::mem::replace(&mut self.current, previous);
        self.redo.push(left);
        self.typing = None;
        Some(self.current.clone())
    }

    pub(crate) fn redo(&mut self) -> Option<(TreeNode, String)> {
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
        Board::of(tree(&[]))
    }

    fn of(root: TreeNode) -> Board {
        Board {
            edits: Edits::new(&root, ""),
            model: WholeCopies::new(&root, ""),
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

    fn restore(&mut self, step: Option<Snapshot>, expected: Option<(TreeNode, String)>) -> bool {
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
        let path = any_path(&self.root, rng);
        let mut typing = None;
        match rng.below(17) {
            0..=2 => {
                for _ in 0..=rng.below(4) {
                    play_any(&mut self.root, &mut self.path, rng);
                }
            }
            3 => self.path = self.root.delete_at(&path),
            4 => self.root.promote(&path),
            5 => self.root.promote_one_level(&path),
            6 => return self.type_a_comment(rng),
            7 => return self.search_deeply(rng),
            8 => {
                let node = self.root.node_at_mut(&path);
                node.nags = (!rng.chance(30)).then(|| vec![rng.below(6) as u32, 13]);
                node.starting_comments = rng.chance(50).then(|| vec!["before".into()]);
            }
            9 => {
                let header = ["White", "Black", "Result"][rng.below(3)];
                self.root.set_header(header, &rng.below(3).to_string());
            }
            10 => {
                let shapes = [("e2", "e4"), ("d5", "d5"), ("g1", "f3")].map(|(from, to)| Shape {
                    from: from.into(),
                    to: to.into(),
                    brush: 'G',
                });
                let written = self.comment_at(&path);
                let next = with_comment_shapes(&written, &shapes[..rng.below(4)]);
                self.root.node_at_mut(&path).comments = (!next.is_empty()).then(|| vec![next]);
            }
            11 => {
                let question = Question {
                    text: "What now?".into(),
                    hints: vec!["Look at \"f7\", twice".into()],
                    answers: Vec::new(),
                };
                let asked = rng.chance(70).then_some(&question);
                let next = with_question(&self.comment_at(&path), asked);
                self.root.node_at_mut(&path).comments = (!next.is_empty()).then(|| vec![next]);
            }
            12 if rng.chance(40) => {
                self.root = any_document(rng);
                self.path.clear();
            }
            13 if rng.chance(60) => {
                self.root.node_at_mut(&path).nags = Some(vec![rng.below(6) as u32]);
                if rng.chance(50) {
                    self.undo();
                    return;
                }
            }
            14 => {
                self.path = path.clone();
                typing = Some(path);
            }
            15 => {
                self.path = self.root.line_end("");
            }
            _ => self.path = path,
        }
        self.path = self.root.existing_path(&self.path);
        self.track(typing);
    }

    fn comment_at(&self, path: &str) -> String {
        let comments = self.root.node_at(path).comments.clone();
        comments.unwrap_or_default().join("\n\n")
    }

    fn type_a_comment(&mut self, rng: &mut Rng) {
        if rng.chance(40) {
            self.path = any_path(&self.root, rng);
        }
        let before = self.root.node_at(&self.path).comments.clone();
        let written = self.comment_at(&self.path);
        let mut text = String::new();
        for _ in 0..rng.below(8) {
            text.push_str(["é", "x", " ", "♞", "\n", "]", "{"][rng.below(7)]);
            let next = with_comment_text(&written, &text);
            self.root.node_at_mut(&self.path).comments = (!next.is_empty()).then(|| vec![next]);
            self.track(Some(self.path.clone()));
        }
        if rng.chance(30) {
            self.root.node_at_mut(&self.path).comments = before;
            self.track(Some(self.path.clone()));
        }
    }

    fn search_deeply(&mut self, rng: &mut Rng) {
        let one_step = Some("deep-analysis".to_string());
        let reach = Reach { width: 3, plies: 3 };
        let mut search = DeepSearch::new(&self.path, reach);
        for _ in 0..rng.below(8) {
            let Some(step) = search.next().cloned() else {
                break;
            };
            let found: Vec<Candidate> = legal_moves(&self.root, &step.path)
                .into_iter()
                .take(3)
                .map(|uci| Candidate {
                    uci,
                    score: Score {
                        cp: Some(rng.below(30) as f64),
                        mate: None,
                    },
                    depth: 12.,
                })
                .collect();
            search.answered(&mut self.root, &found);
            self.track(one_step.clone());
            if rng.chance(20) {
                self.path = any_path(&self.root, rng);
                self.track(None);
            }
        }
        search.finish(&mut self.root);
        self.track(one_step);
    }
}

fn any_document(rng: &mut Rng) -> TreeNode {
    let written = [
        "[White \"Ann\"]\n\n1. e4 e5 (1... c5 {Sharp} 2. Nf3 (2. Nc3 d6) 2... d6) 2. Nf3 $1 Nc6 *",
        "1. d4 {[%cal Gd2d4] Centre} d5 (1... Nf6 2. c4 (2. Nf3)) (1... f5) 2. c4 *",
        "[Variant \"Crazyhouse\"]\n\n1. e4 d5 2. exd5 Qxd5 *",
        "[Variant \"Atomic\"]\n\n1. Nf3 f6 2. Nd4 *",
        "[FEN \"4k3/8/8/8/8/8/PPPPPPPP/4K3 w - - 0 1\"]\n[SetUp \"1\"]\n\n1. e4 *",
        "*",
    ];
    TreeNode::from_pgn(written[rng.below(written.len())]).expect("a game")
}

fn legal_moves(root: &TreeNode, path: &str) -> Vec<String> {
    use shakmaty::Position as _;
    crate::position::position_of(root.variant(), &root.node_at(path).fen)
        .expect("a position of the tree")
        .legal_moves()
        .iter()
        .map(kchess_domain::rules::make_uci)
        .collect()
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
    if let Some(uci) = rng.pick(&legal_moves(root, path)) {
        *path = root.add_move(path, uci).expect("a legal move");
    }
}

fn edited_undone_and_redone(mut board: Board, edits: usize, rng: &mut Rng) {
    for _ in 0..edits {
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
}

#[test]
fn every_kind_of_edit_is_undone_and_redone_as_whole_copies_would() {
    random::check(40, |rng| {
        edited_undone_and_redone(Board::new(), 250, rng);
    });
}

#[test]
fn an_edit_far_down_a_long_line_is_undone_and_redone() {
    random::check(2, |rng| {
        let shuffle = ["g1f3", "g8f6", "f3g1", "f6g8"];
        let line: Vec<&str> = shuffle.into_iter().cycle().take(300).collect();
        edited_undone_and_redone(Board::of(tree(&line)), 60, rng);
    });
}

fn there_and_back(from: &TreeNode, to: &TreeNode) {
    let mut root = from.clone();
    let back = apply(&mut root, changes_between(from, to));
    assert!(root == *to);
    let forward = apply(&mut root, back);
    assert!(root == *from);
    apply(&mut root, forward);
    assert!(root == *to);
}

#[test]
fn any_list_of_moves_becomes_any_other_and_back() {
    let mut orders: Vec<Vec<&str>> = vec![Vec::new()];
    let mut at = 0;
    while let Some(order) = orders.get(at).filter(|order| order.len() < 3).cloned() {
        for uci in ["a", "b", "c", "d"] {
            orders.push([order.as_slice(), &[uci]].concat());
        }
        at += 1;
    }
    assert_eq!(orders.len(), 85);
    let holder = |order: &[&str], note: &str| {
        let mut root = TreeNode::default();
        for (place, uci) in order.iter().enumerate() {
            let mut child = TreeNode::leaf(uci.to_string(), String::new(), String::new(), 1);
            child.comments = Some(vec![format!("{note} {place}")]);
            child.children = vec![TreeNode::leaf(note.into(), String::new(), String::new(), 2)];
            root.children.push(child);
        }
        root
    };
    for from in &orders {
        for to in &orders {
            there_and_back(&holder(from, "x"), &holder(to, "x"));
            there_and_back(&holder(from, "x"), &holder(to, "y"));
        }
    }
}

#[test]
fn every_field_of_a_move_is_undone() {
    let start = tree(&["e2e4", "e7e5"]);
    let changed: [fn(&mut TreeNode); 8] = [
        |node| node.uci.push('q'),
        |node| node.san.push('!'),
        |node| node.fen.push(' '),
        |node| node.ply += 1,
        |node| node.headers = Some(Default::default()),
        |node| node.comments = Some(Vec::new()),
        |node| node.starting_comments = Some(vec![String::new()]),
        |node| node.nags = Some(Vec::new()),
    ];
    for change in changed {
        for path in ["", "e2e4", "e2e4 e7e5"] {
            let mut root = start.clone();
            change(root.node_at_mut(path));
            assert!(!changes_between(&start, &root).is_empty());
            there_and_back(&start, &root);
        }
    }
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
