use super::{AnalysisPage, CONFLICT, edits};
use crate::core::AppCore;
use crate::game::session::{SAVE_DELAY, SessionSaver};
use crate::game::tree::TreeNode;
use crate::game::tree::TreePgn as _;
use crate::studies::StudyHandle;
use gpui_kit::*;
use kchess_contracts::types::AnalysisSession;
use kchess_contracts::{Level, calls};

impl AnalysisPage {
    pub(super) fn clear_evaluations(&mut self) {
        self.engine.forget();
        self.search.update = None;
    }

    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        let typing = self.typing_comment.take();
        self.edits.track(&self.root, &self.path, typing);
        self.reveal_move.set(true);
        self.follow_game(cx);
        self.schedule_save(cx);
    }

    pub(super) fn follow_game(&mut self, cx: &mut Context<Self>) {
        self.follow_review(cx);
        self.check_practice(cx);
        self.check_quiz(cx);
        self.check_computer_practice(cx);
        self.redraw(cx);
        self.analyse(cx);
        self.ask_cloud(cx);
        self.find_novelty(cx);
        self.ask_what_people_play(cx);
    }

    pub(super) fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if !self.study.is_empty() {
            self.study_save.restart(SAVE_DELAY, cx, |this, cx| {
                this.persist_study(cx);
            });
        }
        SessionSaver::changed(self, cx);
    }

    pub(super) fn reopen(&mut self, session: &AnalysisSession, cx: &mut Context<Self>) {
        let root = TreeNode::from_pgn(&session.pgn).unwrap_or_else(|| TreeNode::new(None));
        self.path = root.existing_path(&session.path);
        self.root = root;
        self.orientation = session.orientation;
        let library = cx.global::<StudyHandle>().0.clone();
        let saved_study = session.study.as_str();
        let linked = library.read(cx).study(saved_study).cloned();
        let linked_pgn = linked.as_ref().map(|study| {
            study
                .chapter(&session.chapter)
                .map_or_else(|| study.pgn.clone(), |chapter| chapter.pgn.clone())
        });
        let conflict = linked_pgn
            .as_deref()
            .and_then(TreeNode::from_pgn)
            .is_some_and(|tree| tree.pgn_text() != self.root.pgn_text());
        self.study = if conflict || linked.is_none() {
            String::new()
        } else {
            saved_study.to_string()
        };
        self.chapter = Some(session.chapter.clone())
            .filter(|chapter| !chapter.is_empty())
            .or_else(|| {
                linked
                    .as_ref()
                    .and_then(|study| Some(study.chapters.first()?.id.clone()))
            })
            .unwrap_or_default();
        self.study_pgn = if self.study.is_empty() {
            String::new()
        } else {
            linked_pgn.unwrap_or_default()
        };
        if !self.study.is_empty() {
            library.read(cx).track(&self.study, &self.chapter);
        }
        self.study_error = conflict.then(|| CONFLICT.into());
        self.edits = edits::Edits::new(&self.root, &self.path);
        self.clear_evaluations();
    }

    pub(super) fn read_mistakes(&mut self, cx: &mut Context<Self>) {
        let turn = self.review.mistake_answers.start();
        let read = cx.global::<AppCore>().lookup(calls::Mistakes {});
        let task = cx.spawn(async move |this, cx| {
            let read = read.await;
            this.update(cx, |this, cx| match read {
                Ok(mistakes) if this.review.mistake_answers.is_current(turn) => {
                    this.review.mistakes = mistakes;
                    cx.notify();
                }
                Ok(_) => {}
                Err(cause) => crate::log::write(
                    Level::Warn,
                    "library",
                    &format!("Reading the mistakes to practise failed: {}", cause.message),
                ),
            })
            .ok();
        });
        self.review.mistake_answers.hold(task);
    }
}
