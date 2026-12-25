use super::position::{game_over, now_square, position_of};
use super::{AnalysisPage, Tool, practice, review};
use crate::board::{Arrow, Badge, BoardState};
use crate::game::tree::{TreeNode, child_path, move_glyph, moves_of, path_of};
use crate::prefs::ViewPreference;
use crate::sound::By;
use crate::theme::Palette;
use gpui_kit::*;
use kchess_domain::variant::Setup;
use shakmaty::{Color, Position as _};

impl AnalysisPage {
    pub(super) fn play(&mut self, uci: &str, cx: &mut Context<Self>) -> bool {
        if let Some(kept) = self.computer_attempt(uci, cx) {
            return kept;
        }
        if let Some(kept) = self.practice_attempt(uci, cx) {
            return kept;
        }
        if let Some(kept) = self.quiz_attempt(uci, cx) {
            return kept;
        }
        self.play_move(uci, cx)
    }

    pub(super) fn play_move(&mut self, uci: &str, cx: &mut Context<Self>) -> bool {
        match self.root.add_move(&self.path, uci) {
            Some(next) => {
                self.path = next;
                if !self.quiet_moves {
                    self.move_sound(By::Player, cx);
                }
                self.changed(cx);
                true
            }
            None => {
                self.redraw(cx);
                false
            }
        }
    }

    pub(crate) fn show_line(&mut self, moves: &[String], cx: &mut Context<Self>) {
        let mut path = String::new();
        for uci in moves {
            match self.root.add_move(&path, uci) {
                Some(next) => path = next,
                None => break,
            }
        }
        self.path = path;
        self.changed(cx);
    }

    pub(super) fn go_to(&mut self, path: &str, cx: &mut Context<Self>) {
        let next = self.root.existing_path(path);
        let forward = moves_of(&next)
            .split_last()
            .is_some_and(|(_, before)| *before == *moves_of(&self.path));
        self.path = next;
        if forward {
            self.move_sound(By::Player, cx);
        }
        self.changed(cx);
    }

    pub(super) fn move_sound(&self, by: By, cx: &mut Context<Self>) {
        let san = &self.node().san;
        if !san.is_empty() {
            crate::sound::move_sound_in(san, self.root.variant(), by, cx);
        }
    }

    pub(super) fn back(&mut self, cx: &mut Context<Self>) {
        let mut moves = moves_of(&self.path);
        moves.pop();
        self.go_to(&path_of(&moves), cx);
    }

    pub fn forward(&mut self, cx: &mut Context<Self>) {
        if let Some(child) = self.node().children.first() {
            let next = child_path(&self.path, &child.uci);
            self.go_to(&next, cx);
        }
    }

    pub(super) fn enter_variation(&mut self, cx: &mut Context<Self>) {
        if let Some(child) = self.node().children.get(1) {
            let next = child_path(&self.path, &child.uci);
            self.go_to(&next, cx);
        }
    }

    pub(super) fn exit_variation(&mut self, cx: &mut Context<Self>) {
        if let Some(fork) = self.root.fork_before(&self.path) {
            self.go_to(&fork, cx);
        }
    }

    pub(super) fn toggle_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = if crate::shown_tool(cx) == Tool::Explorer {
            Tool::Moves
        } else {
            Tool::Explorer
        };
        crate::prefs::set(cx, ViewPreference::AnalysisTool(Some(next)));
        window.refresh();
        cx.notify();
    }

    pub fn go_to_start(&mut self, cx: &mut Context<Self>) {
        self.go_to("", cx);
    }

    pub(super) fn go_to_end(&mut self, cx: &mut Context<Self>) {
        let end = self.root.line_end(&self.path);
        self.go_to(&end, cx);
    }

    pub(crate) fn flip(&mut self, cx: &mut Context<Self>) {
        self.orientation = !self.orientation;
        self.changed(cx);
    }

    pub(super) fn remove(&mut self, at: &str, cx: &mut Context<Self>) {
        if at.is_empty() {
            return;
        }
        let parent = self.root.delete_at(at);
        if self.path == at || self.path.starts_with(&format!("{at} ")) {
            self.path = parent;
        }
        self.changed(cx);
    }

    pub(super) fn promote_one_level(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        self.root.promote_one_level(&path);
        self.changed(cx);
    }

    pub(super) fn promote(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        self.root.promote(&path);
        self.changed(cx);
    }

    pub fn load(&mut self, fen: Option<&str>, cx: &mut Context<Self>) {
        self.take_board(TreeNode::new(fen), cx);
        self.changed(cx);
    }

    pub(crate) fn analyse_setup(
        &mut self,
        setup: &Setup,
        orientation: Color,
        cx: &mut Context<Self>,
    ) -> bool {
        let fen = setup.fen.as_str();
        let loaded = if setup.variant.standard_rules() {
            self.load(Some(fen), cx);
            true
        } else {
            let pgn = format!(
                "[Variant \"{}\"]\n[FEN \"{fen}\"]\n[SetUp \"1\"]\n\n*",
                setup.variant.label()
            );
            self.load_pgn(&pgn, cx)
        };
        if loaded {
            self.orientation = orientation;
            self.redraw(cx);
        }
        loaded
    }

    pub(super) fn load_pgn(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        if !crate::game::pgn_analysable(text) {
            return false;
        }
        let Some(tree) = TreeNode::from_pgn(text) else {
            return false;
        };
        self.take_board(tree, cx);
        self.changed(cx);
        true
    }

    pub(super) fn take_board(&mut self, tree: TreeNode, cx: &mut Context<Self>) {
        self.stop_computer_practice(cx);
        self.navigation += 1;
        self.saver.open();
        self.persist_study(cx);
        self.root = tree;
        self.path.clear();
        self.edits.reset(&self.root, "");
        self.clear_evaluations();
        self.study.clear();
        self.chapter.clear();
        self.study_pgn.clear();
        self.review.origin = None;
        self.review.requests.invalidate();
    }

    pub fn load_line(&mut self, moves: &[String], cx: &mut Context<Self>) {
        let pgn = kchess_domain::pgn::pgn_from_uci(moves);
        if self.load_pgn(&pgn, cx) {
            self.path = self.root.line_end("");
            self.changed(cx);
        }
    }

    pub(super) fn redraw(&mut self, cx: &mut Context<Self>) {
        self.sync_voice(cx);
        if self.notes.filled_for.as_deref() != Some(self.path.as_str()) {
            kchess_ui::with_window(cx, Self::sync_notes);
        }
        let node = self.node();
        let position = position_of(self.root.variant(), &node.fen).unwrap_or_default();
        let last_move = now_square(&node.uci, 0..2).zip(now_square(&node.uci, 2..4));
        let mut state = BoardState::of(
            &position,
            self.orientation,
            Some(position.turn()),
            last_move,
        );
        let dark = cx.global::<Palette>().dark;
        let own_badge = move_glyph(node)
            .and_then(|(glyph, _)| review::glyph_look(&glyph, dark))
            .zip(last_move)
            .map(|((glyph, color), (_, to))| Badge {
                square: to,
                glyph,
                color,
            });
        state.drawn = Some(self.drawn_on_node());
        let marks = self.review_marks(cx);
        let mate = state.badge.take();
        let novelty = self.novelty_badge(last_move);
        state.badge = own_badge
            .or_else(|| {
                marks
                    .get(&self.path)
                    .and_then(|mark| mark.classification)
                    .zip(last_move)
                    .map(|(classification, (_, to))| {
                        let (_, glyph, color) =
                            review::classification_look(classification.as_str(), dark);
                        Badge {
                            square: to,
                            glyph,
                            color,
                        }
                    })
            })
            .or(mate)
            .or(novelty);
        if let Some((badge, hint)) = self.computer_shapes(dark) {
            state.badge = badge.or(state.badge);
            state.arrows = Vec::new();
            state.hint = hint;
            self.board
                .update(cx, |board, cx| board.set_state(state, cx));
            cx.notify();
            return;
        }
        if let Some(practice::PracticeShapes { played, hint }) = self.practice_shapes() {
            state.arrows = played
                .map(|(from, to)| Arrow::brush("red", from, to))
                .into_iter()
                .collect();
            state.hint = hint;
            self.board
                .update(cx, |board, cx| board.set_state(state, cx));
            cx.notify();
            return;
        }
        if let Some(hint) = self.quiz_hint() {
            state.arrows = Vec::new();
            state.drawn = Some(Vec::new());
            state.hint = hint;
            self.board
                .update(cx, |board, cx| board.set_state(state, cx));
            cx.notify();
            return;
        }
        let engine_shown = (Self::engine_on(cx) || self.using_cloud(cx))
            && crate::prefs::get(cx).analysis_arrows.unwrap_or(true)
            && game_over(Some(&position)).is_none();
        let threat = self.threat_position().is_some();
        if engine_shown {
            state.arrows = self
                .lines(cx)
                .iter()
                .enumerate()
                .take(if threat { 1 } else { usize::MAX })
                .filter_map(|(rank, line)| {
                    let uci = line.pv.first()?;
                    let (from, to) = (now_square(uci, 0..2)?, now_square(uci, 2..4)?);
                    Some(if threat {
                        Arrow::brush("red", from, to)
                    } else {
                        Arrow::engine(from, to, rank)
                    })
                })
                .collect();
        }
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }
}
