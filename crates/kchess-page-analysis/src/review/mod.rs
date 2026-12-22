mod actions;
mod chart;
mod data;
mod open;
mod render;

use kchess_contracts::types::{Drill, Judgment, Named, StoredReview};
use kchess_domain::review::{Classification, GameAnalysis};
use kchess_ui::text;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use shakmaty::Color;

use crate::game::played::GameOrigin;
pub(super) use chart::eval_chart;
use kchess_contracts::said::Said;
pub use kchess_ui_board::analysis::{Opening, classification_look, glyph_look};

fn tried_nag(judgment: Judgment) -> i64 {
    match judgment {
        Judgment::Inaccuracy => 6,
        Judgment::Mistake => 2,
        Judgment::Blunder => 4,
    }
}

pub(crate) type Analysed = (GameAnalysis, Vec<Option<Classification>>);
pub(crate) type Chart = (Vec<Option<f64>>, Vec<Option<Judgment>>);

pub(super) fn tablebase_said(review: &StoredReview, index: usize, mover: Color) -> Option<String> {
    let before = review
        .evals
        .get(index)?
        .as_ref()
        .filter(|eval| eval.tablebase)?;
    let after = review.evals.get(index + 1)?.as_ref()?;
    let ours = |cp: Option<f64>| cp.map(|cp| if mover == Color::White { cp } else { -cp });
    let (was, now) = (ours(before.cp)?, ours(after.cp)?);
    let said: fn(&str) -> String = if was >= 1000. && now <= -1000. {
        |san| text::analysis::tablebase_turns_the_win_into_a_loss(san)
    } else if was >= 1000. && now < 1000. {
        |san| text::analysis::tablebase_throws_away_the_win(san)
    } else if was == 0. && now <= -1000. {
        |san| text::analysis::tablebase_loses_the_drawn_endgame(san)
    } else {
        return None;
    };
    let line: Vec<&str> = review.moves[..index]
        .iter()
        .map(String::as_str)
        .chain(before.best.as_deref())
        .collect();
    let variant = review
        .variant
        .as_ref()
        .and_then(Named::known)
        .unwrap_or(kchess_domain::variant::Variant::Standard);
    let best = kchess_domain::tree::pv_san(&review.fen, &line, line.len(), variant)
        .into_iter()
        .nth(index)?;
    Some(said(&best.san))
}

#[derive(Clone)]
pub(crate) struct ReviewMark {
    pub index: usize,
    pub color: Color,
    pub classification: Option<Classification>,
    pub tablebase: Option<String>,
}

#[derive(Default)]
pub(crate) struct ReviewState {
    pub origin: Option<GameOrigin>,
    pub shown: String,
    looked_up: String,
    pub request_error: Option<Said>,
    requested: String,
    pub requests: crate::loading::Epoch,
    saved_mistakes: String,
    tried: HashSet<String>,
    pub practice_feedback: Option<Said>,
    pub mistakes: Vec<Drill>,
    pub mistake_answers: crate::loading::Epoch,
    memo: RefCell<ReviewMemo>,
}

pub(crate) type Marks = Rc<HashMap<String, ReviewMark>>;

#[derive(Default)]
struct ReviewMemo {
    analysed: Option<(Rc<StoredReview>, Rc<Analysed>)>,
    marks: Option<(Rc<Analysed>, String, Marks)>,
    mainline: Option<(String, Rc<HashSet<String>>)>,
    #[cfg(any(test, feature = "test-support"))]
    marks_built: usize,
}

impl ReviewState {
    pub(crate) fn new(mistakes: Vec<Drill>) -> ReviewState {
        ReviewState {
            mistakes,
            ..ReviewState::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tablebase_said;
    use super::tried_nag;
    use kchess_contracts::types::Judgment;
    use kchess_domain::records::review::ReviewEval;
    use kchess_domain::records::review::ReviewSource;
    use kchess_domain::records::review::StoredReview;
    use kchess_domain::trainer::analysis_tree::move_glyph;
    use shakmaty::Color;

    fn rook_ending(turn: &str) -> String {
        format!("8/8/8/8/8/2k5/8/R3K3 {turn} - - 0 1")
    }

    fn reviewed(fen: &str, best: &str, before: f64, after: f64, tablebase: bool) -> StoredReview {
        let eval = |cp: f64, best: Option<&str>| {
            Some(ReviewEval {
                cp: Some(cp),
                best: best.map(str::to_string),
                tablebase,
                ..ReviewEval::default()
            })
        };
        StoredReview {
            key: "k".into(),
            fen: fen.into(),
            moves: vec!["a1a2".into()],
            source: ReviewSource::Local,
            engine: None,
            evals: vec![eval(before, Some(best)), eval(after, None)],
            depth: 20,
            complete: true,
            updated_at: 0,
            game_id: None,
            judgments: None,
            accuracy: None,
            variant: None,
            rest: Default::default(),
        }
    }

    #[test]
    fn the_tables_say_a_won_ending_turned_into_a_loss() {
        let review = reviewed(&rook_ending("w"), "e1e2", 1000., -1000., true);
        assert_eq!(
            tablebase_said(&review, 0, Color::White).as_deref(),
            Some("turns the win into a loss · Ke2 wins (tablebase)")
        );
    }

    #[test]
    fn the_tables_say_a_drawn_ending_was_lost_and_the_move_that_held_it() {
        let review = reviewed(&rook_ending("w"), "e1e2", 0., -1000., true);
        assert_eq!(
            tablebase_said(&review, 0, Color::White).as_deref(),
            Some("loses the drawn endgame · Ke2 holds the draw (tablebase)")
        );
    }

    #[test]
    fn blacks_moves_are_judged_from_blacks_side() {
        let review = reviewed(&rook_ending("b"), "c3d3", -1000., 0., true);
        assert_eq!(
            tablebase_said(&review, 0, Color::Black).as_deref(),
            Some("throws away the win · Kd3 wins (tablebase)")
        );

        assert_eq!(tablebase_said(&review, 0, Color::White), None);
    }

    #[test]
    fn the_tables_say_nothing_of_a_move_that_kept_the_result() {
        for (before, after) in [(1000., 1000.), (0., 0.), (-1000., -1000.), (0., 1000.)] {
            let review = reviewed(&rook_ending("w"), "e1e2", before, after, true);
            assert_eq!(
                tablebase_said(&review, 0, Color::White),
                None,
                "{before} → {after}"
            );
        }
    }

    #[test]
    fn a_move_the_engine_judged_is_not_the_tables_to_explain() {
        let review = reviewed(&rook_ending("w"), "e1e2", 1000., -1000., false);
        assert_eq!(tablebase_said(&review, 0, Color::White), None);
        let tables = reviewed(&rook_ending("w"), "e1e2", 1000., -1000., true);
        assert_eq!(tablebase_said(&tables, 1, Color::White), None);
    }

    #[test]
    fn a_judged_tried_move_gets_its_glyph() {
        for (judgment, glyph) in [
            (Judgment::Inaccuracy, "?!"),
            (Judgment::Mistake, "?"),
            (Judgment::Blunder, "??"),
        ] {
            let shown = move_glyph(&[tried_nag(judgment) as f64]).unwrap();
            assert_eq!(shown.glyph, glyph, "{judgment:?}");
        }
    }
}
