use std::collections::VecDeque;

use crate::game::tree::TreeNode;

const UNDO_STEPS_KEPT: usize = 200;

#[derive(Clone)]
pub(super) struct Snapshot {
    pub root: TreeNode,
    pub path: String,
}

pub(super) struct Edits {
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    current: Snapshot,
    typing: Option<String>,
}

impl Edits {
    pub(crate) fn new(root: &TreeNode, path: &str) -> Edits {
        Edits {
            undo: VecDeque::new(),
            redo: Vec::new(),
            current: Snapshot {
                root: root.clone(),
                path: path.to_string(),
            },
            typing: None,
        }
    }

    pub(crate) fn reset(&mut self, root: &TreeNode, path: &str) {
        *self = Edits::new(root, path);
    }

    pub(crate) fn track(&mut self, root: &TreeNode, path: &str, typing: Option<String>) {
        if *root == self.current.root {
            self.current.path = path.to_string();
            if typing.is_none() {
                self.typing = None;
            }
            return;
        }
        let joined = typing.is_some() && typing == self.typing;
        if !joined {
            self.undo.push_back(self.current.clone());
            if self.undo.len() > UNDO_STEPS_KEPT {
                self.undo.pop_front();
            }
        }
        self.redo.clear();
        self.current = Snapshot {
            root: root.clone(),
            path: path.to_string(),
        };
        self.typing = typing;
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub(crate) fn undo(&mut self) -> Option<Snapshot> {
        let previous = self.undo.pop_back()?;
        self.redo
            .push(std::mem::replace(&mut self.current, previous.clone()));
        self.typing = None;
        Some(previous)
    }

    pub(crate) fn redo(&mut self) -> Option<Snapshot> {
        let next = self.redo.pop()?;
        self.undo
            .push_back(std::mem::replace(&mut self.current, next.clone()));
        self.typing = None;
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
