use std::ops::Range;

use super::*;

const PIECE_WEIGHT: usize = 120;
const COMMENT_LETTERS_PER_MOVE: usize = 32;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Cut {
    pub(super) alternative: usize,
    pub(super) steps: Range<usize>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Piece {
    pub(super) comment: bool,
    pub(super) cuts: Vec<Cut>,
    pub(super) first: bool,
    pub(super) last: bool,
    weight: usize,
}

fn cuts_of(parent: &TreeNode, alternative: usize) -> Vec<(Cut, usize)> {
    let mut cuts = Vec::new();
    let (mut at, mut from, mut weight, mut opened) = (0, 0, 0, true);
    steps(parent, &parent.children[alternative], &mut |step| {
        let may_break = matches!(step, Step::Open | Step::Move { .. }) && !opened;
        if may_break && weight >= PIECE_WEIGHT {
            let steps = from..at;
            cuts.push((Cut { alternative, steps }, std::mem::take(&mut weight)));
            from = at;
        }
        weight += step.weight();
        opened = matches!(step, Step::Open);
        at += 1;
    });
    let steps = from..at;
    cuts.push((Cut { alternative, steps }, weight));
    cuts
}

fn pieces(parent: &TreeNode, current: &TreeNode) -> Vec<Piece> {
    let comment = !TreeView::comment_of(current).is_empty();
    if !comment && parent.children.len() < 2 {
        return Vec::new();
    }
    let mut pieces = vec![Piece {
        comment,
        first: true,
        ..Piece::default()
    }];
    for (cut, weight) in (1..parent.children.len()).flat_map(|at| cuts_of(parent, at)) {
        match pieces.last_mut() {
            Some(piece) if piece.weight == 0 || piece.weight + weight <= PIECE_WEIGHT => {
                piece.cuts.push(cut);
                piece.weight += weight;
            }
            _ => pieces.push(Piece {
                cuts: vec![cut],
                weight,
                ..Piece::default()
            }),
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
    pub(super) fn of(root: &'a TreeNode) -> Rows<'a> {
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
            let interruptions = pieces(parent, current);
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
        let mut nth = 0;
        steps(
            known.parent,
            &known.parent.children[cut.alternative],
            &mut |step| {
                if let Step::Move { node, depth, .. } = step {
                    trail.go_to(depth, &node.uci);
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
        self.rows.iter().position(|row| {
            let Row::Interruption { at, piece, .. } = row else {
                return false;
            };
            *at == shared
                && piece.cuts.iter().any(|cut| {
                    let mut found = false;
                    self.steps_in(*at, cut, |step, here| {
                        found |= here == path && matches!(step, Step::Move { .. });
                    });
                    found
                })
        })
    }

    pub(super) fn key(&self, row: usize) -> Option<RowKey<'_>> {
        Some(match self.rows.get(row)? {
            Row::Moves { moves, .. } => RowKey {
                path: self.path(moves.start),
                piece: None,
            },
            Row::Interruption { at, nth, .. } => RowKey {
                path: self.path(*at),
                piece: Some(*nth),
            },
        })
    }

    pub(super) fn amount(&self, row: usize) -> Option<Amount> {
        let Row::Interruption { at, piece, .. } = self.rows.get(row)? else {
            return None;
        };
        let comment = self.node(*at).filter(|_| piece.comment);
        Some(Amount {
            moves: piece.weight,
            letters: comment.map_or(0, letters),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct RowKey<'a> {
    pub(super) path: &'a str,
    pub(super) piece: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Amount {
    pub(super) moves: usize,
    pub(super) letters: usize,
}
