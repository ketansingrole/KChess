use kchess_contracts::types::EngineLine;
use kchess_domain::trainer::analysis_tree::{self, Score};

pub use kchess_domain::tree::TreeNode;

pub trait TreePgn {
    fn pgn_text(&self) -> String;
}

impl TreePgn for TreeNode {
    fn pgn_text(&self) -> String {
        self.to_pgn()
    }
}

pub use analysis_tree::{comment_text, moves_of, path_of};

pub fn child_path(parent: &str, uci: &str) -> String {
    if parent.is_empty() {
        uci.to_string()
    } else {
        format!("{parent} {uci}")
    }
}

pub use kchess_domain::records::context::analysis_context;

fn score(line: &EngineLine) -> Score {
    Score {
        cp: line.cp,
        mate: line.mate,
    }
}

pub fn format_eval(line: Option<&EngineLine>) -> String {
    analysis_tree::format_eval(line.map(score))
}

pub(crate) fn winning_chances(line: Option<&EngineLine>) -> f32 {
    analysis_tree::winning_chances(line.map(score)) as f32
}

pub use kchess_domain::tree::pv_san;

pub fn move_number(ply: u32, always: bool) -> String {
    analysis_tree::move_number(f64::from(ply), always)
}

pub fn move_glyph(node: &TreeNode) -> Option<(String, String)> {
    let glyph = analysis_tree::move_glyph(node.nags.as_deref()?)?;
    Some((glyph.glyph.to_string(), kchess_ui::text::said(&glyph.label)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn knight_shuffle_pgn(plies: usize) -> String {
        let shuffle = ["Nf3", "Nf6", "Ng1", "Ng8"];
        let moves: Vec<String> = (0..plies)
            .map(|ply| {
                let number = format!("{}. ", ply / 2 + 1);
                let prefix = if ply % 2 == 0 { number.as_str() } else { "" };
                format!("{prefix}{}", shuffle[ply % 4])
            })
            .collect();
        format!("{} *", moves.join(" "))
    }

    #[test]
    fn the_deepest_tree_reads_on_a_small_stack() {
        let plies = std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(|| {
                let tree = TreeNode::from_pgn(&knight_shuffle_pgn(1024)).expect("a tree");
                let (mut node, mut plies) = (&tree, 0);
                while let Some(next) = node.children.first() {
                    node = next;
                    plies += 1;
                }
                drop(tree);
                plies
            })
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(plies, 1024);
        let (tree, mut plies) = (
            TreeNode::from_pgn(&knight_shuffle_pgn(200)).expect("a tree"),
            0,
        );
        let mut node = &tree;
        while let Some(next) = node.children.first() {
            node = next;
            plies += 1;
        }
        assert_eq!(plies, 200);
    }

    #[test]
    fn a_line_is_copied_without_its_side_lines() {
        let tree = TreeNode::from_pgn(
            "[Event \"Club\"]\n[White \"A\"]\n\n1. e4 {Best by test} e5 (1... c5 2. Nf3) 2. Nf3 $1 Nc6 3. Bb5 1-0",
        )
        .unwrap();
        let line = tree.line_to("e2e4 e7e5 g1f3").pgn_text();
        assert!(
            line.contains("1. e4 { Best by test } e5 2. Nf3 $1 *"),
            "{line}"
        );
        assert!(
            !line.contains("c5") && !line.contains("Nc6") && !line.contains("Club"),
            "{line}"
        );
    }

    #[test]
    fn a_line_from_a_set_up_position_names_its_start() {
        let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
        let mut tree = TreeNode::new(Some(fen));
        let path = tree.add_move("", "e2e4").unwrap();
        let line = tree.line_to(&path).pgn_text();
        assert!(line.contains(fen) && line.contains("1. e4"), "{line}");
    }

    #[test]
    fn pgn_round_trips_variations_and_comments() {
        let pgn = "[Event \"Test\"]\n\n1. e4 { best by test } e5 (1... c5 2. Nf3) 2. Nf3 *";
        let tree = TreeNode::from_pgn(pgn).unwrap();
        let again = TreeNode::from_pgn(&tree.pgn_text()).unwrap();
        assert_eq!(again, tree);
        assert_eq!(
            tree.node_at("e2e4").comments.as_deref(),
            Some(&["best by test".to_string()][..])
        );
        assert_eq!(tree.node_at("e2e4").children[1].san, "c5");
    }
}
