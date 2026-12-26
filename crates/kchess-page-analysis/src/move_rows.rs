use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::ops::Range;

use super::*;

const PIECE_WEIGHT: usize = 120;
const COMMENT_LETTERS_PER_MOVE: usize = 32;
pub(super) const SMALL_TREE: usize = 200;

pub(super) fn is_small(root: &TreeNode, most: usize) -> bool {
    let (mut weight, mut waiting) = (0, vec![root]);
    while let Some(node) = waiting.pop() {
        weight += node.children.len() + letters(node) / COMMENT_LETTERS_PER_MOVE;
        if weight > most {
            return false;
        }
        waiting.extend(&node.children);
    }
    true
}

#[derive(Clone, Copy)]
pub(super) enum Step<'a> {
    Open,
    Close,
    Move {
        node: &'a TreeNode,
        depth: usize,
        ply: u32,
        numbered: bool,
    },
    Comment(&'a TreeNode),
}

impl Step<'_> {
    fn weight(self) -> usize {
        match self {
            Step::Open | Step::Close => 0,
            Step::Move { .. } => 1,
            Step::Comment(node) => letters(node) / COMMENT_LETTERS_PER_MOVE,
        }
    }

    fn write_into(self, content: &mut DefaultHasher) {
        std::mem::discriminant(&self).hash(content);
        match self {
            Step::Open | Step::Close => {}
            Step::Move {
                node,
                ply,
                numbered,
                ..
            } => (&node.san, &node.nags, ply, numbered).hash(content),
            Step::Comment(node) => node.comments.hash(content),
        }
    }
}

fn letters(node: &TreeNode) -> usize {
    node.comments.iter().flatten().map(String::len).sum()
}

fn steps<'a>(parent: &'a TreeNode, first: &'a TreeNode, take: &mut impl FnMut(Step<'a>)) {
    take(Step::Open);
    line_steps(parent, first, 0, take);
    take(Step::Close);
}

fn line_steps<'a>(
    parent: &'a TreeNode,
    first: &'a TreeNode,
    depth: usize,
    take: &mut impl FnMut(Step<'a>),
) {
    let (mut parent, mut depth, mut numbered) = (parent, depth, true);
    let mut node = Some(first);
    while let Some(current) = node {
        take(Step::Move {
            node: current,
            depth,
            ply: parent.ply,
            numbered,
        });
        if current.comments.is_some() {
            take(Step::Comment(current));
        }
        numbered = false;
        let is_main_node = parent
            .children
            .first()
            .is_some_and(|main| std::ptr::eq(main, current));
        if is_main_node && parent.children.len() > 1 {
            for alternative in &parent.children[1..] {
                take(Step::Open);
                line_steps(parent, alternative, depth, take);
                take(Step::Close);
            }
            numbered = true;
        }
        parent = current;
        depth += 1;
        node = current.children.first();
    }
}

#[derive(Clone)]
pub(super) struct PathTrail {
    path: String,
    ends: Vec<usize>,
}

impl PathTrail {
    pub(super) fn from(parent_path: &str) -> PathTrail {
        PathTrail {
            path: parent_path.to_string(),
            ends: vec![parent_path.len()],
        }
    }

    fn go_to(&mut self, depth: usize, uci: &str) {
        self.ends.truncate(depth + 1);
        self.path.truncate(self.ends.last().copied().unwrap_or(0));
        if !self.path.is_empty() {
            self.path.push(' ');
        }
        self.path.push_str(uci);
        self.ends.push(self.path.len());
    }
}

#[derive(Debug)]
pub(super) struct Cut {
    pub(super) alternative: usize,
    pub(super) steps: Range<usize>,
}

#[derive(Debug, Default)]
pub(super) struct Piece {
    pub(super) comment: bool,
    pub(super) cuts: Vec<Cut>,
    pub(super) first: bool,
    pub(super) last: bool,
    weight: usize,
    content: DefaultHasher,
}

struct Written {
    cut: Cut,
    weight: usize,
    content: u64,
}

fn cuts_of(parent: &TreeNode, alternative: usize, most: usize) -> Vec<Written> {
    let mut cuts = Vec::new();
    let mut content = DefaultHasher::new();
    let (mut at, mut from, mut weight, mut opened) = (0, 0, 0, true);
    steps(parent, &parent.children[alternative], &mut |step| {
        let may_break = matches!(step, Step::Open | Step::Move { .. }) && !opened;
        if may_break && weight >= most {
            let steps = from..at;
            cuts.push(Written {
                cut: Cut { alternative, steps },
                weight: std::mem::take(&mut weight),
                content: std::mem::take(&mut content).finish(),
            });
            from = at;
        }
        step.write_into(&mut content);
        weight += step.weight();
        opened = matches!(step, Step::Open);
        at += 1;
    });
    let steps = from..at;
    cuts.push(Written {
        cut: Cut { alternative, steps },
        weight,
        content: content.finish(),
    });
    cuts
}

fn pieces(parent: &TreeNode, current: &TreeNode, most: usize) -> Vec<Piece> {
    let comment = !TreeView::comment_of(current).is_empty();
    if !comment && parent.children.len() < 2 {
        return Vec::new();
    }
    let mut pieces = vec![Piece {
        comment,
        first: true,
        ..Piece::default()
    }];
    current.comments.hash(&mut pieces[0].content);
    for written in (1..parent.children.len()).flat_map(|at| cuts_of(parent, at, most)) {
        let joins = pieces
            .last()
            .is_some_and(|piece| piece.weight == 0 || piece.weight + written.weight <= most);
        if !joins {
            pieces.push(Piece::default());
        }
        if let Some(piece) = pieces.last_mut() {
            piece.cuts.push(written.cut);
            piece.weight += written.weight;
            written.content.hash(&mut piece.content);
        }
    }
    if let Some(piece) = pieces.last_mut() {
        piece.last = true;
    }
    pieces
}

pub(super) enum Row {
    Moves {
        moves: Range<usize>,
        gap_after: bool,
        stripe: usize,
    },
    Interruption {
        at: usize,
        piece: Piece,
        nth: usize,
    },
}

struct MainMove<'a> {
    parent: &'a TreeNode,
    node: &'a TreeNode,
    end: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Blocks {
    Whole,
    InPieces,
}

pub(super) struct Rows<'a> {
    line: String,
    moves: Vec<MainMove<'a>>,
    rows: Vec<Row>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Of {
    Move,
    Comment,
}

impl<'a> Rows<'a> {
    pub(super) fn of(root: &'a TreeNode, blocks: Blocks) -> Rows<'a> {
        let most = match blocks {
            Blocks::Whole => usize::MAX,
            Blocks::InPieces => PIECE_WEIGHT,
        };
        let mut line = String::new();
        let (mut moves, mut rows): (Vec<MainMove>, Vec<Row>) = (Vec::new(), Vec::new());
        let mut stripe = 0;
        let (mut parent, mut node) = (root, root.children.first());
        while let Some(current) = node {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(&current.uci);
            let at = moves.len();
            moves.push(MainMove {
                parent,
                node: current,
                end: line.len(),
            });
            let black = parent.ply % 2 == 1;
            match rows.last_mut() {
                Some(Row::Moves { moves, .. }) if black => moves.end = at + 1,
                _ => {
                    rows.push(Row::Moves {
                        moves: at..at + 1,
                        gap_after: false,
                        stripe,
                    });
                    stripe += 1;
                }
            }
            let interruptions = pieces(parent, current, most);
            if !interruptions.is_empty()
                && !black
                && let Some(Row::Moves { gap_after, .. }) = rows.last_mut()
            {
                *gap_after = true;
            }
            rows.extend(
                interruptions
                    .into_iter()
                    .enumerate()
                    .map(|(nth, piece)| Row::Interruption { at, piece, nth }),
            );
            parent = current;
            node = current.children.first();
        }
        Rows { line, moves, rows }
    }

    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(super) fn row(&self, row: usize) -> Option<&Row> {
        self.rows.get(row)
    }

    pub(super) fn path(&self, at: usize) -> &str {
        self.moves
            .get(at)
            .and_then(|known| self.line.get(..known.end))
            .unwrap_or_default()
    }

    pub(super) fn parent_path(&self, at: usize) -> &str {
        at.checked_sub(1).map_or("", |before| self.path(before))
    }

    pub(super) fn parent(&self, at: usize) -> Option<&'a TreeNode> {
        self.moves.get(at).map(|known| known.parent)
    }

    pub(super) fn node(&self, at: usize) -> Option<&'a TreeNode> {
        self.moves.get(at).map(|known| known.node)
    }

    pub(super) fn steps_in(&self, at: usize, cut: &Cut, mut take: impl FnMut(Step<'a>, &str)) {
        let Some(known) = self.moves.get(at) else {
            return;
        };
        let mut trail = PathTrail::from(self.parent_path(at));
        let mut left: Vec<PathTrail> = Vec::new();
        let mut nth = 0;
        steps(
            known.parent,
            &known.parent.children[cut.alternative],
            &mut |step| {
                match step {
                    Step::Open => left.push(trail.clone()),
                    Step::Close => {
                        if let Some(before) = left.pop() {
                            trail = before;
                        }
                    }
                    Step::Move { node, depth, .. } => trail.go_to(depth, &node.uci),
                    Step::Comment(_) => {}
                }
                if cut.steps.contains(&nth) {
                    take(step, &trail.path);
                }
                nth += 1;
            },
        );
    }

    pub(super) fn row_of(&self, path: &str, of: Of) -> Option<usize> {
        let shared = self
            .moves
            .iter()
            .take_while(|known| {
                path.get(..known.end) == self.line.get(..known.end)
                    && matches!(path.as_bytes().get(known.end), None | Some(b' '))
            })
            .count();
        let on_the_line = shared > 0 && self.path(shared - 1) == path;
        if on_the_line {
            let at = shared - 1;
            return self.rows.iter().position(|row| match row {
                Row::Moves { moves, .. } => of == Of::Move && moves.contains(&at),
                Row::Interruption { at: beside, .. } => of == Of::Comment && *beside == at,
            });
        }
        let parent = self.moves.get(shared)?.parent;
        let below = path.get(self.parent_path(shared).len()..)?;
        let first = below.split_whitespace().next()?;
        let alternative = parent
            .children
            .iter()
            .position(|child| child.uci == first)?;
        let whole = Cut {
            alternative,
            steps: 0..usize::MAX,
        };
        let (mut nth, mut found) = (0, None);
        self.steps_in(shared, &whole, |step, here| {
            if here == path && matches!(step, Step::Move { .. }) {
                found = found.or(Some(nth));
            }
            nth += 1;
        });
        let found = found?;
        self.rows.iter().position(|row| {
            matches!(row, Row::Interruption { at, piece, .. } if *at == shared
            && piece.cuts.iter().any(|cut| {
                cut.alternative == alternative && cut.steps.contains(&found)
            }))
        })
    }

    #[cfg(test)]
    pub(super) fn goes_on_from_the_row_before(&self, row: usize) -> bool {
        matches!(self.rows.get(row), Some(Row::Interruption { piece, .. })
            if piece.cuts.iter().any(|cut| cut.steps.start > 0))
    }

    pub(super) fn block(&self, row: usize, current: Option<(usize, &str)>) -> Option<Block> {
        let Row::Interruption { at, piece, nth } = self.rows.get(row)? else {
            return None;
        };
        let mut content = piece.content.clone();
        let current = current.filter(|(at, _)| *at == row);
        (piece.first, piece.last, current).hash(&mut content);
        Some(Block {
            at: *at,
            nth: *nth,
            content: content.finish(),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Block {
    at: usize,
    nth: usize,
    content: u64,
}
