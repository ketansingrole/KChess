use serde::Serialize;
use shakmaty::attacks;
use shakmaty::variant::VariantPosition;
use shakmaty::{Bitboard, Color, Move, Position, Role, Square};

use crate::material::{self, name as role_name, value};
use crate::records::review::{Judgment, ReviewEval, ReviewSource, StoredReview};
use crate::review::MoveVerdict;
use crate::rules;

const LINE_PLIES: usize = 10;
const DRILLABLE_DEPTH: f64 = 10.0;

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Tactic {
    #[serde(rename_all = "camelCase")]
    Hanging {
        role: &'static str,
        square: String,
        san: String,
    },
    #[serde(rename_all = "camelCase")]
    Fork {
        role: &'static str,
        square: String,
        san: String,
        targets: Vec<String>,
        won: String,
    },
    #[serde(rename_all = "camelCase")]
    Pin {
        role: &'static str,
        square: String,
        pinned: String,
        behind: String,
    },
    #[serde(rename_all = "camelCase")]
    Skewer {
        role: &'static str,
        square: String,
        san: String,
        front: String,
        won: String,
    },
    #[serde(rename_all = "camelCase")]
    Discovery {
        role: &'static str,
        square: String,
        san: String,
        target: String,
    },
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LineFacts {
    pub san: Vec<String>,
    pub material: i32,
    pub tactics: Vec<Tactic>,
}

impl LineFacts {
    pub(crate) fn ends_in_mate(&self) -> bool {
        self.san.last().is_some_and(|san| san.ends_with('#'))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MoveFacts {
    pub san: String,
    pub refutation: Option<LineFacts>,
    pub better: Option<LineFacts>,
    pub mated_in: Option<u32>,
    pub missed_mate: Option<u32>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Mates {
    pub before: Option<i32>,
    pub after: Option<i32>,
}

fn lead(pos: &VariantPosition, color: Color) -> i32 {
    material::of(pos.board(), color) - material::of(pos.board(), color.other())
}

fn named(pos: &VariantPosition, square: Square) -> Option<(Role, String)> {
    let piece = pos.board().piece_at(square)?;
    let letter = match piece.role {
        Role::Pawn => "",
        role => role_letter(role),
    };
    Some((piece.role, format!("{letter}{square}")))
}

fn role_letter(role: Role) -> &'static str {
    match role {
        Role::Pawn => "",
        Role::Knight => "N",
        Role::Bishop => "B",
        Role::Rook => "R",
        Role::Queen => "Q",
        Role::King => "K",
    }
}

struct Step {
    mover: Color,
    played: Move,
    san: String,
    after: VariantPosition,
}

fn walk<S: AsRef<str>>(start: &VariantPosition, line: &[S]) -> Vec<Step> {
    let mut pos = start.clone();
    let mut steps = Vec::new();
    for text in line.iter().take(LINE_PLIES) {
        let Some(played) =
            rules::parse_uci(text.as_ref()).and_then(|uci| rules::legal_move(&pos, uci))
        else {
            break;
        };
        let mover = pos.turn();
        let san = rules::san_and_play(&mut pos, played);
        steps.push(Step {
            mover,
            played,
            san,
            after: pos.clone(),
        });
    }
    steps
}

fn settled_gain(start: &VariantPosition, steps: &[Step], side: Color) -> i32 {
    let open = steps.last().is_some_and(|last| {
        let board = last.after.board();
        last.mover == side
            && last.played.is_capture()
            && !board
                .attacks_to(last.played.to(), side.other(), board.occupied())
                .is_empty()
    });
    let settled = steps.len() - usize::from(open);
    let end = settled
        .checked_sub(1)
        .map_or(start, |last| &steps[last].after);
    lead(end, side) - lead(start, side)
}

fn taken_on(steps: &[Step], from: usize, square: Square, side: Color) -> bool {
    steps
        .iter()
        .skip(from)
        .any(|step| step.mover == side && step.played.is_capture() && step.played.to() == square)
}

fn hanging(start: &VariantPosition, steps: &[Step], side: Color, gain: i32) -> Option<Tactic> {
    let index = steps
        .iter()
        .position(|step| step.mover == side && step.played.is_capture())?;
    if index > 1 {
        return None;
    }
    let step = &steps[index];
    let square = step.played.to();
    let before = if index == 0 {
        start
    } else {
        &steps[index - 1].after
    };
    let (role, _) = named(before, square)?;
    let answered = steps
        .get(index + 1)
        .is_some_and(|reply| reply.played.is_capture() && reply.played.to() == square);
    (!answered && gain >= value(role)).then(|| Tactic::Hanging {
        role: role_name(role),
        square: square.to_string(),
        san: step.san.clone(),
    })
}

fn real_targets(pos: &VariantPosition, square: Square, victim: Color) -> Vec<Square> {
    let board = pos.board();
    let Some(attacker) = board.piece_at(square) else {
        return Vec::new();
    };
    (board.attacks_from(square) & board.by_color(victim))
        .into_iter()
        .filter(|&target| {
            let Some(piece) = board.piece_at(target) else {
                return false;
            };
            piece.role != Role::Pawn
                && (piece.role == Role::King
                    || value(piece.role) > value(attacker.role)
                    || board
                        .attacks_to(target, victim, board.occupied())
                        .is_empty())
        })
        .collect()
}

fn fork(steps: &[Step], side: Color, gain: i32) -> Option<Tactic> {
    if gain <= 0 {
        return None;
    }
    steps.iter().enumerate().find_map(|(index, step)| {
        if step.mover != side {
            return None;
        }
        let square = step.played.to();
        let targets = real_targets(&step.after, square, side.other());
        if targets.len() < 2 {
            return None;
        }
        let won = targets
            .iter()
            .copied()
            .find(|&target| taken_on(steps, index + 1, target, side))?;
        let (role, _) = named(&step.after, square)?;
        Some(Tactic::Fork {
            role: role_name(role),
            square: square.to_string(),
            san: step.san.clone(),
            targets: targets
                .iter()
                .filter_map(|&target| named(&step.after, target).map(|(_, name)| name))
                .collect(),
            won: named(&step.after, won)?.1,
        })
    })
}

fn pins(pos: &VariantPosition, side: Color) -> Vec<(Square, Square, Square)> {
    let board = pos.board();
    let occupied = board.occupied();
    let enemy = board.by_color(side.other());
    let mut found = Vec::new();
    for slider in board.by_color(side) {
        let Some(piece) = board.piece_at(slider) else {
            continue;
        };
        for behind in enemy {
            let Some(back) = board.piece_at(behind) else {
                continue;
            };
            if !matches!(back.role, Role::King | Role::Queen) {
                continue;
            }
            if !attacks::attacks(slider, piece, Bitboard::EMPTY).contains(behind) {
                continue;
            }
            let Some(pinned) = (attacks::between(slider, behind) & occupied).single_square() else {
                continue;
            };
            let Some(front) = board.piece_at(pinned) else {
                continue;
            };
            if front.color != side
                && (back.role == Role::King || value(front.role) < value(back.role))
            {
                found.push((slider, pinned, behind));
            }
        }
    }
    found
}

fn pin(start: &VariantPosition, steps: &[Step], side: Color, gain: i32) -> Option<Tactic> {
    if gain <= 0 {
        return None;
    }
    let positions = std::iter::once((0, start)).chain(
        steps
            .iter()
            .enumerate()
            .map(|(index, step)| (index + 1, &step.after)),
    );
    for (next, pos) in positions.take(4) {
        for (slider, pinned, behind) in pins(pos, side) {
            if taken_on(steps, next, pinned, side)
                && let (Some((role, _)), Some((_, pinned)), Some((_, behind))) =
                    (named(pos, slider), named(pos, pinned), named(pos, behind))
            {
                return Some(Tactic::Pin {
                    role: role_name(role),
                    square: slider.to_string(),
                    pinned,
                    behind,
                });
            }
        }
    }
    None
}

fn skewer(steps: &[Step], side: Color, gain: i32) -> Option<Tactic> {
    if gain <= 0 {
        return None;
    }
    steps.iter().enumerate().find_map(|(index, step)| {
        let answer = steps.get(index + 1).filter(|_| step.mover == side)?;
        let board = step.after.board();
        let slider = step.played.to();
        let front = answer.played.from()?;
        let first = board.piece_at(front)?;
        if !board.attacks_from(slider).contains(front) {
            return None;
        }
        let behind = steps[index + 2..]
            .iter()
            .filter(|later| later.mover == side && later.played.from() == Some(slider))
            .find(|later| later.played.is_capture())?
            .played
            .to();
        let second = board.piece_at(behind).filter(|piece| {
            piece.color != side && !matches!(piece.role, Role::Pawn | Role::King)
        })?;
        let through = attacks::between(slider, behind) & board.occupied();
        let bigger = first.role == Role::King || value(first.role) >= value(second.role);
        if through.single_square() != Some(front) || !bigger {
            return None;
        }
        Some(Tactic::Skewer {
            role: role_name(board.role_at(slider)?),
            square: slider.to_string(),
            san: step.san.clone(),
            front: named(&step.after, front)?.1,
            won: named(&step.after, behind)?.1,
        })
    })
}

fn discovery(steps: &[Step], side: Color, gain: i32) -> Option<Tactic> {
    if gain <= 0 {
        return None;
    }
    steps.iter().enumerate().find_map(|(index, step)| {
        if step.mover != side {
            return None;
        }
        let from = step.played.from()?;
        let moved = step.played.to();
        let board = step.after.board();
        let opened = board.by_color(side) & board.sliders();
        opened
            .into_iter()
            .filter(|&slider| slider != moved)
            .flat_map(|slider| {
                real_targets(&step.after, slider, side.other())
                    .into_iter()
                    .filter(move |&target| attacks::between(slider, target).contains(from))
                    .map(move |target| (slider, target))
            })
            .find(|&(slider, target)| {
                steps[index + 1..].iter().any(|later| {
                    later.mover == side
                        && later.played.is_capture()
                        && later.played.from() == Some(slider)
                        && later.played.to() == target
                }) || (board.role_at(target) == Some(Role::King)
                    && steps.get(index + 2).is_some_and(|later| {
                        later.played.is_capture() && later.played.from() == Some(moved)
                    }))
            })
            .and_then(|(slider, target)| {
                Some(Tactic::Discovery {
                    role: role_name(board.role_at(slider)?),
                    square: slider.to_string(),
                    san: step.san.clone(),
                    target: named(&step.after, target)?.1,
                })
            })
    })
}

pub(crate) fn line_facts<S: AsRef<str>>(
    start: &VariantPosition,
    line: &[S],
    side: Color,
) -> Option<LineFacts> {
    let steps = walk(start, line);
    if steps.is_empty() {
        return None;
    }
    if steps.last().is_some_and(|step| step.san.ends_with('#')) {
        return Some(LineFacts {
            san: steps.into_iter().map(|step| step.san).collect(),
            material: 0,
            tactics: Vec::new(),
        });
    }
    let gain = settled_gain(start, &steps, side);
    let mut tactics: Vec<Tactic> = [
        fork(&steps, side, gain),
        discovery(&steps, side, gain),
        skewer(&steps, side, gain),
        pin(start, &steps, side, gain),
    ]
    .into_iter()
    .flatten()
    .collect();
    if tactics.is_empty() {
        tactics.extend(hanging(start, &steps, side, gain));
    }
    Some(LineFacts {
        san: steps.into_iter().map(|step| step.san).collect(),
        material: gain,
        tactics,
    })
}

fn mate_for(score: Option<i32>, side: Color) -> Option<u32> {
    let score = score.filter(|&score| score != 0)?;
    let white_mates = score > 0;
    (white_mates == (side == Color::White)).then(|| score.unsigned_abs())
}

pub(crate) fn move_facts<S: AsRef<str>, T: AsRef<str>>(
    fen: &str,
    played: &str,
    best: &[S],
    refutation: &[T],
    mates: Mates,
) -> Option<MoveFacts> {
    let start = rules::standard_from_fen(fen)?;
    let mover = start.turn();
    let chosen = rules::parse_uci(played).and_then(|uci| rules::legal_move(&start, uci))?;
    let mut after = start.clone();
    let san = rules::san_and_play(&mut after, chosen);
    let same = best.first().is_some_and(|first| first.as_ref() == played);
    let mated_in = mate_for(mates.after, mover.other());
    let had_mate = mate_for(mates.before, mover);
    Some(MoveFacts {
        san,
        refutation: line_facts(&after, refutation, mover.other()),
        better: if same {
            None
        } else {
            line_facts(&start, best, mover)
        },
        mated_in,
        missed_mate: had_mate.filter(|_| mate_for(mates.after, mover).is_none()),
    })
}

pub(crate) fn puzzle_facts<S: AsRef<str>>(fen: &str, solution: &[S]) -> Option<LineFacts> {
    let start = rules::standard_from_fen(fen)?;
    let side = start.turn();
    line_facts(&start, solution, side)
}

pub(crate) struct Moment<'a> {
    pub fen: String,
    pub played: &'a str,
    pub best: Vec<String>,
    pub refutation: Vec<String>,
    pub mates: Mates,
}

pub(crate) fn moment(review: &StoredReview, index: usize, fen: String) -> Option<Moment<'_>> {
    let played = review.moves.get(index)?;
    let eval = |i: usize| review.evals.get(i).and_then(Option::as_ref);
    let (before, after) = (eval(index), eval(index + 1));
    let line = |eval: Option<&ReviewEval>| -> Vec<String> {
        let Some(eval) = eval else {
            return Vec::new();
        };
        eval.pv
            .clone()
            .filter(|pv| !pv.is_empty())
            .or_else(|| eval.best.clone().map(|best| vec![best]))
            .unwrap_or_default()
    };
    Some(Moment {
        fen,
        played,
        best: line(before),
        refutation: line(after),
        mates: Mates {
            before: before.and_then(|eval| eval.mate).map(|mate| mate as i32),
            after: after.and_then(|eval| eval.mate).map(|mate| mate as i32),
        },
    })
}

crate::wire_enum!(
    #[doc = "The tactic behind a mistake: one the move let the opponent play, or one it missed."]
    MissedTactic, MISSED_TACTICS refused {
        Hanging = "hanging",
        AllowedFork = "allowedFork",
        AllowedPin = "allowedPin",
        AllowedSkewer = "allowedSkewer",
        AllowedDiscovery = "allowedDiscovery",
        AllowedMate = "allowedMate",
        MissedCapture = "missedCapture",
        MissedFork = "missedFork",
        MissedPin = "missedPin",
        MissedSkewer = "missedSkewer",
        MissedDiscovery = "missedDiscovery",
        MissedMate = "missedMate",
    }
);

impl MissedTactic {
    pub const fn label(self) -> crate::said::Said {
        match self {
            MissedTactic::Hanging => crate::said::PIECES_LEFT_HANGING,
            MissedTactic::AllowedFork => crate::said::FORKS_ALLOWED,
            MissedTactic::AllowedPin => crate::said::PINS_ALLOWED,
            MissedTactic::AllowedSkewer => crate::said::SKEWERS_ALLOWED,
            MissedTactic::AllowedDiscovery => crate::said::DISCOVERED_ATTACKS_ALLOWED,
            MissedTactic::AllowedMate => crate::said::MATES_ALLOWED,
            MissedTactic::MissedCapture => crate::said::FREE_PIECES_MISSED,
            MissedTactic::MissedFork => crate::said::FORKS_MISSED,
            MissedTactic::MissedPin => crate::said::PINS_MISSED,
            MissedTactic::MissedSkewer => crate::said::SKEWERS_MISSED,
            MissedTactic::MissedDiscovery => crate::said::DISCOVERED_ATTACKS_MISSED,
            MissedTactic::MissedMate => crate::said::MATES_MISSED,
        }
    }

    pub(crate) fn of(facts: &MoveFacts) -> Option<MissedTactic> {
        let refutation = facts.refutation.as_ref();
        let better = facts.better.as_ref();
        if facts.mated_in.is_some() || refutation.is_some_and(LineFacts::ends_in_mate) {
            return Some(MissedTactic::AllowedMate);
        }
        if facts.missed_mate.is_some() {
            return Some(MissedTactic::MissedMate);
        }
        if let Some(line) = refutation {
            if let Some(tactic) = line.tactics.first() {
                return Some(match tactic {
                    Tactic::Hanging { .. } => MissedTactic::Hanging,
                    Tactic::Fork { .. } => MissedTactic::AllowedFork,
                    Tactic::Pin { .. } => MissedTactic::AllowedPin,
                    Tactic::Skewer { .. } => MissedTactic::AllowedSkewer,
                    Tactic::Discovery { .. } => MissedTactic::AllowedDiscovery,
                });
            }
            if line.material > 0 {
                return None;
            }
        }
        let line = better?;
        if line.ends_in_mate() {
            return Some(MissedTactic::MissedMate);
        }
        line.tactics.first().map(|tactic| match tactic {
            Tactic::Hanging { .. } => MissedTactic::MissedCapture,
            Tactic::Fork { .. } => MissedTactic::MissedFork,
            Tactic::Pin { .. } => MissedTactic::MissedPin,
            Tactic::Skewer { .. } => MissedTactic::MissedSkewer,
            Tactic::Discovery { .. } => MissedTactic::MissedDiscovery,
        })
    }
}

pub fn missed_at(review: &StoredReview, index: usize, fen: String) -> Option<MissedTactic> {
    if review.variant.is_some() {
        return None;
    }
    let moment = moment(review, index, fen)?;
    let facts = move_facts(
        &moment.fen,
        moment.played,
        &moment.best,
        &moment.refutation,
        moment.mates,
    )?;
    MissedTactic::of(&facts)
}

pub fn has_answer(review: &StoredReview, index: usize) -> bool {
    let Some(eval) = review.evals.get(index).and_then(Option::as_ref) else {
        return false;
    };
    let Some(best) = eval.best.as_deref().filter(|best| !best.is_empty()) else {
        return false;
    };
    let deep = review.source == ReviewSource::Lichess
        || eval.tablebase
        || eval.depth.unwrap_or(0.0) >= DRILLABLE_DEPTH;
    deep && review.moves.get(index).map(String::as_str) != Some(best)
}

pub fn missed_in(
    review: &StoredReview,
    verdicts: &[MoveVerdict],
    side: Color,
) -> Vec<(usize, MissedTactic)> {
    let mut found = Vec::new();
    if review.variant.is_some() {
        return found;
    }
    let Some(mut pos) = rules::standard_from_fen(&review.fen) else {
        return found;
    };
    for (index, played) in review.moves.iter().enumerate() {
        let Some(chosen) = rules::parse_uci(played).and_then(|uci| rules::legal_move(&pos, uci))
        else {
            break;
        };
        let judged = verdicts.get(index).is_some_and(|verdict| {
            verdict.color == side
                && matches!(
                    verdict.judgment,
                    Some(Judgment::Mistake | Judgment::Blunder)
                )
        });
        if judged
            && has_answer(review, index)
            && let Some(tactic) = missed_at(review, index, rules::make_fen(&pos))
        {
            found.push((index, tactic));
        }
        pos.play_unchecked(chosen);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(facts: &LineFacts) -> Vec<&'static str> {
        facts
            .tactics
            .iter()
            .map(|tactic| match tactic {
                Tactic::Hanging { .. } => "hanging",
                Tactic::Fork { .. } => "fork",
                Tactic::Pin { .. } => "pin",
                Tactic::Skewer { .. } => "skewer",
                Tactic::Discovery { .. } => "discovery",
            })
            .collect()
    }

    fn facts(fen: &str, line: &[&str]) -> LineFacts {
        let start = rules::standard_from_fen(fen).unwrap();
        let side = start.turn();
        line_facts(&start, line, side).unwrap()
    }

    #[test]
    fn a_knight_fork_is_credited_when_the_line_collects() {
        let line = facts(
            "r3k3/pp3ppp/8/1N6/8/8/PPP2PPP/4K3 w - - 0 1",
            &["b5c7", "e8d7", "c7a8"],
        );
        assert_eq!(line.material, 5);
        assert_eq!(kinds(&line), ["fork"]);
        let Tactic::Fork { targets, won, .. } = &line.tactics[0] else {
            panic!("{line:?}");
        };
        assert_eq!(targets, &["Ra8", "Ke8"]);
        assert_eq!(won, "Ra8");
    }

    #[test]
    fn pawns_and_defended_equals_are_no_fork_targets() {
        let pawns = rules::standard_from_fen("4k3/8/2p1p3/1p3p2/3N4/8/8/4K3 w - - 0 1").unwrap();
        assert!(real_targets(&pawns, Square::D4, Color::Black).is_empty());
        let loose = rules::standard_from_fen("4k3/p7/5n2/8/4N3/8/8/4K3 w - - 0 1").unwrap();
        assert_eq!(real_targets(&loose, Square::E4, Color::Black), [Square::F6]);
        let defended = rules::standard_from_fen("4k3/6p1/5n2/8/4N3/8/8/4K3 w - - 0 1").unwrap();
        assert!(real_targets(&defended, Square::E4, Color::Black).is_empty());
    }

    #[test]
    fn a_line_ending_on_an_answerable_capture_counts_nothing_for_it() {
        let line = facts("4k3/4n3/8/3q4/8/8/8/3RK3 w - - 0 1", &["d1d5"]);
        assert_eq!(line.material, 0);
        assert!(line.tactics.is_empty(), "{line:?}");
    }

    #[test]
    fn a_pin_is_credited_when_the_pinned_piece_falls() {
        let line = facts(
            "4k3/8/2n5/1B1P4/8/8/8/4K3 w - - 0 1",
            &["d5c6", "e8e7", "e1d2"],
        );
        assert_eq!(line.material, 3);
        assert_eq!(kinds(&line), ["pin"]);
    }

    #[test]
    fn a_skewer_is_credited_when_the_piece_behind_falls() {
        let line = facts(
            "3r4/8/8/3k4/8/8/7R/4K3 w - - 0 1",
            &["h2d2", "d5e5", "d2d8", "e5e4"],
        );
        assert_eq!(line.material, 5);
        assert_eq!(kinds(&line), ["skewer"]);
        let Tactic::Skewer {
            front, won, san, ..
        } = &line.tactics[0]
        else {
            panic!("{line:?}");
        };
        assert_eq!(
            (san.as_str(), front.as_str(), won.as_str()),
            ("Rd2+", "Kd5", "Rd8")
        );
        let kept = facts(
            "3r4/8/4k3/3n4/8/8/7R/4K3 w - - 0 1",
            &["h2d2", "d5f6", "d2d8", "e6e7"],
        );
        assert!(
            !kinds(&kept).contains(&"skewer"),
            "the smaller piece stood in front: {kept:?}"
        );
    }

    #[test]
    fn a_discovered_attack_is_credited_when_it_wins_something() {
        let queen = facts(
            "3qk3/p7/8/8/3B4/8/8/3RK3 w - - 0 1",
            &["d4a7", "e8f7", "d1d8", "f7g6"],
        );
        assert_eq!(kinds(&queen), ["discovery"]);
        let Tactic::Discovery {
            role,
            square,
            target,
            ..
        } = &queen.tactics[0]
        else {
            panic!("{queen:?}");
        };
        assert_eq!(
            (*role, square.as_str(), target.as_str()),
            ("rook", "d1", "Qd8")
        );
        let check = facts(
            "4k3/8/8/1q6/4N3/8/8/3KR3 w - - 0 1",
            &["e4c3", "e8f7", "c3b5", "f7f6"],
        );
        assert_eq!(kinds(&check), ["discovery"]);
        let nothing = facts(
            "4k3/8/8/1q6/4N3/8/8/3KR3 w - - 0 1",
            &["e4c3", "e8f7", "d1c1", "f7f6"],
        );
        assert!(nothing.tactics.is_empty(), "{nothing:?}");
    }

    #[test]
    fn moves_are_judged_from_both_sides_of_the_board() {
        let facts = move_facts(
            "4k3/8/8/4p3/8/8/8/3QK3 w - - 0 1",
            "d1d4",
            &["e1e2"],
            &["e5d4", "e1e2"],
            Mates::default(),
        )
        .unwrap();
        assert_eq!(facts.san, "Qd4");
        let refutation = facts.refutation.unwrap();
        assert_eq!(refutation.material, 9);
        assert_eq!(kinds(&refutation), ["hanging"]);
        assert_eq!(facts.better.unwrap().san, ["Ke2"]);
    }

    fn steps_of(fen: &str, line: &[&str]) -> (VariantPosition, Vec<Step>) {
        let start = rules::standard_from_fen(fen).unwrap();
        let steps = walk(&start, line);
        assert_eq!(steps.len(), line.len(), "{line:?} is legal from {fen}");
        (start, steps)
    }

    #[test]
    fn a_square_is_taken_only_by_a_capture_of_the_side_on_it() {
        let (_, steps) = steps_of("4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1", &["e4d5", "e8e7"]);
        assert!(taken_on(&steps, 0, Square::D5, Color::White));
        assert!(!taken_on(&steps, 0, Square::D5, Color::Black));
        assert!(!taken_on(&steps, 1, Square::D5, Color::White));
        assert!(!taken_on(&steps, 0, Square::E7, Color::Black));
        let (_, quiet) = steps_of("4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1", &["e1d1", "d5e4"]);
        assert!(!taken_on(&quiet, 0, Square::D1, Color::White));
        assert!(taken_on(&quiet, 0, Square::E4, Color::Black));
        assert!(!taken_on(&quiet, 0, Square::E4, Color::White));
    }

    #[test]
    fn a_loose_piece_is_hanging_unless_answered_on_its_square() {
        let hung = |fen: &str, line: &[&str], side: Color, gain: i32| {
            let (start, steps) = steps_of(fen, line);
            hanging(&start, &steps, side, gain)
        };
        let white = Color::White;
        let loose = hung(
            "4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1",
            &["e4d5", "e8e7"],
            white,
            1,
        );
        assert_eq!(
            loose,
            Some(Tactic::Hanging {
                role: "pawn",
                square: "d5".into(),
                san: "exd5".into()
            })
        );
        assert_eq!(
            hung(
                "4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1",
                &["e4d5", "e8e7"],
                white,
                0
            ),
            None
        );
        assert_eq!(
            hung(
                "4k3/8/3r4/3p4/4P3/8/8/4K3 w - - 0 1",
                &["e4d5", "d6d5"],
                white,
                1
            ),
            None
        );
        assert!(
            hung(
                "4k3/8/8/3p4/4P3/8/6Pr/4K3 w - - 0 1",
                &["e4d5", "h2g2"],
                white,
                1
            )
            .is_some()
        );
        let second = hung(
            "4k3/8/8/3p4/2P5/8/8/2R1K3 b - - 0 1",
            &["d5c4", "c1c4"],
            white,
            1,
        );
        assert_eq!(
            second,
            Some(Tactic::Hanging {
                role: "pawn",
                square: "c4".into(),
                san: "Rxc4".into()
            })
        );
        assert_eq!(
            hung(
                "4k3/8/8/3p4/2P5/8/8/2R1K3 b - - 0 1",
                &["e8e7", "e1d1", "d5c4", "c1c4"],
                white,
                1
            ),
            None
        );
    }

    #[test]
    fn a_bigger_or_loose_piece_is_a_target_and_a_defended_smaller_one_is_not() {
        let rook = rules::standard_from_fen("4k3/8/4p3/3r4/8/2N5/8/4K3 w - - 0 1").unwrap();
        assert_eq!(real_targets(&rook, Square::C3, Color::Black), [Square::D5]);
        let knight = rules::standard_from_fen("4k3/8/4p3/3n4/8/8/8/3RK3 w - - 0 1").unwrap();
        assert!(real_targets(&knight, Square::D1, Color::Black).is_empty());
    }

    #[test]
    fn only_an_enemy_piece_can_be_pinned_and_to_a_bigger_one() {
        let found = |fen: &str| {
            let pos = rules::standard_from_fen(fen).unwrap();
            pins(&pos, Color::White)
        };
        assert_eq!(
            found("k7/8/8/8/n7/8/8/R6K w - - 0 1"),
            [(Square::A1, Square::A4, Square::A8)]
        );
        assert_eq!(
            found("q6k/8/8/8/n7/8/8/R6K w - - 0 1"),
            [(Square::A1, Square::A4, Square::A8)]
        );
        assert!(found("k7/8/8/8/N7/8/8/R6K w - - 0 1").is_empty());
        assert!(found("q6k/8/8/8/q7/8/8/R6K w - - 0 1").is_empty());
        assert_eq!(
            found("k7/8/8/8/q7/8/8/R6K w - - 0 1"),
            [(Square::A1, Square::A4, Square::A8)]
        );
    }

    fn kind_of(
        fen: &str,
        played: &str,
        best: &[&str],
        reply: &[&str],
        mates: Mates,
    ) -> Option<MissedTactic> {
        MissedTactic::of(&move_facts(fen, played, best, reply, mates).unwrap())
    }

    const FORK_START: &str = "r3k3/pp3ppp/8/1N6/8/8/PPP2PPP/4K3";
    const PIN_START: &str = "4k3/7p/2n5/1B1P4/8/8/8/4K3";

    #[test]
    fn a_piece_taken_for_nothing_was_left_hanging() {
        let kind = kind_of(
            "4k3/8/8/4p3/8/8/8/3QK3 w - - 0 1",
            "d1d4",
            &["e1e2"],
            &["e5d4", "e1e2"],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::Hanging));
    }

    #[test]
    fn a_fork_the_reply_plays_was_allowed() {
        let kind = kind_of(
            &format!("{FORK_START} b - - 0 1"),
            "h7h6",
            &["a8c8"],
            &["b5c7", "e8d7", "c7a8"],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::AllowedFork));
    }

    #[test]
    fn a_pin_the_reply_collects_was_allowed() {
        let kind = kind_of(
            &format!("{PIN_START} b - - 0 1"),
            "h7h6",
            &["e8d8"],
            &["d5c6", "e8e7", "e1d2"],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::AllowedPin));
    }

    #[test]
    fn a_forced_mate_against_the_mover_was_allowed() {
        let after = Mates {
            before: None,
            after: Some(3),
        };
        let kind = kind_of(
            "4k3/8/8/8/8/8/8/4K2R b - - 0 1",
            "e8d8",
            &["e8e7"],
            &[],
            after,
        );
        assert_eq!(kind, Some(MissedTactic::AllowedMate));
        let kind = kind_of(
            "6k1/5ppp/8/8/8/8/5PPP/R5K1 b - - 0 1",
            "g8h8",
            &["h7h6"],
            &["a1a8"],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::AllowedMate));
    }

    #[test]
    fn a_free_piece_the_better_move_takes_was_missed() {
        let kind = kind_of(
            "4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1",
            "e1d1",
            &["e4d5", "e8e7"],
            &[],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::MissedCapture));
    }

    #[test]
    fn a_fork_the_better_move_plays_was_missed() {
        let kind = kind_of(
            &format!("{FORK_START} w - - 0 1"),
            "e1e2",
            &["b5c7", "e8d7", "c7a8"],
            &[],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::MissedFork));
    }

    #[test]
    fn skewers_and_discovered_attacks_are_told_apart_as_allowed_or_missed() {
        let kind = |fen: &str, played: &str, best: &[&str], reply: &[&str]| {
            kind_of(fen, played, best, reply, Mates::default())
        };
        let skewer = ["h2d2", "d5e5", "d2d8", "e5e4"];
        assert_eq!(
            kind("3r4/8/8/3k4/8/8/7R/4K3 w - - 0 1", "e1f1", &skewer, &[]),
            Some(MissedTactic::MissedSkewer)
        );
        assert_eq!(
            kind(
                "3r4/8/4k3/8/8/8/7R/4K3 b - - 0 1",
                "e6d5",
                &["e6e7"],
                &skewer
            ),
            Some(MissedTactic::AllowedSkewer)
        );
        let discovery = ["d4a7", "e8f7", "d1d8", "f7g6"];
        assert_eq!(
            kind(
                "3qk3/p7/8/8/3B4/8/8/3RK3 w - - 0 1",
                "e1f1",
                &discovery,
                &[]
            ),
            Some(MissedTactic::MissedDiscovery)
        );
        assert_eq!(
            kind(
                "2q1k3/p7/8/8/3B4/8/8/3RK3 b - - 0 1",
                "c8d8",
                &["c8c7"],
                &discovery
            ),
            Some(MissedTactic::AllowedDiscovery)
        );
    }

    #[test]
    fn a_pin_the_better_move_collects_was_missed() {
        let kind = kind_of(
            &format!("{PIN_START} w - - 0 1"),
            "e1e2",
            &["d5c6", "e8e7", "e1d2"],
            &[],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::MissedPin));
    }

    #[test]
    fn a_forced_mate_the_mover_let_go_was_missed() {
        let lost = Mates {
            before: Some(4),
            after: Some(0),
        };
        let kind = kind_of(
            "4k3/8/8/8/8/8/8/4K2R w - - 0 1",
            "e1e2",
            &["h1h8"],
            &[],
            lost,
        );
        assert_eq!(kind, Some(MissedTactic::MissedMate));
        let kind = kind_of(
            "6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1",
            "h2h3",
            &["a1a8"],
            &[],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::MissedMate));
    }

    #[test]
    fn what_the_reply_does_comes_before_what_was_missed() {
        let kind = kind_of(
            "4k3/8/8/3n4/4P3/8/8/2R1K3 w - - 0 1",
            "c1c3",
            &["e4d5", "e8e7"],
            &["d5c3", "e1d2"],
            Mates::default(),
        );
        assert_eq!(kind, Some(MissedTactic::Hanging));
        let kind = kind_of(
            "4k3/8/8/3n4/4P3/8/p7/4K3 w - - 0 1",
            "e1f2",
            &["e4d5", "e8e7"],
            &["a2a1q"],
            Mates::default(),
        );
        assert_eq!(kind, None);
        let kind = kind_of(
            "4k3/8/8/8/8/8/8/4K3 w - - 0 1",
            "e1d1",
            &["e1e2"],
            &["e8e7"],
            Mates::default(),
        );
        assert_eq!(kind, None);
    }

    fn review(
        fen: &str,
        moves: &[&str],
        evals: serde_json::Value,
        variant: Option<&str>,
    ) -> StoredReview {
        serde_json::from_value(serde_json::json!({
            "key": "k", "fen": fen, "moves": moves, "source": "local", "evals": evals,
            "depth": 20, "complete": true, "updatedAt": 0, "variant": variant,
        }))
        .unwrap()
    }

    fn verdict(color: Color, judgment: Option<Judgment>) -> MoveVerdict {
        MoveVerdict {
            color,
            chances: None,
            judgment,
            accuracy: None,
        }
    }

    #[test]
    fn a_review_names_the_tactics_behind_one_sides_mistakes_and_blunders() {
        let fen = format!("{FORK_START} w - - 0 1");
        let fork = serde_json::json!({ "cp": 600, "best": "b5c7", "depth": 20, "pv": ["b5c7", "e8d7", "c7a8"] });
        let evals = serde_json::json!([fork, { "cp": 0 }, fork, { "cp": 0 }, fork]);
        let moves = ["a2a3", "h7h6", "a3a4", "h6h5"];
        let review = review(&fen, &moves, evals.clone(), None);
        let verdicts = [
            verdict(Color::White, Some(Judgment::Blunder)),
            verdict(Color::Black, Some(Judgment::Mistake)),
            verdict(Color::White, Some(Judgment::Inaccuracy)),
            verdict(Color::Black, None),
        ];
        assert_eq!(
            missed_in(&review, &verdicts, Color::White),
            [(0, MissedTactic::MissedFork)]
        );
        assert_eq!(
            missed_at(
                &review,
                2,
                "r3k3/pp3pp1/7p/1N6/8/P7/1PP2PPP/4K3 w - - 0 2".into()
            ),
            Some(MissedTactic::MissedFork)
        );
        let mut shallow = review.clone();
        if let Some(Some(eval)) = shallow.evals.get_mut(0) {
            eval.depth = Some(8.0);
        }
        assert!(!has_answer(&shallow, 0));
        assert!(missed_in(&shallow, &verdicts, Color::White).is_empty());
        let mut lichess = shallow.clone();
        lichess.source = ReviewSource::Lichess;
        assert!(has_answer(&lichess, 0), "Lichess's analysis has no depth");
        let mut same = review.clone();
        same.moves[0] = "b5c7".into();
        assert!(!has_answer(&same, 0));
        let crazy = self::review(&fen, &moves, evals, Some("crazyhouse"));
        assert!(missed_in(&crazy, &verdicts, Color::White).is_empty());
        assert_eq!(missed_at(&crazy, 0, fen), None);
    }
}
