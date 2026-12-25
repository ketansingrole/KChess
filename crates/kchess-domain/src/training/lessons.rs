use serde::{Deserialize, Serialize};
use shakmaty::{Board, Chess, Color, File, Move, Position, Role, Square, variant::VariantPosition};
use std::sync::OnceLock;

use crate::material;
use crate::refusal::Refusal;
use crate::rules;

const LESSONS_JSON: &str = include_str!("../../data/lessons.json");

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Course {
    pub id: String,
    pub group: String,
    pub title: String,
    pub subtitle: String,
    pub chapters: Vec<Chapter>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub id: String,
    pub title: String,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub fen: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<Shape>,
    pub task: Task,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Shape {
    pub orig: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dest: Option<String>,
    pub brush: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Task {
    Read,
    Line {
        moves: Vec<String>,
    },
    Mate {
        within: u32,
    },
    Visit {
        squares: Vec<String>,
        within: u32,
    },
    Play {
        goal: Goal,
        within: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        squares: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Goal {
    Mate,
    Win,
    Draw,
    Reach,
    Confine,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct Data {
    pub courses: Vec<Course>,
}

pub fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| crate::embedded::parse("lessons", LESSONS_JSON))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    Read,
    LineDone,
    Visited,
    Checkmate,
    Mated,
    Stalemate,
    Insufficient,
    Repetition,
    FiftyMoves,
    Promoted,
    BareKing,
    Reached,
    Confined,
    Held,
    OutOfMoves,
    MaterialLost,
    Lost,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub over: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub success: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    pub player: &'static str,
    pub turn: &'static str,
    pub fen: String,
    pub check: bool,
    pub played: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<String>,
    pub engine: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<String>,
}

fn chess(fen: &str) -> Result<Chess, Refusal> {
    match rules::standard_from_fen(fen) {
        Some(VariantPosition::Chess(pos)) => Ok(pos),
        _ => Err(Refusal::InvalidLessonPosition),
    }
}

fn legal(pos: &Chess, uci: &str) -> Option<Move> {
    let parsed = rules::parse_uci(uci)?;
    rules::legal_move(&VariantPosition::Chess(pos.clone()), parsed)
}

fn uci_of(m: &Move) -> String {
    rules::make_uci(m)
}

fn bare_king_against_major(pos: &Chess, color: Color) -> bool {
    let board = pos.board();
    let theirs = board.by_color(color);
    let ours = board.by_color(!color);
    theirs.count() == 1 && !(ours & (board.queens() | board.rooks())).is_empty()
}

fn fen_of(pos: &Chess) -> String {
    rules::make_fen(&VariantPosition::Chess(pos.clone()))
}

fn your_move_again(pos: Chess) -> Option<Chess> {
    pos.swap_turn().ok()
}

fn landing(m: &Move) -> Square {
    match *m {
        Move::Castle { king, rook } => {
            let file = if rook.file() > king.file() {
                File::G
            } else {
                File::C
            };
            Square::from_coords(file, king.rank())
        }
        _ => m.to(),
    }
}

pub(crate) fn mates_within(pos: &Chess, n: u32) -> bool {
    let Some(moves_after_this) = n.checked_sub(1) else {
        return false;
    };
    let mut quiet = Vec::new();
    for m in pos.legal_moves() {
        let mut next = pos.clone();
        next.play_unchecked(m);
        if next.is_check() {
            if next.is_checkmate()
                || (moves_after_this > 0 && defender_lost(&next, moves_after_this))
            {
                return true;
            }
        } else if moves_after_this > 0 {
            quiet.push(next);
        }
    }
    quiet
        .iter()
        .any(|next| !next.legal_moves().is_empty() && defender_lost(next, moves_after_this))
}

fn defender_lost(pos: &Chess, n: u32) -> bool {
    let replies = pos.legal_moves();
    !replies.is_empty()
        && replies.iter().all(|m| {
            let mut next = pos.clone();
            next.play_unchecked(*m);
            mates_within(&next, n)
        })
}

fn mate_distance(pos: &Chess, limit: u32) -> Option<u32> {
    (1..=limit).find(|&n| mates_within(pos, n))
}

fn successors(pos: &Chess) -> Vec<(String, Chess)> {
    let mut out: Vec<(String, Chess)> = pos
        .legal_moves()
        .into_iter()
        .map(|m| {
            let mut next = pos.clone();
            next.play_unchecked(m);
            (uci_of(&m), next)
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn best_defence(pos: &Chess, limit: u32) -> Option<String> {
    let mut best: Option<(u32, String)> = None;
    for (uci, next) in successors(pos) {
        let resist = mate_distance(&next, limit).unwrap_or(limit + 1);
        if best.as_ref().is_none_or(|(b, _)| resist > *b) {
            best = Some((resist, uci));
        }
    }
    best.map(|(_, uci)| uci)
}

fn quickest_mate(pos: &Chess, limit: u32) -> Option<String> {
    let moves = successors(pos);
    for n in 1..=limit {
        for (uci, next) in &moves {
            if next.is_checkmate() || (n > 1 && defender_lost(next, n - 1)) {
                return Some(uci.clone());
            }
        }
    }
    None
}

struct Replay {
    pos: Chess,
    player: Color,
    played: u32,
    repeated: bool,
    lost_material: bool,
    opponent_net_gain: i32,
    last_move_promoted_on: Option<Square>,
    landed: Vec<Square>,
}

fn replay<S: AsRef<str>>(fen: &str, moves: &[S], passive: bool) -> Result<Replay, Refusal> {
    let start = chess(fen)?;
    let player = start.turn();
    let balance =
        |pos: &Chess| material::of(pos.board(), player) - material::of(pos.board(), !player);
    let initial_balance = balance(&start);
    let initial_ours = material::of(start.board(), player);
    let mut pos = start.clone();
    let mut seen = rules::Repetitions::starting_at(&fen_of(&pos));
    let mut out = Replay {
        pos: start,
        player,
        played: 0,
        repeated: false,
        lost_material: false,
        opponent_net_gain: 0,
        last_move_promoted_on: None,
        landed: Vec::new(),
    };
    for uci in moves {
        let Some(m) = legal(&pos, uci.as_ref()) else {
            break;
        };
        let mover = pos.turn();
        out.last_move_promoted_on = (mover == player && m.promotion().is_some()).then(|| m.to());
        pos.play_unchecked(m);
        if mover == player {
            out.played += 1;
            out.landed.push(landing(&m));
        }
        if passive {
            match your_move_again(pos.clone()) {
                Some(again) => pos = again,
                None => break,
            }
        }
        out.repeated |= seen.reached(&fen_of(&pos));
        if mover == player {
            out.lost_material |= material::of(pos.board(), player) < initial_ours;
            out.opponent_net_gain = out.opponent_net_gain.max(initial_balance - balance(&pos));
        }
    }
    out.pos = pos;
    Ok(out)
}

fn finish(success: bool, reason: Reason) -> (bool, Option<bool>, Option<Reason>) {
    (true, Some(success), Some(reason))
}

pub fn status<S: AsRef<str>>(fen: &str, task: &Task, moves: &[S]) -> Result<Status, Refusal> {
    let r = replay(fen, moves, matches!(task, Task::Visit { .. }))?;
    let pos = &r.pos;
    let turn = pos.turn();
    let ours = turn == r.player;
    let limit = match task {
        Task::Mate { within } | Task::Play { within, .. } | Task::Visit { within, .. } => {
            Some(*within)
        }
        _ => None,
    };
    let no_moves = pos.legal_moves().is_empty();
    let drawn = if !no_moves || pos.is_check() {
        if pos.is_insufficient_material() {
            Some(Reason::Insufficient)
        } else if r.repeated {
            Some(Reason::Repetition)
        } else if pos.halfmoves() >= 100 {
            Some(Reason::FiftyMoves)
        } else {
            None
        }
    } else {
        Some(Reason::Stalemate)
    };
    let mated = pos.is_checkmate();

    let (over, success, reason) = match task {
        Task::Read => finish(true, Reason::Read),
        Task::Line { moves: line } => {
            if mated && !ours {
                finish(true, Reason::Checkmate)
            } else if moves.len() >= line.len() {
                finish(true, Reason::LineDone)
            } else {
                (false, None, None)
            }
        }
        Task::Mate { within } => {
            if mated {
                finish(
                    !ours,
                    if ours {
                        Reason::Mated
                    } else {
                        Reason::Checkmate
                    },
                )
            } else if let Some(drawn) = drawn {
                finish(false, drawn)
            } else if ours && r.played >= *within {
                finish(false, Reason::OutOfMoves)
            } else {
                (false, None, None)
            }
        }
        Task::Visit { within, .. } => {
            if targets_left(task, &r.landed).is_empty() {
                finish(true, Reason::Visited)
            } else if r.played >= *within || no_moves {
                finish(false, Reason::OutOfMoves)
            } else {
                (false, None, None)
            }
        }
        Task::Play {
            goal,
            within,
            squares,
        } => play_status(&r, *goal, *within, squares, mated, drawn),
    };

    let reply = if over || ours {
        None
    } else {
        match task {
            Task::Line { moves: line } => line.get(moves.len()).cloned(),
            Task::Mate { within } => best_defence(pos, within.saturating_sub(r.played)),
            _ => None,
        }
    };
    let engine = !over && !ours && matches!(task, Task::Play { .. });
    Ok(Status {
        over,
        success,
        reason,
        player: crate::color::name(r.player),
        turn: crate::color::name(turn),
        fen: rules::make_fen(&VariantPosition::Chess(pos.clone())),
        check: pos.is_check(),
        played: r.played,
        limit,
        reply,
        engine,
        targets: targets_left(task, &r.landed)
            .into_iter()
            .map(|square| square.to_string())
            .collect(),
    })
}

fn targets_left(task: &Task, landed: &[Square]) -> Vec<Square> {
    match task {
        Task::Visit { squares, .. } => squares_of(squares)
            .into_iter()
            .filter(|square| !landed.contains(square))
            .collect(),
        _ => Vec::new(),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Visit {
    Found { first: String, seen: usize },
    Unreachable,
    TooCostly,
}

const MOST_VISIT_STATES: usize = 20_000;

fn shortest_visit(pos: &Chess, targets: &[Square], limit: u32) -> Visit {
    let all = (1u32 << targets.len()) - 1;
    let reached = |square: Square, mask: u32| {
        targets
            .iter()
            .position(|t| *t == square)
            .map_or(mask, |i| mask | (1 << i))
    };
    let mut seen: std::collections::HashSet<(Board, u32)> = std::collections::HashSet::new();
    let mut frontier: Vec<(Chess, u32, Option<String>)> = vec![(pos.clone(), 0, None)];
    seen.insert((pos.board().clone(), 0));
    for _ in 1..=limit {
        let mut next_frontier = Vec::new();
        for (at, mask, first) in &frontier {
            for (uci, m) in sorted_moves(at) {
                let mut next = at.clone();
                next.play_unchecked(m);
                let Some(next) = your_move_again(next) else {
                    continue;
                };
                let mask = reached(landing(&m), *mask);
                let first = first.clone().unwrap_or(uci);
                if mask == all {
                    return Visit::Found {
                        first,
                        seen: seen.len(),
                    };
                }
                if seen.insert((next.board().clone(), mask)) {
                    next_frontier.push((next, mask, Some(first)));
                }
            }
            if seen.len() > MOST_VISIT_STATES {
                return Visit::TooCostly;
            }
        }
        frontier = next_frontier;
    }
    Visit::Unreachable
}

fn sorted_moves(pos: &Chess) -> Vec<(String, Move)> {
    let mut moves: Vec<(String, Move)> = pos
        .legal_moves()
        .into_iter()
        .map(|m| (uci_of(&m), m))
        .collect();
    moves.sort_by(|a, b| a.0.cmp(&b.0));
    moves
}

fn squares_of(names: &[String]) -> Vec<Square> {
    names
        .iter()
        .filter_map(|s| rules::parse_square(s))
        .collect()
}

fn play_status(
    r: &Replay,
    goal: Goal,
    within: u32,
    squares: &[String],
    mated: bool,
    drawn: Option<Reason>,
) -> (bool, Option<bool>, Option<Reason>) {
    let pos = &r.pos;
    let ours = pos.turn() == r.player;
    if mated {
        return if ours {
            finish(false, Reason::Mated)
        } else {
            finish(goal != Goal::Draw, Reason::Checkmate)
        };
    }
    if let Some(drawn) = drawn {
        return finish(goal == Goal::Draw, drawn);
    }
    let lost = !ours && (r.opponent_net_gain >= 3 || bare_king_against_major(pos, r.player));
    match goal {
        Goal::Draw => {
            if lost {
                return finish(false, Reason::Lost);
            }
            if ours && r.played >= within {
                return finish(true, Reason::Held);
            }
        }
        Goal::Win => {
            if let Some(square) = r.last_move_promoted_on.filter(|_| !ours) {
                let safe = !pos.legal_moves().iter().any(|m| m.to() == square);
                if safe {
                    return finish(true, Reason::Promoted);
                }
            }
            let majors =
                pos.board().by_color(r.player) & (pos.board().queens() | pos.board().rooks());
            let safe = !pos.legal_moves().iter().any(|m| majors.contains(m.to()));
            if !ours && safe && bare_king_against_major(pos, !r.player) {
                return finish(true, Reason::BareKing);
            }
            if lost {
                return finish(false, Reason::Lost);
            }
        }
        Goal::Mate | Goal::Reach | Goal::Confine => {
            if r.lost_material {
                return finish(false, Reason::MaterialLost);
            }
            if !ours {
                let region = squares_of(squares);
                if goal == Goal::Reach {
                    let king = pos.board().king_of(r.player);
                    if king.is_some_and(|k| region.contains(&k)) {
                        return finish(true, Reason::Reached);
                    }
                } else if goal == Goal::Confine && confined(pos, &region) {
                    return finish(true, Reason::Confined);
                }
            }
        }
    }
    if ours && r.played >= within {
        return finish(false, Reason::OutOfMoves);
    }
    (false, None, None)
}

fn confined(pos: &Chess, region: &[Square]) -> bool {
    let Some(king) = pos.board().king_of(pos.turn()) else {
        return false;
    };
    region.contains(&king)
        && pos
            .legal_moves()
            .iter()
            .filter(|m| m.role() == Role::King)
            .all(|m| region.contains(&m.to()))
}

#[derive(Debug, Serialize, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    pub accepted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uci: Option<String>,
}

pub fn try_move<S: AsRef<str>>(
    fen: &str,
    task: &Task,
    moves: &[S],
    uci: &str,
) -> Result<Verdict, Refusal> {
    let r = replay(fen, moves, matches!(task, Task::Visit { .. }))?;
    let rejected = Verdict {
        accepted: false,
        uci: None,
    };
    if r.pos.turn() != r.player || matches!(task, Task::Read) {
        return Ok(rejected);
    }
    let Some(m) = legal(&r.pos, uci) else {
        return Ok(rejected);
    };
    let played = uci_of(&m);
    let mut next = r.pos.clone();
    next.play_unchecked(m);
    let accepted = match task {
        Task::Read => false,
        Task::Line { moves: line } => {
            let expected = line
                .get(moves.len())
                .and_then(|e| legal(&r.pos, e))
                .map(|e| uci_of(&e));
            let last = moves.len() + 1 >= line.len();
            expected.as_deref() == Some(played.as_str()) || (last && next.is_checkmate())
        }
        Task::Mate { within } => {
            let left = within.saturating_sub(r.played);
            next.is_checkmate() || (left > 1 && defender_lost(&next, left - 1))
        }
        Task::Visit { .. } => your_move_again(next).is_some(),
        Task::Play { .. } => true,
    };
    Ok(Verdict {
        accepted,
        uci: accepted.then_some(played),
    })
}

pub fn hint<S: AsRef<str>>(fen: &str, task: &Task, moves: &[S]) -> Result<Option<String>, Refusal> {
    let r = replay(fen, moves, matches!(task, Task::Visit { .. }))?;
    if r.pos.turn() != r.player {
        return Ok(None);
    }
    Ok(match task {
        Task::Line { moves: line } => line.get(moves.len()).cloned(),
        Task::Mate { within } => quickest_mate(&r.pos, within.saturating_sub(r.played)),
        Task::Visit { within, .. } => match shortest_visit(
            &r.pos,
            &targets_left(task, &r.landed),
            within.saturating_sub(r.played),
        ) {
            Visit::Found { first, .. } => Some(first),
            Visit::Unreachable | Visit::TooCostly => None,
        },
        _ => None,
    })
}

pub const LESSON_GROUPS: [&str; 3] = ["The basics", "Tactics", "Advanced tactics"];
pub const ENDGAME_GROUPS: [&str; 3] = ["Checkmates", "Pawn endgames", "Rook endgames"];

const LESSON_TITLES: [crate::said::Said; 3] = [
    crate::said::LESSONS_THE_BASICS,
    crate::said::LESSONS_TACTICS,
    crate::said::LESSONS_ADVANCED_TACTICS,
];

const ENDGAME_TITLES: [crate::said::Said; 3] = [
    crate::said::LESSONS_CHECKMATES,
    crate::said::LESSONS_PAWN_ENDGAMES,
    crate::said::LESSONS_ROOK_ENDGAMES,
];

pub fn group_title(group: &str) -> crate::said::Said {
    LESSON_GROUPS
        .iter()
        .zip(&LESSON_TITLES)
        .chain(ENDGAME_GROUPS.iter().zip(&ENDGAME_TITLES))
        .find(|(key, _)| **key == group)
        .map_or_else(
            || crate::said::Said::data(group),
            |(_, title)| title.clone(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    fn known_group(group: &str) -> bool {
        LESSON_GROUPS.contains(&group) || ENDGAME_GROUPS.contains(&group)
    }

    fn problems(data: &Data) -> Vec<String> {
        let mut out = Vec::new();
        let mut ids = std::collections::HashSet::new();
        let id_ok = |id: &str| {
            !id.is_empty()
                && id.len() <= 40
                && id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        };
        for course in &data.courses {
            if !id_ok(&course.id) || !ids.insert(course.id.clone()) {
                out.push(format!("course id {:?}", course.id));
            }
            if !known_group(&course.group) {
                out.push(format!("{}: group {:?}", course.id, course.group));
            }
            if course.chapters.is_empty() {
                out.push(format!("{}: no chapters", course.id));
            }
            for chapter in &course.chapters {
                if !id_ok(&chapter.id) || !ids.insert(chapter.id.clone()) {
                    out.push(format!("chapter id {:?}", chapter.id));
                }
                if chapter.steps.is_empty() {
                    out.push(format!("{}: no steps", chapter.id));
                }
                if chapter.steps.iter().all(|s| matches!(s.task, Task::Read)) {
                    out.push(format!("{}: nothing to play", chapter.id));
                }
                for (i, step) in chapter.steps.iter().enumerate() {
                    let at = format!("{} step {}", chapter.id, i + 1);
                    out.extend(
                        step_problems(step)
                            .into_iter()
                            .map(|p| format!("{at}: {p}")),
                    );
                }
            }
        }
        out
    }

    fn step_problems(step: &Step) -> Vec<String> {
        let mut out = Vec::new();
        let Ok(start) = chess(&step.fen) else {
            return vec![format!("illegal position {}", step.fen)];
        };
        if step.text.trim().is_empty() {
            out.push("no text".into());
        }
        for shape in &step.shapes {
            let squares = std::iter::once(&shape.orig).chain(shape.dest.as_ref());
            if squares
                .into_iter()
                .any(|s| rules::parse_square(s).is_none())
                || !["green", "red", "blue", "yellow"].contains(&shape.brush.as_str())
            {
                out.push(format!("shape {shape:?}"));
            }
        }
        let begun = status(&step.fen, &step.task, &[] as &[String]);
        match &step.task {
            Task::Read => {}
            Task::Line { moves } => {
                if moves.is_empty() || moves.len() % 2 == 0 {
                    out.push("a line must end with your move".into());
                }
                let mut pos = start;
                for uci in moves {
                    match legal(&pos, uci) {
                        Some(m) if uci_of(&m) == *uci => pos.play_unchecked(m),
                        _ => {
                            out.push(format!("{uci} is not a legal move in this line"));
                            break;
                        }
                    }
                }
            }
            Task::Mate { within } => {
                if !(1..=3).contains(within) {
                    out.push("mate tasks are solved within 1 to 3 moves".into());
                } else if !mates_within(&start, *within) {
                    out.push(format!("no forced mate in {within}"));
                } else if *within > 1 && mates_within(&start, within - 1) {
                    out.push(format!("mates sooner than in {within}"));
                }
            }
            Task::Visit { squares, within } => {
                out.extend(visit_problems(&start, squares, *within));
            }
            Task::Play {
                goal,
                within,
                squares,
            } => {
                if *within == 0 || *within > 60 {
                    out.push("within must be 1 to 60 moves".into());
                }
                let needs_squares = matches!(goal, Goal::Reach | Goal::Confine);
                if needs_squares == squares.is_empty() || squares_of(squares).len() != squares.len()
                {
                    out.push("squares".into());
                }
                if begun.as_ref().is_ok_and(|s| s.over) {
                    out.push("already over".into());
                }
            }
        }
        if let Err(e) = begun {
            out.push(e.into());
        }
        out
    }

    fn visit_problems(start: &Chess, squares: &[String], within: u32) -> Vec<String> {
        let targets = squares_of(squares);
        let unique: std::collections::HashSet<&Square> = targets.iter().collect();
        if targets.is_empty()
            || targets.len() > 16
            || targets.len() != squares.len()
            || unique.len() != targets.len()
        {
            return vec!["squares".into()];
        }
        if !(1..=30).contains(&within) {
            return vec!["visit tasks take 1 to 30 moves".into()];
        }
        let ours = start.board().by_color(start.turn());
        if targets.iter().any(|square| ours.contains(*square)) {
            return vec!["a marked square holds your own piece".into()];
        }
        match shortest_visit(start, &targets, within) {
            Visit::Unreachable => vec![format!(
                "the squares cannot all be reached in {within} moves"
            )],
            Visit::TooCostly => vec![format!(
                "finding a walk over the squares looks at over {MOST_VISIT_STATES} positions, too many for a hint"
            )],
            Visit::Found { .. } => Vec::new(),
        }
    }

    #[test]
    fn every_course_visit_is_found_within_a_tenth_of_what_a_hint_may_cost() {
        for course in &data().courses {
            for chapter in &course.chapters {
                for step in &chapter.steps {
                    let Task::Visit { squares, within } = &step.task else {
                        continue;
                    };
                    let start = chess(&step.fen).unwrap();
                    match shortest_visit(&start, &squares_of(squares), *within) {
                        Visit::Found { seen, .. } => assert!(
                            seen <= MOST_VISIT_STATES / 10,
                            "{}: {seen} positions",
                            chapter.id
                        ),
                        other => panic!("{}: {other:?}", chapter.id),
                    }
                }
            }
        }
    }

    #[test]
    fn a_visit_past_what_a_hint_may_cost_is_too_costly_not_unreachable() {
        let start = chess("4k3/8/8/8/8/8/8/Q3K3 w - - 0 1").unwrap();
        let far: Vec<Square> = [
            "h8", "a8", "h1", "b7", "g2", "c6", "f3", "d5", "e4", "a2", "h7",
        ]
        .iter()
        .filter_map(|name| rules::parse_square(name))
        .collect();
        assert_eq!(shortest_visit(&start, &far, 30), Visit::TooCostly);
        assert_eq!(
            visit_problems(
                &start,
                &m(&[
                    "h8", "a8", "h1", "b7", "g2", "c6", "f3", "d5", "e4", "a2", "h7"
                ]),
                30
            ),
            [format!(
                "finding a walk over the squares looks at over {MOST_VISIT_STATES} positions, too many for a hint"
            )]
        );
        let walled = chess("4k3/8/8/8/8/8/PPP5/KB6 w - - 0 1").unwrap();
        assert_eq!(
            shortest_visit(&walled, &squares_of(&m(&["h8"])), 2),
            Visit::Unreachable
        );
    }

    #[test]
    fn every_course_step_can_be_completed() {
        let data = data();
        let problems = problems(data);
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn mate_in_two_accepts_only_moves_that_keep_the_mate() {
        let fen = "3r2k1/5ppp/8/8/8/8/4RPPP/4R1K1 w - - 0 1";
        let task = Task::Mate { within: 2 };
        assert!(mates_within(&chess(fen).unwrap(), 2));
        assert!(!try_move(fen, &task, &m(&[]), "h2h3").unwrap().accepted);
        let first = try_move(fen, &task, &m(&[]), "e2e8").unwrap();
        assert!(first.accepted);
        let after = status(fen, &task, &m(&["e2e8"])).unwrap();
        assert_eq!(after.reply.as_deref(), Some("d8e8"));
        let done = status(fen, &task, &m(&["e2e8", "d8e8", "e1e8"])).unwrap();
        assert_eq!(
            (done.over, done.success, done.reason),
            (true, Some(true), Some(Reason::Checkmate))
        );
        assert_eq!(hint(fen, &task, &m(&[])).unwrap().as_deref(), Some("e2e8"));
    }

    #[test]
    fn a_repetition_or_a_loss_of_material_is_kept_past_later_moves() {
        let fen = "7k/8/8/8/8/8/8/R5K1 w - - 0 1";
        let one_more_than_white_plays = 6;
        let task = Task::Mate {
            within: one_more_than_white_plays,
        };
        let shuffle = ["a1a2", "h8g8", "a2a1", "g8h8"].repeat(2);
        let mut moves = m(&shuffle);
        moves.push("a1a2".into());
        let after = status(fen, &task, &moves).unwrap();
        assert_eq!(
            (after.over, after.success, after.reason),
            (true, Some(false), Some(Reason::Repetition))
        );

        let fen = "r6k/8/8/8/8/8/8/R5K1 w - - 0 1";
        let task = Task::Play {
            goal: Goal::Mate,
            within: 10,
            squares: Vec::new(),
        };
        let after = status(fen, &task, &m(&["a1a7", "a8a7", "g1f2"])).unwrap();
        assert_eq!(
            (after.over, after.success, after.reason),
            (true, Some(false), Some(Reason::MaterialLost))
        );
    }

    #[test]
    fn play_goals() {
        let reach = Task::Play {
            goal: Goal::Reach,
            within: 3,
            squares: m(&["c5", "d5", "e5"]),
        };
        let fen = "4k3/8/8/8/8/3K4/3P4/8 w - - 0 1";
        let s = status(fen, &reach, &m(&["d3d4", "e8e7"])).unwrap();
        assert!(!s.over);
        let s = status(fen, &reach, &m(&["d3d4", "e8e7", "d4d5"])).unwrap();
        assert_eq!(s.reason, Some(Reason::Reached));
        assert!(!status(fen, &reach, &m(&[])).unwrap().engine);
        assert!(status(fen, &reach, &m(&["d3c3"])).unwrap().engine);

        let win = Task::Play {
            goal: Goal::Win,
            within: 10,
            squares: vec![],
        };
        let promote = "8/4P3/8/8/8/8/k7/4K3 w - - 0 1";
        let s = status(promote, &win, &m(&["e7e8q"])).unwrap();
        assert_eq!(s.reason, Some(Reason::Promoted));
        let hanging = "8/3kP3/8/8/8/8/8/K7 w - - 0 1";
        assert!(!status(hanging, &win, &m(&["e7e8q"])).unwrap().over);

        let draw = Task::Play {
            goal: Goal::Draw,
            within: 1,
            squares: vec![],
        };
        let s = status("8/8/8/8/8/2k5/2p5/2K5 w - - 0 1", &draw, &m(&["c1d2"])).unwrap();
        assert!(s.over);

        let confine = Task::Play {
            goal: Goal::Confine,
            within: 2,
            squares: m(&["g8", "h8", "g7", "h7"]),
        };
        let s = status("7k/8/5K2/8/8/8/8/R7 w - - 0 1", &confine, &m(&["a1a6"])).unwrap();
        assert_eq!(s.reason, Some(Reason::Confined));
    }

    #[test]
    fn a_promotion_taken_straight_back_is_not_a_loss() {
        let fen = "8/7Q/8/8/8/8/4pk2/K7 w - - 0 1";
        let win = Task::Play {
            goal: Goal::Win,
            within: 25,
            squares: vec![],
        };
        let stockfish_centre_pawn_line = m(&[
            "h7h4", "f2f1", "h4f4", "f1g1", "f4e3", "g1h2", "a1b1", "e2e1q",
        ]);
        assert!(!status(fen, &win, &stockfish_centre_pawn_line).unwrap().over);
        let mut taken = stockfish_centre_pawn_line.clone();
        taken.push("e3e1".into());
        let s = status(fen, &win, &taken).unwrap();
        assert_eq!((s.success, s.reason), (Some(true), Some(Reason::BareKing)));
    }
    fn mate_in_one_position() -> &'static str {
        "7k/6pp/p7/8/8/8/8/1R2K3 w - - 0 1"
    }

    #[test]
    fn the_mate_distance_is_the_fewest_moves() {
        let back_rank = chess("3r2k1/5ppp/8/8/8/8/4RPPP/4R1K1 w - - 0 1").unwrap();
        assert_eq!(mate_distance(&back_rank, 3), Some(2));
        assert_eq!(mate_distance(&back_rank, 1), None);
        let one = chess(mate_in_one_position()).unwrap();
        assert_eq!(mate_distance(&one, 3), Some(1));
        let start = chess("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        assert_eq!(mate_distance(&start, 2), None);
    }

    #[test]
    fn the_best_defence_escapes_the_mate() {
        let pos = chess("7k/6pp/p7/8/8/8/8/1R2K3 b - - 0 1").unwrap();
        assert_eq!(best_defence(&pos, 1).as_deref(), Some("g7g5"));
        let back_rank = chess("3r2k1/5ppp/8/8/8/8/4RPPP/4R1K1 w - - 0 1").unwrap();
        let (_, after) = successors(&back_rank)
            .into_iter()
            .find(|(uci, _)| uci == "e2e8")
            .unwrap();
        assert_eq!(best_defence(&after, 1).as_deref(), Some("d8e8"));
        assert_eq!(quickest_mate(&back_rank, 2).as_deref(), Some("e2e8"));
    }

    #[test]
    fn mating_and_drawing_are_judged_against_the_goal() {
        let fen = "6k1/8/6K1/8/8/8/8/R7 w - - 0 1";
        let play = |goal| Task::Play {
            goal,
            within: 5,
            squares: vec![],
        };
        let s = status(fen, &play(Goal::Mate), &m(&["a1a8"])).unwrap();
        assert_eq!((s.success, s.reason), (Some(true), Some(Reason::Checkmate)));
        let s = status(fen, &play(Goal::Draw), &m(&["a1a8"])).unwrap();
        assert_eq!(
            (s.success, s.reason),
            (Some(false), Some(Reason::Checkmate))
        );

        let stalemate = "8/8/8/8/8/2k5/2p5/2K5 w - - 0 1";
        let s = status(stalemate, &play(Goal::Draw), &m(&[])).unwrap();
        assert_eq!((s.success, s.reason), (Some(true), Some(Reason::Stalemate)));
        let s = status(stalemate, &play(Goal::Win), &m(&[])).unwrap();
        assert_eq!(
            (s.success, s.reason),
            (Some(false), Some(Reason::Stalemate))
        );
    }

    #[test]
    fn a_mate_task_rejects_a_move_that_only_mates_later() {
        let fen = "4k3/8/4K3/8/8/8/8/R7 w - - 0 1";
        let task = Task::Mate { within: 2 };
        let start = chess(fen).unwrap();
        assert!(mates_within(&start, 2));
        let slow: Vec<String> = successors(&start)
            .into_iter()
            .filter(|(_, next)| !next.is_checkmate() && !defender_lost(next, 1))
            .map(|(uci, _)| uci)
            .collect();
        assert!(!slow.is_empty());
        for uci in slow {
            let verdict = try_move(fen, &task, &m(&[]), &uci).unwrap();
            assert!(!verdict.accepted, "{uci}");
        }
    }

    fn step(fen: &str, task: Task) -> Step {
        Step {
            fen: fen.to_string(),
            text: "Text".into(),
            shapes: Vec::new(),
            task,
        }
    }

    fn found(step: &Step) -> Vec<String> {
        step_problems(step)
    }

    #[test]
    fn a_line_has_an_odd_number_of_legal_moves() {
        let fen = "6k1/8/6K1/8/8/8/8/R7 w - - 0 1";
        let line = |moves: &[&str]| step(fen, Task::Line { moves: m(moves) });
        assert!(found(&line(&["a1a8"])).is_empty());
        let ends = |s: &Step| {
            found(s)
                .iter()
                .any(|p| p.contains("must end with your move"))
        };
        assert!(!ends(&line(&["a1a8"])));
        assert!(ends(&line(&["a1a7", "g8f8"])));
        assert!(ends(&line(&[])));
        let illegal = found(&line(&["a1a9"]));
        assert_eq!(illegal, ["a1a9 is not a legal move in this line"]);
        let castle_as_king_move = step(
            "4k3/8/8/8/8/8/8/4K2R w K - 0 1",
            Task::Line {
                moves: m(&["e1g1"]),
            },
        );
        assert_eq!(found(&castle_as_king_move).len(), 1);
    }

    #[test]
    fn a_mate_task_must_be_solvable_in_exactly_its_moves() {
        let fen = "6k1/8/6K1/8/8/8/8/R7 w - - 0 1";
        let mate = |within| step(fen, Task::Mate { within });
        assert!(found(&mate(1)).is_empty());
        assert_eq!(found(&mate(2)), ["mates sooner than in 2"]);
        assert_eq!(found(&mate(3)), ["mates sooner than in 3"]);
        assert_eq!(
            found(&mate(4)),
            ["mate tasks are solved within 1 to 3 moves"]
        );
        assert_eq!(
            found(&mate(0)),
            ["mate tasks are solved within 1 to 3 moves"]
        );
        let none = step("4k3/8/8/8/8/8/8/K6R w - - 0 1", Task::Mate { within: 1 });
        assert_eq!(found(&none), ["no forced mate in 1"]);
    }
}
