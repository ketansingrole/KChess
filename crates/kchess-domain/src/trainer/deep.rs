use std::collections::{HashMap, VecDeque};

use super::analysis_tree::{
    Score, comment_parts, format_eval, line_end, to_fixed, winning_chances, with_comment_text,
};
use crate::js;
use crate::tree::TreeNode;

const NOT_WORTH_FOLLOWING: f64 = 0.15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reach {
    pub width: usize,
    pub plies: usize,
}

impl Reach {
    pub fn moves_at(self, ply: usize) -> usize {
        self.width.saturating_sub(ply).max(1)
    }

    pub fn most_positions(self) -> usize {
        let mut at_ply = 1;
        let mut total = 0;
        for ply in 0..self.plies {
            total += at_ply;
            at_ply *= self.moves_at(ply);
        }
        total
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub path: String,
    pub ply: usize,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub uci: String,
    pub score: Score,
    pub depth: f64,
}

pub struct DeepSearch {
    reach: Reach,
    waiting: VecDeque<Step>,
    scored: HashMap<String, (Score, f64)>,
    searched: usize,
    added: usize,
}

impl DeepSearch {
    pub fn new(path: &str, reach: Reach) -> DeepSearch {
        DeepSearch {
            reach,
            waiting: VecDeque::from([Step {
                path: path.to_string(),
                ply: 0,
            }]),
            scored: HashMap::new(),
            searched: 0,
            added: 0,
        }
    }

    pub fn next(&self) -> Option<&Step> {
        self.waiting.front()
    }

    pub fn searched(&self) -> usize {
        self.searched
    }

    pub fn added(&self) -> usize {
        self.added
    }

    pub fn left(&self) -> usize {
        let from = |step: &Step| {
            let mut at_ply = 1;
            let mut total = 0;
            for ply in step.ply..self.reach.plies {
                total += at_ply;
                at_ply *= self.reach.moves_at(ply);
            }
            total
        };
        self.waiting.iter().map(from).sum()
    }

    pub fn lines(&self) -> usize {
        self.next().map_or(1, |step| self.reach.moves_at(step.ply))
    }

    pub fn answered(&mut self, root: &mut TreeNode, candidates: &[Candidate]) {
        let Some(step) = self.waiting.pop_front() else {
            return;
        };
        self.searched += 1;
        if root.existing_path(&step.path) != step.path {
            return;
        }
        let white = crate::rules::fen_turn(&root.node_at(&step.path).fen).is_white();
        let chances = |score: Score| {
            let chances = winning_chances(Some(score));
            if white { chances } else { -chances }
        };
        let Some(best) = candidates.first().map(|best| chances(best.score)) else {
            return;
        };
        let worth = candidates
            .iter()
            .take(self.reach.moves_at(step.ply))
            .filter(|candidate| best - chances(candidate.score) <= NOT_WORTH_FOLLOWING);
        for candidate in worth {
            let known = root
                .node_at(&step.path)
                .children
                .iter()
                .any(|child| child.uci == candidate.uci);
            let Some(path) = root.add_move(&step.path, &candidate.uci) else {
                continue;
            };
            self.added += usize::from(!known);
            if let Some(score) = once_played(candidate.score, white) {
                let node = root.node_at_mut(&path);
                let written = node.comments.take().unwrap_or_default().join(" ");
                node.comments = Some(vec![with_eval(&written, score, candidate.depth)]);
                self.scored.insert(path.clone(), (score, candidate.depth));
            }
            if step.ply + 1 < self.reach.plies {
                self.waiting.push_back(Step {
                    path,
                    ply: step.ply + 1,
                });
            }
        }
    }

    pub fn finish(&mut self, root: &mut TreeNode) {
        self.waiting.clear();
        for (path, (score, depth)) in self.scored.drain() {
            if root.existing_path(&path) != path {
                continue;
            }
            let node = root.node_at_mut(&path);
            let written = node.comments.clone().unwrap_or_default().join(" ");
            let said = super::analysis_tree::comment_text(&written);
            if node.children.is_empty() && said.is_empty() {
                let eval = format_eval(Some(score));
                let verdict = match score.mate {
                    Some(_) => eval,
                    None => format!("{eval}/{}", js::number_to_string(depth)),
                };
                node.comments = Some(vec![with_comment_text(&written, &verdict)]);
            }
        }
    }
}

fn once_played(score: Score, by_white: bool) -> Option<Score> {
    let Some(mate) = score.mate else {
        return Some(score);
    };
    let left = match (mate > 0., by_white) {
        (true, true) => mate - 1.,
        (false, false) => mate + 1.,
        _ => mate,
    };
    (left != 0.).then_some(Score {
        mate: Some(left),
        ..score
    })
}

fn with_eval(comment: &str, score: Score, depth: f64) -> String {
    let (text, commands) = comment_parts(comment);
    let eval = match score.mate {
        Some(mate) => format!("#{}", js::number_to_string(mate)),
        None => {
            let pawns = score.cp.unwrap_or(0.) / 100.;
            let sign = if pawns < 0. { "-" } else { "" };
            let depth = js::number_to_string(depth);
            format!("{sign}{},{depth}", to_fixed(pawns.abs(), 2))
        }
    };
    std::iter::once(text.trim_matches(js::is_space).to_string())
        .chain(
            commands
                .into_iter()
                .filter(|command| !command.starts_with("[%eval"))
                .map(ToString::to_string),
        )
        .chain([format!("[%eval {eval}]")])
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn path_after(path: &str, uci: &str) -> String {
    line_end(path, &[uci.to_string()])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(uci: &str, cp: f64) -> Candidate {
        Candidate {
            uci: uci.into(),
            score: Score {
                cp: Some(cp),
                mate: None,
            },
            depth: 24.,
        }
    }

    const REACH: Reach = Reach { width: 2, plies: 2 };

    #[test]
    fn the_most_positions_counts_every_move_followed() {
        assert_eq!(REACH.most_positions(), 1 + 2);
        let wide = Reach { width: 3, plies: 6 };
        assert_eq!(wide.most_positions(), 1 + 3 + 6 + 6 + 6 + 6);
        assert_eq!(
            DeepSearch::new("", wide).left(),
            wide.most_positions(),
            "all of it is left at the start"
        );
    }

    #[test]
    fn good_moves_are_followed_and_bad_ones_left_out() {
        let mut root = TreeNode::new(None);
        let mut deep = DeepSearch::new("", REACH);
        assert_eq!(deep.lines(), 2);
        deep.answered(
            &mut root,
            &[
                candidate("e2e4", 30.),
                candidate("d2d4", 25.),
                candidate("c2c4", 20.),
            ],
        );
        assert_eq!(deep.next().map(|step| step.path.as_str()), Some("e2e4"));
        assert_eq!(deep.lines(), 1);
        deep.answered(&mut root, &[candidate("e7e5", 28.)]);
        assert_eq!(deep.next().map(|step| step.path.as_str()), Some("d2d4"));
        deep.answered(&mut root, &[candidate("d7d5", 22.)]);
        assert_eq!(deep.next(), None);
        assert_eq!((deep.searched(), deep.added(), deep.left()), (3, 4, 0));
        deep.finish(&mut root);
        assert_eq!(
            root.to_pgn().split("\n\n").nth(1).map(str::trim),
            Some(
                "1. e4 { [%eval 0.30,24] } ( 1. d4 { [%eval 0.25,24] } \
                 d5 { +0.2/24 [%eval 0.22,24] } ) 1... e5 { +0.3/24 [%eval 0.28,24] } *"
            )
        );
    }

    #[test]
    fn a_much_worse_move_is_not_followed_for_either_side() {
        for (path, best, worse) in [
            ("", ("e2e4", 30.), ("g2g4", -120.)),
            ("e2e4", ("e7e5", 30.), ("g7g5", 180.)),
        ] {
            let mut root = TreeNode::from_pgn("1. e4 *").expect("a game");
            let mut deep = DeepSearch::new(path, REACH);
            deep.answered(
                &mut root,
                &[candidate(best.0, best.1), candidate(worse.0, worse.1)],
            );
            assert_eq!(deep.left(), 1, "{worse:?}");
        }
    }

    #[test]
    fn a_mate_is_counted_from_the_position_after_the_move() {
        let mate = |uci: &str, moves: f64| Candidate {
            uci: uci.into(),
            score: Score {
                cp: None,
                mate: Some(moves),
            },
            depth: 245.,
        };
        let opera =
            "[SetUp \"1\"]\n[FEN \"4kb1r/p2n1ppp/4q3/4p1B1/4P3/1Q6/PPP2PPP/2KR4 w k - 0 16\"]\n\n*";
        for (plies, line) in [
            (3, "16. Qb8+ { [%eval #1] } Nxb8 { [%eval #1] } 17. Rd8# *"),
            (2, "16. Qb8+ { [%eval #1] } Nxb8 { #1 [%eval #1] } *"),
        ] {
            let mut root = TreeNode::from_pgn(opera).expect("a position");
            let mut deep = DeepSearch::new("", Reach { width: 1, plies });
            for found in [mate("b3b8", 2.), mate("d7b8", 1.), mate("d1d8", 1.)] {
                deep.answered(&mut root, &[found]);
            }
            deep.finish(&mut root);
            assert_eq!(
                root.to_pgn().split("\n\n").nth(1).map(str::trim),
                Some(line)
            );
        }
        assert_eq!(
            once_played(mate("", -3.).score, false).and_then(|score| score.mate),
            Some(-2.)
        );
        assert_eq!(
            once_played(mate("", -3.).score, true).and_then(|score| score.mate),
            Some(-3.)
        );
    }

    #[test]
    fn your_own_moves_and_comments_stay() {
        let mut root = TreeNode::from_pgn("1. e4 { My move } *").expect("a game");
        let mut deep = DeepSearch::new("", Reach { width: 1, plies: 1 });
        deep.answered(&mut root, &[candidate("e2e4", -8.)]);
        deep.finish(&mut root);
        assert_eq!(deep.added(), 0);
        assert_eq!(
            root.node_at("e2e4").comments.as_deref(),
            Some(&["My move [%eval -0.08,24]".to_string()][..])
        );
    }

    #[test]
    fn a_line_deleted_while_it_waited_is_passed_over() {
        let mut root = TreeNode::new(None);
        let mut deep = DeepSearch::new("", REACH);
        deep.answered(&mut root, &[candidate("e2e4", 30.)]);
        root.delete_at("e2e4");
        deep.answered(&mut root, &[candidate("e7e5", 30.)]);
        assert!(root.children.is_empty());
        assert_eq!(deep.next(), None);
    }
}
