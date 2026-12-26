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
        debug_assert!(self.root == *root, "the change made is the change found");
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
pub(crate) mod tests;
