use crate::core::Events;
use kchess_contracts::calls;
use kchess_contracts::check::ReviewKey;
use kchess_contracts::types::{
    Judgment, ReviewRequest, ReviewRequestFields, ReviewSide, ReviewStatus, StoredReview,
};
use kchess_domain::pgn::parse_pgn;
use kchess_domain::records::review::review_key;
use kchess_domain::replay::replay_positions_in;
use kchess_domain::review::{analyse, san_to_uci};
use kchess_domain::variant::Variant;

use crate::core::{CoreClient, CoreEvent};
use crate::wait::{Next, Wait};

#[derive(Debug, PartialEq)]
pub struct Line {
    pub fen: String,
    pub sans: Vec<String>,
    pub moves: Vec<String>,
    pub variant: Option<Variant>,
}

impl Line {
    fn key(&self) -> Option<String> {
        let variant = self
            .variant
            .filter(|variant| variant.fairy_name().is_some())
            .unwrap_or_default();
        let positions = replay_positions_in(variant, &self.fen, &self.moves);
        if positions.len() < 2 {
            return None;
        }
        let moves = &self.moves[..positions.len() - 1];
        Some(review_key(&positions[0].fen, moves, Some(variant)))
    }
}

fn failure(status: ReviewStatus, key: &str) -> Option<String> {
    if status.cancelled.as_deref() == Some(key) {
        return Some("The review was cancelled.".into());
    }
    status
        .failed
        .filter(|failed| failed.key == key)
        .map(|failed| format!("The review failed: {}", failed.message))
}

pub fn pgn_variant(name: &str) -> Result<Variant, String> {
    Variant::from_pgn_name(Some(name)).ok_or_else(|| format!("Unknown variant {name}."))
}

fn move_number(fen: &str, ply: usize) -> usize {
    let fields: Vec<&str> = fen.split(' ').collect();
    let first: usize = fields
        .get(5)
        .and_then(|number| number.parse().ok())
        .unwrap_or(1);
    first + (ply + usize::from(fields.get(1) == Some(&"b"))) / 2
}

pub fn main_line(pgn: &str) -> Result<Line, String> {
    let game = parse_pgn(pgn)
        .into_iter()
        .next()
        .ok_or("No game could be read from that PGN.")?;
    let variant = match game.header("Variant") {
        Some(name) => Some(pgn_variant(name)?).filter(|variant| !variant.standard_rules()),
        None => None,
    };
    let sans = game.main_line_sans();
    if sans.is_empty() {
        return Err("That game has no moves to review.".into());
    }
    let (fen, moves) = match variant {
        Some(_) => {
            let line = kchess_domain::position::pgn_mainline(pgn, sans.len())
                .ok_or("No game could be read from that PGN.")?;
            let fen = line.start.ok_or("No game could be read from that PGN.")?;
            let moves = line.moves.into_iter().map(|entry| entry.uci).collect();
            (fen, moves)
        }
        None => {
            let fen = kchess_domain::position::setup_fen(&game)
                .unwrap_or(kchess_domain::rules::INITIAL_FEN)
                .to_string();
            let moves = san_to_uci(&fen, &sans);
            (fen, moves)
        }
    };
    if moves.len() < sans.len() {
        return Err(format!(
            "Move {} ({}) is not legal there.",
            move_number(&fen, moves.len()),
            sans[moves.len()]
        ));
    }
    Ok(Line {
        fen,
        sans,
        moves,
        variant,
    })
}

pub fn report(line: &Line, review: &StoredReview) -> Result<Report, String> {
    let analysis =
        analyse(review).map_err(|reason| format!("The review could not be read: {reason}."))?;
    let faults: Vec<Fault> = analysis
        .moves
        .iter()
        .zip(&line.sans)
        .enumerate()
        .filter_map(|(ply, (verdict, san))| {
            let judgment = verdict.judgment?;
            Some(Fault {
                number: move_number(&line.fen, ply),
                color: kchess_domain::color::name(verdict.color),
                san: san.clone(),
                judgment,
            })
        })
        .collect();
    Ok(Report {
        white: analysis.white,
        black: analysis.black,
        faults,
    })
}

#[derive(serde::Serialize, Debug)]
pub struct Report {
    white: ReviewSide,
    black: ReviewSide,
    faults: Vec<Fault>,
}

#[derive(serde::Serialize, Debug, PartialEq)]
struct Fault {
    #[serde(rename = "move")]
    number: usize,
    color: &'static str,
    san: String,
    judgment: Judgment,
}

pub async fn run(core: &CoreClient, events: &mut Events, pgn: &str) -> Result<Report, String> {
    let line = main_line(pgn)?;
    core.request(calls::ResumeOnline {}).await?;
    let request = ReviewRequestFields {
        fen: line.fen.clone(),
        moves: line.moves.clone(),
        variant: line.variant,
        game_id: None,
        account: None,
    };
    let key = line.key().ok_or("That game has no moves to review.")?;
    let asked = core.request(calls::build(|| {
        Ok(calls::ReviewRequest {
            request: ReviewRequest::new(request)?,
        })
    }));
    let mut stored = asked.await?;
    let ours = |review: &StoredReview| review.key == key;
    let mut wait = Wait::new(events);
    let done = |stored: &Option<StoredReview>| {
        stored
            .as_ref()
            .is_some_and(|review| ours(review) && review.complete)
    };
    while !done(&stored) {
        match wait.next().await {
            Next::Interrupted | Next::InputEnded => {
                crate::told_if_failed(
                    "Cancelling the review",
                    core.request(calls::build(|| {
                        Ok(calls::ReviewCancel {
                            key: ReviewKey::new(key.clone())?,
                        })
                    }))
                    .await,
                );
                return Err("Review cancelled.".into());
            }
            Next::Closed => return Err("The core closed.".into()),
            Next::Event(CoreEvent::ReviewUpdate(update)) => {
                if ours(&update.review) {
                    stored = Some(update.review);
                }
            }
            Next::Event(CoreEvent::ReviewStatus(status)) => {
                if let Some(failed) = failure(status, &key) {
                    return Err(failed);
                }
            }
            Next::Event(_) | Next::Line(_) | Next::Tick => {}
        }
    }
    let stored = stored.ok_or("The review did not arrive.")?;
    report(&line, &stored)
}

#[cfg(test)]
mod tests {
    use super::{Fault, Judgment, Variant, main_line, report};
    use serde_json::json;

    #[test]
    fn a_line_is_keyed_as_the_core_keys_its_review() {
        let core_key = |fen: &str, moves: &[&str], variant: Variant| {
            let positions = kchess_domain::replay::replay_positions_in(variant, fen, moves);
            let moves = &moves[..positions.len() - 1];
            kchess_domain::records::review::review_key(&positions[0].fen, moves, Some(variant))
        };
        let line = main_line("1. e4 e5 *").expect("a game");
        let start = kchess_domain::rules::INITIAL_FEN;
        assert_eq!(
            line.key(),
            Some(core_key(start, &["e2e4", "e7e5"], Variant::Standard))
        );
        let short = main_line(
            "[SetUp \"1\"]\n[FEN \"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -\"]\n\n1. e4 e5 *",
        )
        .expect("a game");
        assert_eq!(
            short.key(),
            Some(core_key(&short.fen, &["e2e4", "e7e5"], Variant::Standard))
        );
        assert_eq!(short.key(), line.key());
        let written = kchess_domain::records::review::review_key(&short.fen, &short.moves, None);
        assert_ne!(short.key(), Some(written));
        let atomic = main_line("[Variant \"Atomic\"]\n\n1. e4 e5 *").expect("an atomic game");
        assert_eq!(
            atomic.key(),
            Some(core_key(&atomic.fen, &["e2e4", "e7e5"], Variant::Atomic))
        );
    }

    #[test]
    fn the_main_line_is_read_in_its_variant() {
        let line =
            main_line("[Event \"x\"]\n\n1. e4 e5 (1... c5) 2. Nf3 { ok } Nc6 *").expect("a game");
        assert_eq!(line.sans, ["e4", "e5", "Nf3", "Nc6"]);
        assert_eq!(line.moves, ["e2e4", "e7e5", "g1f3", "b8c6"]);
        assert_eq!(line.variant, None);
        let zh = main_line("[Variant \"Crazyhouse\"]\n\n1. e4 d5 2. exd5 Qxd5 3. P@e3 *")
            .expect("a Crazyhouse game");
        assert_eq!(zh.variant, Some(Variant::Crazyhouse));
        assert_eq!(zh.moves, ["e2e4", "d7d5", "e4d5", "d8d5", "P@e3"]);
        assert!(zh.fen.contains('['), "{}", zh.fen);
        assert_eq!(
            main_line("[Variant \"Atomic\"]\n\n1. e4 d5 2. exd5 Ke7 *"),
            Err("Move 2 (Ke7) is not legal there.".into())
        );
        assert_eq!(
            main_line("[Variant \"Bughouse\"]\n\n1. e4 *"),
            Err("Unknown variant Bughouse.".into())
        );
        let fischer = main_line(
            "[Variant \"Chess960\"]\n[FEN \"4k3/8/8/8/8/8/8/1RK3R1 w GB - 0 1\"]\n\n1. O-O Kd7 2. Rfe1 *",
        )
        .expect("a Chess960 game");
        assert_eq!(fischer.sans, ["O-O", "Kd7", "Rfe1"]);
        assert_eq!(fischer.moves.len(), 3, "{:?}", fischer.moves);
        let empty = main_line("[FEN \"\"]\n\n1. e4 e5 *").expect("a game from the usual start");
        assert_eq!(empty.fen, kchess_domain::rules::INITIAL_FEN);
        assert_eq!(empty.moves, ["e2e4", "e7e5"]);
        assert_eq!(
            main_line("1. e4 e5 2. Ke3 *"),
            Err("Move 2 (Ke3) is not legal there.".into())
        );
        assert_eq!(
            main_line(
                "[FEN \"4k3/8/8/8/8/8/8/4K3 b - - 0 30\"]\n[SetUp \"1\"]\n\n30... Kd7 31. Ke3 *"
            ),
            Err("Move 31 (Ke3) is not legal there.".into())
        );
        assert_eq!(
            main_line("[Event \"x\"]\n\n*"),
            Err("That game has no moves to review.".into())
        );
    }

    #[test]
    fn a_blunder_is_reported_with_its_move_number() {
        let line = main_line(
            "[FEN \"rnb1kbnr/pppp1ppp/8/4p1q1/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 10\"]\n\n10... Qg4 11. Qxg4 *",
        )
        .expect("a game");
        let review = serde_json::from_value(json!({
            "key": "k", "fen": line.fen, "moves": line.moves, "source": "local", "depth": 18,
            "complete": true, "updatedAt": 0,
            "evals": [{"cp": 0, "depth": 18}, {"cp": 900, "depth": 18}, {"cp": 900, "depth": 18}],
        }))
        .expect("a stored review");
        let report = report(&line, &review).expect("a report");
        assert_eq!(
            report.faults,
            [Fault {
                number: 10,
                color: "black",
                san: "Qg4".into(),
                judgment: Judgment::Blunder,
            }]
        );
        assert_eq!(report.black.blunder, 1);
        assert_eq!(report.white.blunder, 0);
    }
}
