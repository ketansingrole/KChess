use kchess_ui::text;

use super::*;

pub(super) use kchess_domain::training::repertoire_lines::{LinedRoots, line_id, study_roots};

pub(super) fn same_move_at(fen: &str, a: &str, b: &str) -> bool {
    kchess_domain::rules::standard_from_fen(fen)
        .is_some_and(|position| kchess_domain::position::same_move(&position, a, b))
}

pub(super) fn weakness(start: &TreeNode, table: Option<&Keyed<serde_json::Number>>) -> f64 {
    let mut total = 0.;
    let mut stack = vec![start];
    while let Some(next) = stack.pop() {
        total += table
            .and_then(|table| table.get(&next.fen))
            .and_then(serde_json::Number::as_f64)
            .unwrap_or(0.);
        stack.extend(next.children.iter());
    }
    total
}

pub(super) fn pick_weak(
    nodes: &[&TreeNode],
    table: Option<&Keyed<serde_json::Number>>,
    draw: f64,
) -> Option<usize> {
    let weights: Vec<f64> = nodes
        .iter()
        .map(|node| 1. + 2. * weakness(node, table))
        .collect();
    let mut pick = draw * weights.iter().sum::<f64>();
    for (index, weight) in weights.iter().enumerate() {
        pick -= weight;
        if pick <= 0. {
            return Some(index);
        }
    }
    (!nodes.is_empty()).then_some(0)
}

pub(super) fn leads_to(path: &str, line: &str) -> bool {
    line == path
        || line
            .strip_prefix(path)
            .is_some_and(|rest| rest.starts_with(' '))
}

pub(super) fn due_in(due: f64, now: f64) -> String {
    let minutes = ((due - now) / 60_000.).ceil().max(1.);
    if minutes < 60. {
        kchess_ui::text::due_in_minutes(minutes as u64)
    } else if minutes < 24. * 60. {
        kchess_ui::text::due_in_hours((minutes / 60.).round() as u64)
    } else {
        kchess_ui::text::due_in_days((minutes / (24. * 60.)).round() as u64)
    }
}

pub(super) fn schedule_text(summary: &repetition::Summary, now: f64) -> Option<String> {
    match (summary.due, summary.next_due) {
        (0, None) => None,
        (0, Some(due)) => Some(text::practice::next_line_due(due_in(due, now))),
        (1, _) => Some(text::practice::N1_LINE_DUE.into()),
        (due, _) => Some(text::practice::lines_due(due)),
    }
}

pub(super) fn to_play(node: &TreeNode, color: Color) -> bool {
    !node.children.is_empty() && kchess_domain::rules::fen_turn(&node.fen) == color
}

#[cfg(test)]
mod tests;
