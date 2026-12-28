use super::lines::*;
use super::{
    EXTRA_PLIES, FIRST_REPLY, Feedback, Kind, LOOKUP_BUDGET, NEXT_LINE, REPLY, Repertoire,
    RepertoireAction, expected_text,
};
use crate::board::{Arrow, BoardState};
use crate::core::AppCore;
use crate::game::tree::{TreeNode, child_path};
use crate::voice::moves::{Offer, Said, Turn, offered_grammar};
use gpui_kit::*;
use kchess_contracts::check::{Fen, RepertoireKey, RepertoireLine};
use kchess_contracts::types::{Keyed, LookupOptions, PositionLookupKind};
use kchess_contracts::{Level, calls};
use kchess_domain::training::openings::{self, ExplorerMove};
use kchess_domain::training::repetition;
use kchess_domain::voice::PuzzleCommand;
use kchess_games::random_unit;
use kchess_ui::text;
use std::collections::VecDeque;
use std::time::Duration;

impl Repertoire {
    pub(super) fn rebuild(&mut self, cx: &mut Context<Self>) {
        self.built_for = Some(Self::choices(cx));
        if Self::drills_opening(cx) {
            let wanted = (Self::opening(cx), Self::color(cx));
            if self.drill_for.as_ref() != Some(&wanted) {
                self.drill_for = Some(wanted);
                self.build_drill(cx);
            }
        } else {
            self.drill_for = None;
            self.drill_task = None;
            self.drill = None;
            self.preparing = false;
            self.roots = match self.chapter(cx) {
                Some(chapter) => study_roots(std::slice::from_ref(chapter)),
                None => self
                    .study(cx)
                    .map(|study| study_roots(&study.chapters))
                    .unwrap_or_default(),
            };
        }
        self.start_line(cx);
    }

    fn build_drill(&mut self, cx: &mut Context<Self>) {
        self.drill = None;
        self.note.clear();
        let Some(opening) = Self::opening(cx) else {
            self.roots = std::iter::empty().collect();
            self.preparing = false;
            self.drill_task = None;
            return;
        };
        let color = Self::color(cx);
        let mut root = TreeNode::new(None);
        let mut line = String::new();
        for uci in &opening.moves {
            match root.add_move(&line, uci) {
                Some(next) => line = next,
                None => break,
            }
        }
        self.preparing = true;
        self.roots = std::iter::once(root.clone()).collect();
        let core = cx.global::<AppCore>().clone();
        self.drill_task = Some(cx.spawn(async move |this, cx| {
            let mut queue = VecDeque::from([(line.clone(), 0)]);
            let mut note = String::new();
            for _ in 0..LOOKUP_BUDGET {
                let Some((path, depth)) = queue.pop_front() else {
                    break;
                };
                let fen = root.node_at(&path).fen.clone();
                let found = core
                    .request(calls::build(|| {
                        Ok(calls::PositionLookup {
                            kind: PositionLookupKind::Opening,
                            fen: Fen::new(fen.clone())?,
                            options: Some(LookupOptions::default()),
                        })
                    }))
                    .await;
                let moves = match found {
                    Ok(found) => found.saved.moves,
                    Err(cause) => {
                        crate::log::write(
                            Level::Warn,
                            "opening-drill",
                            &format!("Looking up popular replies failed: {}", cause.message),
                        );
                        note = if path == line {
                            text::practice::only_the_named_line(&cause.message)
                        } else {
                            text::practice::some_popular_replies_are_missing(&cause.message)
                        };
                        break;
                    }
                };
                let count = |n: Option<i64>| n.unwrap_or_default() as f64;
                let counts: Vec<ExplorerMove> = moves
                    .into_iter()
                    .map(|found| ExplorerMove {
                        white: count(found.white),
                        draws: count(found.draws),
                        black: count(found.black),
                        uci: found.uci,
                    })
                    .collect();
                let yours = kchess_domain::rules::fen_turn(&fen) == color;
                let replies = openings::opening_replies(&counts, yours);
                for uci in replies {
                    if let Some(child) = root.add_move(&path, &uci)
                        && depth + 1 < EXTRA_PLIES
                    {
                        queue.push_back((child, depth + 1));
                    }
                }
            }
            this.update(cx, |this, cx| {
                let waiting = this.node().is_some_and(|node| node.children.is_empty());
                this.drill = Some(root);
                this.note = note;
                this.preparing = false;
                this.roots = this.drill.clone().into_iter().collect();
                this.go_on_with_popular_replies(waiting, cx);
            })
            .ok();
        }));
    }

    fn go_on_with_popular_replies(&mut self, waiting: bool, cx: &mut Context<Self>) {
        if self.at.is_none() {
            return self.start_line(cx);
        }
        self.target = self.due_line(cx).map(|(_, path)| path);
        if self.feedback.is_none() {
            self.feedback = Some(self.line_started());
        }
        if waiting {
            self.reply = None;
            if self.node().is_none_or(|node| node.children.is_empty()) {
                self.finish_line(cx);
            } else if !self.your_turn(cx) {
                self.after(REPLY, Self::opponent_move, cx);
            }
            self.redraw(cx);
        }
        cx.notify();
    }

    pub(super) fn node(&self) -> Option<&TreeNode> {
        let (root, path) = self.at.as_ref()?;
        Some(self.roots.get(*root)?.node_at(path))
    }

    pub(super) fn your_turn(&self, cx: &App) -> bool {
        self.node()
            .is_some_and(|node| to_play(node, Self::color(cx)))
    }

    fn after(
        &mut self,
        delay: Duration,
        step: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        self.reply = Some(kchess_ui_app::timer::after(delay, cx, step));
    }

    fn lines(&self) -> Vec<(usize, String, String)> {
        self.roots
            .iter()
            .enumerate()
            .flat_map(|(index, root)| {
                leaves(root).into_iter().map(move |path| {
                    let id = line_id(root, &path);
                    (index, path, id)
                })
            })
            .collect()
    }

    fn cards(&self, cx: &App) -> Option<&Keyed<repetition::Card>> {
        if self.preparing {
            return None;
        }
        self.schedule.get(&self.miss_key(cx))
    }

    pub(super) fn summary(&self, cx: &App) -> repetition::Summary {
        let lines = self.lines();
        let table = self.cards(cx);
        repetition::summary(
            lines.iter().map(|(_, _, id)| id.as_str()),
            table,
            kchess_games::now_ms() as f64,
        )
    }

    pub(super) fn due_line(&self, cx: &App) -> Option<(usize, String)> {
        let lines = self.lines();
        let ids: Vec<&str> = lines.iter().map(|(_, _, id)| id.as_str()).collect();
        let table = self.cards(cx);
        let index = repetition::most_overdue(&ids, table, kchess_games::now_ms() as f64)?;
        let (root, path, _) = lines.into_iter().nth(index)?;
        Some((root, path))
    }

    pub(super) fn review_due(&mut self, cx: &mut Context<Self>) {
        self.reviewing = true;
        self.start_line(cx);
    }

    pub(super) fn start_line(&mut self, cx: &mut Context<Self>) {
        self.reply = None;
        self.hint.clear();
        self.line_missed = false;
        self.target = None;
        self.reviewing &= !self.preparing;
        let due = self.due_line(cx);
        if due.is_none() && self.reviewing {
            self.reviewing = false;
            self.feedback = Some(Feedback {
                kind: Kind::Done,
                text: text::practice::DUE_LINES_REVIEWED.into(),
                detail: None,
            });
            self.redraw(cx);
            return;
        }
        self.at = match due {
            Some((root, path)) => {
                self.target = Some(path);
                Some((root, String::new()))
            }
            None => {
                let table = self.misses.get(&self.miss_key(cx));
                let roots: Vec<&TreeNode> = self.roots.iter().collect();
                crate::game::drawn(random_unit())
                    .and_then(|draw| pick_weak(&roots, table, draw))
                    .map(|index| (index, String::new()))
            }
        };
        if self.at.is_some() {
            self.feedback = (!self.preparing).then(|| self.line_started());
            if !self.your_turn(cx) {
                self.after(FIRST_REPLY, Self::opponent_move, cx);
            }
        }
        self.redraw(cx);
    }

    fn line_started(&self) -> Feedback {
        Feedback {
            kind: Kind::Info,
            text: if self.target.is_some() {
                text::practice::LINE_DUE_FOR_REVIEW.into()
            } else {
                text::practice::NEW_LINE.into()
            },
            detail: None,
        }
    }

    fn opponent_move(&mut self, cx: &mut Context<Self>) {
        let Some((root, path)) = self.at.clone() else {
            return;
        };
        let table = self.misses.get(&self.miss_key(cx)).cloned();
        let node = self.roots[root].node_at(&path);
        let children: Vec<&TreeNode> = node.children.iter().collect();
        let on_target = self.target.as_ref().and_then(|target| {
            children
                .iter()
                .position(|child| leads_to(&child_path(&path, &child.uci), target))
        });
        let Some(next) = on_target
            .or_else(|| {
                crate::game::drawn(random_unit())
                    .and_then(|draw| pick_weak(&children, table.as_ref(), draw))
            })
            .map(|index| children[index])
        else {
            return self.finish_line(cx);
        };
        let (uci, san, last) = (next.uci.clone(), next.san.clone(), next.children.is_empty());
        self.at = Some((root, child_path(&path, &uci)));
        crate::sound::move_sound(&san, crate::sound::By::Opponent, cx);
        if last {
            self.finish_line(cx);
        }
        self.redraw(cx);
    }

    fn finish_line(&mut self, cx: &mut Context<Self>) {
        if self.preparing {
            return;
        }
        self.lines += 1;
        self.review_line(cx);
        self.feedback = Some(Feedback {
            kind: Kind::Done,
            text: text::practice::END_OF_THIS_LINE.into(),
            detail: Some(text::practice::NEXT_ONE_IN_A_MOMENT.into()),
        });
        self.after(NEXT_LINE, Self::start_line, cx);
        self.redraw(cx);
    }

    pub(super) fn play(&mut self, uci: &str, cx: &mut Context<Self>) {
        let Some((root, path)) = self.at.clone() else {
            self.board.update(cx, |board, cx| board.undo_move(cx));
            return;
        };
        if !self.your_turn(cx) {
            self.redraw(cx);
            return;
        }
        let node = self.roots[root].node_at(&path);
        let found = node
            .children
            .iter()
            .find(|child| child.uci == uci || same_move_at(&node.fen, &child.uci, uci))
            .map(|child| {
                (
                    child.uci.clone(),
                    child.san.clone(),
                    child.children.is_empty(),
                )
            });
        let Some((uci, san, last)) = found else {
            self.wrong += 1;
            self.line_missed = true;
            let fen = node.fen.clone();
            let expected: Vec<&str> = node
                .children
                .iter()
                .map(|child| child.san.as_str())
                .collect();
            self.feedback = Some(Feedback {
                kind: Kind::Wrong,
                text: text::practice::NOT_IN_YOUR_REPERTOIRE.into(),
                detail: Some(expected_text(&expected)),
            });
            self.hint = Self::arrows(node, Arrow::solution);
            self.record_miss(fen, cx);
            self.redraw(cx);
            self.board.update(cx, |board, cx| board.undo_move(cx));
            return;
        };
        self.correct += 1;
        self.hint.clear();
        self.at = Some((root, child_path(&path, &uci)));
        crate::sound::move_sound(&san, crate::sound::By::Player, cx);
        self.feedback = Some(Feedback {
            kind: Kind::Ok,
            text: format!("{san} ✓"),
            detail: None,
        });
        if last {
            self.finish_line(cx);
        } else {
            self.after(REPLY, Self::opponent_move, cx);
        }
        self.redraw(cx);
    }

    pub(super) fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(node) = self.node() else {
            return;
        };
        let setup = kchess_domain::variant::Setup::standard_at(&node.fen);
        if let Some(uci) = self.move_box.take_at(&setup, window, cx) {
            self.play(&uci, cx);
        }
    }

    pub(super) fn voice_offers(&self, cx: &App) -> Vec<Offer> {
        let actions = self.actions(cx);
        let show = actions.contains(&RepertoireAction::ShowMove);
        let restart = actions.contains(&RepertoireAction::Restart);
        [PuzzleCommand::ShowMove, PuzzleCommand::Hint]
            .map(|command| {
                Offer::new(
                    command,
                    show,
                    text::practice::MOVE_SHOWN.as_str(),
                    text::practice::NO_MOVE_TO_SHOW_NOW.as_str(),
                )
            })
            .into_iter()
            .chain(
                [PuzzleCommand::RestartLine, PuzzleCommand::Retry].map(|command| {
                    Offer::new(
                        command,
                        restart,
                        text::practice::LINE_RESTARTED.as_str(),
                        text::practice::NOTHING_TO_RESTART.as_str(),
                    )
                }),
            )
            .collect()
    }

    fn sync_voice(&mut self, cx: &mut Context<Self>) {
        let context = self
            .at
            .as_ref()
            .map(|(root, path)| format!("{root}:{path}"))
            .unwrap_or_default();
        let grammar = offered_grammar(&self.voice_offers(cx));
        let listening = self.your_turn(cx);
        self.voice.sync(&context, None, grammar, listening, cx);
    }

    pub(super) fn voice_heard(&mut self, event: &crate::voice::VoiceEvent, cx: &mut Context<Self>) {
        let fen = self.node().map(|node| node.fen.clone()).unwrap_or_default();
        let setup = kchess_domain::variant::Setup::standard_at(fen);
        let turn = Turn {
            taking: self.your_turn(cx),
            idle: None,
            immediate: false,
        };
        let offers = self.voice_offers(cx);
        let Some(said) = self.voice.hear_offered(event, &setup, turn, &offers, cx) else {
            return;
        };
        match said {
            Said::Play(uci) => self.play(&uci, cx),
            Said::Command(PuzzleCommand::ShowMove | PuzzleCommand::Hint) => self.show_answer(cx),
            Said::Command(PuzzleCommand::RestartLine | PuzzleCommand::Retry) => {
                self.reviewing = false;
                self.start_line(cx)
            }
            Said::Command(PuzzleCommand::Next | PuzzleCommand::Back) | Said::Nothing => {}
        }
        cx.notify();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hint_shown(&self) -> usize {
        self.hint.len()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hear(&mut self, text: &str, cx: &mut Context<Self>) {
        let heard = self.voice.control.hear_clearly(text);
        self.voice_heard(&heard, cx);
    }

    fn arrows(
        node: &TreeNode,
        brush: fn(shakmaty::Square, shakmaty::Square) -> Arrow,
    ) -> Vec<Arrow> {
        node.children
            .iter()
            .filter_map(|child| {
                Some(brush(
                    child.uci.get(0..2)?.parse().ok()?,
                    child.uci.get(2..4)?.parse().ok()?,
                ))
            })
            .collect()
    }

    pub(crate) fn actions(&self, cx: &App) -> Vec<RepertoireAction> {
        if self.studies.is_empty() && Self::opening(cx).is_none() {
            return Vec::new();
        }
        let mut actions = Vec::new();
        if self.your_turn(cx) {
            actions.push(RepertoireAction::ShowMove);
        }
        actions.push(RepertoireAction::Restart);
        if self.summary(cx).due > 0 {
            actions.push(RepertoireAction::Review);
        }
        if self.has_misses(cx) {
            actions.push(RepertoireAction::Forget);
        }
        if Self::drills_opening(cx) && self.drill.is_some() && !self.saving {
            actions.push(RepertoireAction::Save);
        }
        actions
    }

    pub(crate) fn act(
        &mut self,
        action: RepertoireAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            RepertoireAction::ShowMove => self.show_answer(cx),
            RepertoireAction::Restart => {
                self.reviewing = false;
                self.start_line(cx)
            }
            RepertoireAction::Review => self.review_due(cx),
            RepertoireAction::Forget => self.clear_misses(window, cx),
            RepertoireAction::Save => self.save_opening(window, cx),
        }
    }

    pub(super) fn show_answer(&mut self, cx: &mut Context<Self>) {
        if !self.your_turn(cx) {
            return;
        }
        if let Some(node) = self.node() {
            self.hint = Self::arrows(node, Arrow::hint);
            self.line_missed = true;
        }
        self.redraw(cx);
    }

    fn review_line(&mut self, cx: &mut Context<Self>) {
        let Some((root, path)) = self.at.clone() else {
            return;
        };
        let Some(tree) = self.roots.get(root) else {
            return;
        };
        if path.is_empty() {
            return;
        }
        let (key, line, correct) = (self.miss_key(cx), line_id(tree, &path), !self.line_missed);
        let mut schedule = self.schedule.clone();
        if let Err(cause) = repetition::record(
            &mut schedule,
            &key,
            &line,
            correct,
            kchess_games::now_ms() as f64,
        ) {
            crate::log::write(
                Level::Warn,
                "repertoire",
                &format!("Scheduling a line failed: {cause}"),
            );
            return;
        }
        self.schedule = schedule;
        let turn = self.misses_read.start();
        let saved = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::ReviewRepertoireLine {
                key: RepertoireKey::new(key)?,
                line: RepertoireLine::new(line)?,
                correct,
            })
        }));
        cx.spawn(async move |this, cx| match saved.await {
            Ok(schedule) => {
                this.update(cx, |this, cx| {
                    if !this.misses_read.is_current(turn) {
                        return;
                    }
                    this.schedule = schedule;
                    cx.notify();
                })
                .ok();
            }
            Err(cause) => crate::log::write(
                Level::Warn,
                "repertoire",
                &format!("Saving a line's review failed: {}", cause.message),
            ),
        })
        .detach();
    }

    pub(super) fn redraw(&mut self, cx: &mut Context<Self>) {
        self.sync_voice(cx);
        let color = Self::color(cx);
        let state = self.node().map(|node| {
            let position = kchess_domain::rules::setup_start(
                kchess_domain::variant::Variant::Standard,
                &node.fen,
            )
            .unwrap_or_default();
            let last = node
                .uci
                .get(0..2)
                .zip(node.uci.get(2..4))
                .and_then(|(from, to)| Some((from.parse().ok()?, to.parse().ok()?)));
            let active = to_play(node, color);
            let mut state = BoardState::of(&position, color, active.then_some(color), last);
            state.arrows = self.hint.clone();
            state.blindfold = crate::settings::frontend(cx).blindfold;
            state
        });
        if let Some(state) = state {
            self.board
                .update(cx, |board, cx| board.set_state(state, cx));
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
