use super::*;
use crate::game::tree::TreePgn as _;
use kchess_contracts::CoreError;
use kchess_contracts::types::{StudyCommandFields, StudyCommandResult};
use kchess_ui::text;

pub(crate) enum Settled<T> {
    Saved(T),
    Moved,
    Kept,
}

impl AnalysisPage {
    pub(super) fn persist_study(&mut self, cx: &mut Context<Self>) -> Option<StudySave> {
        self.study_save.cancel();
        if self.study.is_empty() {
            return None;
        }
        let library = cx.global::<StudyHandle>().0.clone();
        let name = library.read(cx).study(&self.study)?.name.clone();
        let text = self.root.pgn_text();
        if text == self.study_pgn {
            return None;
        }
        let previous = std::mem::replace(&mut self.study_pgn, text.clone());
        let (study, chapter) = (self.study.clone(), self.chapter.clone());
        let command = library.read(cx).command_answer(StudyCommandFields::Save {
            name,
            pgn: text.clone(),
            id: Some(self.study.clone()),
            chapter_id: Some(self.chapter.clone()),
        });
        let answer = (Box::pin(command) as std::pin::Pin<Box<dyn Future<Output = _>>>).shared();
        let outcome = answer.clone();
        self.study_writes += 1;
        let write = self.study_writes;
        self.study_writing = Some((write, answer.clone()));
        cx.spawn(async move |this, cx| {
            let result: Result<StudyCommandResult, CoreError> = outcome.await;
            this.update(cx, |this, cx| {
                if this
                    .study_writing
                    .as_ref()
                    .is_some_and(|(known, _)| *known == write)
                {
                    this.study_writing = None;
                }
                match result {
                    Ok(_) => this.study_error = None,
                    Err(cause)
                        if crate::studies::is_stale(&cause)
                            && this.study == study
                            && this.chapter == chapter =>
                    {
                        this.keep_stale_copy();
                    }
                    Err(cause) if this.study == study && this.chapter == chapter => {
                        if this.study_pgn == text {
                            this.study_pgn = if cause.may_have_been_done() {
                                String::new()
                            } else {
                                previous
                            };
                        }
                        this.study_error = Some(crate::loading::failed("study", &cause));
                    }
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        Some(answer)
    }

    fn keep_stale_copy(&mut self) {
        self.study.clear();
        self.chapter.clear();
        self.study_pgn.clear();
        self.study_error = Some(STALE_COPY.into());
    }

    fn pending_write(&mut self, cx: &mut Context<Self>) -> Option<StudySave> {
        self.persist_study(cx)
            .or_else(|| self.study_writing.as_ref().map(|(_, save)| save.clone()))
    }

    pub(crate) fn study_writes_pending(&self) -> bool {
        self.unsaved_study_edits() || self.study_writing.is_some()
    }

    pub(crate) fn flush_study(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl Future<Output = Result<(), Said>> + 'static + use<> {
        let save = self.pending_write(cx);
        async move {
            match save {
                Some(save) => save.await.map(|_| ()).map_err(|cause| cause.said),
                None => Ok(()),
            }
        }
    }

    pub(crate) fn settle_study<T: 'static>(
        &mut self,
        cx: &mut Context<Self>,
        saved: impl FnOnce(&mut Self, &mut Context<Self>) -> T + 'static,
    ) -> Task<Settled<T>> {
        use std::ops::ControlFlow::{Break, Continue};
        let mut write = self.pending_write(cx);
        let navigation = self.navigation;
        let mut saved = Some(saved);
        cx.spawn(async move |this, cx| {
            loop {
                let written = match write {
                    Some(write) => write.await.map(|_| ()),
                    None => Ok(()),
                };
                let next = this.update(cx, |this, cx| match written {
                    _ if this.navigation != navigation => Break(Settled::Moved),
                    Ok(()) if this.root.pgn_text() != this.study_pgn => {
                        let again = this.pending_write(cx);
                        if this.root.pgn_text() == this.study_pgn {
                            Continue(again)
                        } else {
                            cx.notify();
                            Break(Settled::Kept)
                        }
                    }
                    Ok(()) => match saved.take() {
                        Some(saved) => Break(Settled::Saved(saved(this, cx))),
                        None => Break(Settled::Kept),
                    },
                    Err(cause) if crate::studies::is_stale(&cause) => {
                        if !this.study.is_empty() {
                            this.keep_stale_copy();
                        }
                        cx.notify();
                        Break(Settled::Kept)
                    }
                    Err(cause) => {
                        this.study_error = Some(cause.said);
                        cx.notify();
                        Break(Settled::Kept)
                    }
                });
                match next {
                    Ok(Continue(again)) => write = again,
                    Ok(Break(settled)) => return settled,
                    Err(_) => return Settled::Kept,
                }
            }
        })
    }

    pub(crate) fn open_study(
        &mut self,
        id: &str,
        chapter: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), Said> {
        let library = cx.global::<StudyHandle>().0.clone();
        let opened = library.read(cx).study(id).and_then(|study| {
            chapter
                .and_then(|chapter| study.chapter(chapter))
                .or_else(|| study.chapters.first())
                .cloned()
        });
        let tree = opened
            .as_ref()
            .and_then(|chapter| TreeNode::from_pgn(&chapter.pgn));
        let (Some(opened), Some(tree)) = (opened, tree) else {
            return Err(text::analysis::THIS_STUDY_COULD_NOT_BE_OPENED.into());
        };
        self.take_board(tree, cx);
        self.study = id.to_string();
        self.chapter = opened.id;
        library.read(cx).track(&self.study, &self.chapter);
        self.study_pgn = self.root.pgn_text();
        self.study_error = None;
        self.changed(cx);
        Ok(())
    }

    pub(crate) fn save_as_study(
        &mut self,
        name: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<String, Said>> {
        self.persist_study(cx);
        self.navigation += 1;
        let navigation = self.navigation;
        let text = self.root.pgn_text();
        let library = cx.global::<StudyHandle>().0.clone();
        let answer = library.read(cx).command(StudyCommandFields::Save {
            name,
            pgn: text.clone(),
            id: None,
            chapter_id: None,
        });
        cx.spawn(async move |this, cx| {
            let result = answer.await?;
            let id = result
                .id
                .clone()
                .ok_or(text::analysis::THE_STUDY_COULD_NOT_BE_SAVED)?;
            this.update(cx, |this, cx| {
                library.update(cx, |library, cx| {
                    library.apply(&result);
                    cx.notify();
                });
                if this.navigation != navigation {
                    return Ok(id.clone());
                }
                let chapter = library
                    .read(cx)
                    .study(&id)
                    .and_then(|study| Some(study.chapters.first()?.id.clone()));
                let Some(chapter) = chapter else {
                    return Err(text::analysis::THE_SAVED_STUDY_HAS_NO_CHAPTER.into());
                };
                this.study = id.clone();
                this.chapter = chapter;
                this.study_pgn = text;
                this.study_error = None;
                this.schedule_save(cx);
                cx.notify();
                Ok(id)
            })
            .map_err(|_| Said::from(text::analysis::THE_ANALYSIS_BOARD_CLOSED))?
        })
    }

    #[doc(hidden)]
    pub fn close_study(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        let settled = self.settle_study(cx, |this, cx| {
            this.study.clear();
            this.chapter.clear();
            this.study_pgn.clear();
            this.load(None, cx);
        });
        cx.spawn(async move |_, _| match settled.await {
            Settled::Saved(()) | Settled::Moved => true,
            Settled::Kept => false,
        })
    }

    pub(crate) fn empty_board(&self) -> Option<(u64, String)> {
        (self.study.is_empty() && self.root.children.is_empty())
            .then(|| (self.navigation, self.root.pgn_text()))
    }

    pub(crate) fn relink(
        &mut self,
        id: String,
        chapter: String,
        navigation: u64,
        cx: &mut Context<Self>,
    ) {
        if self.navigation == navigation && self.study.is_empty() {
            cx.global::<StudyHandle>().0.read(cx).track(&id, &chapter);
            self.study = id;
            self.chapter = chapter;
            self.schedule_save(cx);
            cx.notify();
        }
    }
}
