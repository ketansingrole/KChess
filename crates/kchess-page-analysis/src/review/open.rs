use crate::prefs::ViewPreference;
use kchess_contracts::calls;
use kchess_contracts::types::{
    Drill, MistakeGame, ReviewRequest, ReviewRequestFields, StoredReview,
};
use kchess_ui::text;

use gpui_kit::*;
use kchess_contracts::Level;

use super::{Opening, tried_nag};
use crate::AnalysisPage;
use crate::core::AppCore;
use crate::game::played::{GameOrigin, PlayedGame};
use crate::game::tree::moves_of;
use crate::reviews::ReviewHandle;

impl AnalysisPage {
    pub fn open_pgn(&mut self, pgn: &str, opening: Opening, cx: &mut Context<Self>) -> bool {
        if !self.load_pgn(pgn, cx) {
            return false;
        }
        if let Some(orientation) = opening.orientation {
            self.orientation = orientation;
        }
        self.review.origin = opening.origin;
        self.find_novelty(cx);
        self.go_to_ply(opening.ply, cx);
        if opening.review {
            self.request_review(cx);
        }
        true
    }

    pub(crate) fn open_played(
        &mut self,
        game: &PlayedGame,
        review: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let opening = Opening {
            ply: game.ply.unwrap_or(game.moves.len()),
            orientation: Some(game.orientation),
            origin: Some(game.origin()),
            review,
        };
        let Some(pgn) = game.analysis_pgn() else {
            return false;
        };
        self.open_pgn(&pgn, opening, cx)
    }

    pub(crate) fn open_puzzle(
        &mut self,
        puzzle: &kchess_contracts::types::Puzzle,
        wrong_moves: &[kchess_contracts::types::PuzzleWrongMove],
        cx: &mut Context<Self>,
    ) -> bool {
        let solution = &puzzle.solution;
        let Ok(pgn) = kchess_domain::pgn::setup_pgn(
            kchess_domain::variant::Variant::Standard,
            &puzzle.fen,
            solution,
            &[],
        ) else {
            return false;
        };
        if !self.load_pgn(&pgn, cx) {
            return false;
        }
        self.tried_labels.clear();
        self.tried_done.clear();
        let mut tried = Vec::new();
        for wrong in wrong_moves {
            let (index, uci) = (wrong.index as usize, wrong.uci.as_str());
            if index > solution.len() || solution.get(index).map(String::as_str) == Some(uci) {
                continue;
            }
            let before = crate::game::tree::path_of(&solution[..index]);
            let fen = self.root.node_at(&before).fen.clone();
            if let Some(path) = self.root.add_move(&before, uci) {
                self.root.node_at_mut(&path).comments = Some(vec![text::YOUR_MOVE.into()]);
                tried.push((path, fen, uci.to_string()));
            }
        }
        self.orientation = kchess_domain::rules::fen_turn(&puzzle.fen);
        self.review.origin = None;
        self.go_to_ply(0, cx);
        self.request_review(cx);
        self.changed(cx);
        let start = self.root.fen.clone();
        for (path, fen, uci) in tried {
            self.label_tried(start.clone(), path, fen, uci, cx);
        }
        true
    }

    fn label_tried(
        &mut self,
        start: String,
        path: String,
        fen: String,
        uci: String,
        cx: &mut Context<Self>,
    ) {
        let asked = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::ReviewRequest {
                request: ReviewRequest::new(ReviewRequestFields {
                    fen,
                    moves: vec![uci],
                    variant: None,
                    game_id: None,
                    account: None,
                })?,
            })
        }));
        let store = cx.global::<ReviewHandle>().0.clone();
        cx.spawn(async move |this, cx| {
            let stored = match asked.await {
                Ok(Some(stored)) => stored,
                Ok(None) => return,
                Err(cause) => {
                    crate::log::write(
                        Level::Warn,
                        "puzzle-analysis",
                        &format!("Judging a tried move failed: {}", cause.message),
                    );
                    return;
                }
            };
            this.update(cx, |this, cx| {
                if this.apply_tried(&start, &path, &stored, cx) {
                    return;
                }
                let key = stored.key.clone();
                store.update(cx, |store, cx| {
                    store.cache.remember(stored);
                    cx.notify();
                });
                let watching = cx.observe(&store, move |this, store, cx| {
                    let Some(review) = store.read(cx).get(&key).cloned() else {
                        return;
                    };
                    this.apply_tried(&start, &path, &review, cx);
                });
                this.tried_labels.push(watching);
            })
            .ok();
        })
        .detach();
    }

    fn apply_tried(
        &mut self,
        start: &str,
        path: &str,
        review: &StoredReview,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.tried_done.iter().any(|done| done == path) {
            return true;
        }
        if !review.complete {
            return false;
        }
        self.tried_done.push(path.to_string());
        let judgment = kchess_domain::review::analyse(review)
            .ok()
            .and_then(|analysis| analysis.moves.first()?.judgment);
        let puzzle_variation_kept =
            self.root.fen == start && self.root.nodes_along(path).len() == moves_of(path).len() + 1;
        if let (Some(nag), true) = (judgment.map(tried_nag), puzzle_variation_kept) {
            let node = self.root.node_at_mut(path);
            node.nags = kchess_domain::trainer::analysis_tree::set_move_glyph(
                node.nags.as_deref().unwrap_or_default(),
                Some(nag),
            );
            self.redraw(cx);
            self.schedule_save(cx);
            cx.notify();
        }
        true
    }

    pub(crate) fn practise_game(
        &mut self,
        game: &MistakeGame,
        items: Vec<Drill>,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = game.key.clone();
        if self.mainline_key() != key {
            let headers: Vec<(&str, &str)> = [
                (kchess_domain::pgn::tag::WHITE, &game.white),
                (kchess_domain::pgn::tag::BLACK, &game.black),
            ]
            .into_iter()
            .filter_map(|(header, name)| Some((header, name.as_deref()?)))
            .collect();
            let of_this_game = format!("{key}:");
            let variant = items
                .iter()
                .find(|item| item.id.starts_with(&of_this_game))
                .and_then(|item| item.variant)
                .unwrap_or_default();
            let setup = kchess_domain::variant::Setup {
                variant,
                fen: game.fen.clone(),
            };
            let pgn = crate::game::setup_pgn(&setup, &game.moves, &headers);
            let Some(pgn) = pgn else {
                return false;
            };
            if !self.load_pgn(&pgn, cx) {
                return false;
            }
            self.review.origin = Some(GameOrigin {
                white: game.white.clone(),
                black: game.black.clone(),
                player: game.player,
                game_id: game.game_id.clone(),
                account: game.account.clone(),
                database: None,
            });
        }
        self.review.mistake_answers.invalidate();
        self.review.mistakes = items;
        self.start_practice(&key, cx);
        crate::prefs::set(
            cx,
            ViewPreference::AnalysisTool(Some(kchess_contracts::types::AnalysisTool::Moves)),
        );
        true
    }
}
