use crate::keyed::Keyed;
use crate::library::{Study, StudyChapter};
use crate::rules::INITIAL_FEN;
use crate::trainer::analysis_tree::child_path;
use crate::training::repetition::{self, Card};
use crate::tree::TreeNode;

pub fn merge(into: &mut TreeNode, mut from: TreeNode) {
    for comment in from.comments.take().unwrap_or_default() {
        let comments = into.comments.get_or_insert_with(Vec::new);
        if !comments.contains(&comment) {
            comments.push(comment);
        }
    }
    for child in std::mem::take(&mut from.children) {
        match into
            .children
            .iter_mut()
            .find(|entry| entry.uci == child.uci)
        {
            Some(same) => merge(same, child),
            None => into.children.push(child),
        }
    }
}

pub fn study_roots(chapters: &[StudyChapter]) -> Vec<TreeNode> {
    let mut roots: Vec<TreeNode> = Vec::new();
    for chapter in chapters {
        let Some(tree) = TreeNode::from_pgn(&chapter.pgn) else {
            continue;
        };
        match roots.iter_mut().find(|root| root.fen == tree.fen) {
            Some(same) => merge(same, tree),
            None => roots.push(tree),
        }
    }
    roots
}

pub fn leaves(root: &TreeNode) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![(root, String::new())];
    while let Some((node, path)) = stack.pop() {
        if node.children.is_empty() {
            if !path.is_empty() {
                found.push(path);
            }
            continue;
        }
        for child in node.children.iter().rev() {
            stack.push((child, child_path(&path, &child.uci)));
        }
    }
    found
}

pub fn line_id(root: &TreeNode, path: &str) -> String {
    repetition::line_id(&root.fen, root.fen == INITIAL_FEN, path)
}

pub(crate) fn due_in_study(study: &Study, table: &Keyed<Card>, now: f64) -> usize {
    let roots = study_roots(&study.chapters);
    let ids: Vec<String> = roots
        .iter()
        .flat_map(|root| leaves(root).into_iter().map(|path| line_id(root, &path)))
        .collect();
    repetition::summary(ids.iter().map(String::as_str), Some(table), now).due
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(pgn: &str) -> StudyChapter {
        StudyChapter {
            id: pgn.into(),
            name: pgn.into(),
            pgn: pgn.into(),
        }
    }

    #[test]
    fn chapters_from_one_start_are_one_tree() {
        let roots = study_roots(&[
            chapter("1. e4 e5 2. Nf3"),
            chapter("1. e4 c5"),
            chapter("1. d4"),
        ]);
        assert_eq!(roots.len(), 1);
        let root = &roots[0];
        assert_eq!(root.children.len(), 2);
        let e4 = root
            .children
            .iter()
            .find(|child| child.san == "e4")
            .unwrap();
        assert_eq!(e4.children.len(), 2);
    }
}
