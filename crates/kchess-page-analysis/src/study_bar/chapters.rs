use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;

use super::StudyBar;
use crate::AnalysisPage;
use crate::name_dialog::NameDialog;
use kchess_contracts::types::{StudyChapter, StudyCommandFields};

impl StudyBar {
    #[doc(hidden)]
    pub fn select_chapter(&mut self, chapter: String, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let study = analysis.read(cx).study_id().to_string();
        let from = analysis.read(cx).chapter_id().to_string();
        if from == chapter {
            return;
        }
        let flushed = analysis.update(cx, |analysis, cx| analysis.flush_study(cx));
        cx.spawn(async move |this, cx| {
            let saved = flushed.await;
            this.update(cx, |this, cx| {
                let still = {
                    let board = analysis.read(cx);
                    board.study_id() == study && board.chapter_id() == from
                };
                if saved.is_err() || !still {
                    return;
                }
                this.chapter_error = analysis
                    .update(cx, |analysis, cx| {
                        analysis.open_study(&study, Some(&chapter), cx)
                    })
                    .err();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn chapter_command(
        &mut self,
        command: StudyCommandFields,
        dialog: Option<Entity<NameDialog>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let study = analysis.read(cx).study_id().to_string();
        let flushed = analysis.update(cx, |analysis, cx| analysis.flush_study(cx));
        let navigation = analysis.read(cx).navigation();
        let library = Self::library(cx);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = async {
                flushed.await?;
                let answer = this
                    .update(cx, |_, cx| library.read(cx).command(command))
                    .map_err(|_| {
                        kchess_contracts::said::Said::from(
                            text::analysis::THE_ANALYSIS_BOARD_CLOSED,
                        )
                    })?;
                answer.await
            }
            .await;
            this.update_in(cx, |this, window, cx| match outcome {
                Ok(result) => {
                    library.update(cx, |library, cx| {
                        library.apply(&result);
                        cx.notify();
                    });
                    let still = analysis.read(cx).navigation() == navigation;
                    if let Some(id) = result.id.as_deref().filter(|_| still) {
                        this.chapter_error = analysis
                            .update(cx, |analysis, cx| analysis.open_study(&study, Some(id), cx))
                            .err();
                    }
                    if dialog.is_some() {
                        window.close_dialog(cx);
                    }
                    cx.notify();
                }
                Err(cause) => match &dialog {
                    Some(dialog) => {
                        dialog.update(cx, |dialog, cx| dialog.fail(text::said(&cause), cx))
                    }
                    None => {
                        this.chapter_error = Some(cause);
                        cx.notify();
                    }
                },
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn add_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bar = cx.entity().downgrade();
        let Some((study, _)) = self.open(cx) else {
            return;
        };
        NameDialog::open(
            text::analysis::ADD_CHAPTER,
            "",
            text::analysis::ADD,
            window,
            cx,
            move |name, dialog, window, cx| {
                let command = StudyCommandFields::AddChapter {
                    id: study.id.clone(),
                    name,
                };
                bar.update(cx, |bar, cx| {
                    bar.chapter_command(command, Some(dialog), window, cx)
                })
                .ok();
            },
        );
    }

    pub(super) fn rename_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((study, chapter)) = self.open(cx) else {
            return;
        };
        let current = study
            .chapter(&chapter)
            .map(|entry| entry.name.clone())
            .unwrap_or_default();
        crate::studies::ask_name(
            text::analysis::RENAME_CHAPTER,
            &current,
            text::analysis::SAVE,
            window,
            cx,
            move |name| StudyCommandFields::RenameChapter {
                id: study.id.clone(),
                chapter_id: chapter.clone(),
                name,
            },
        );
    }

    #[doc(hidden)]
    pub fn duplicate_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((study, chapter)) = self.open(cx) else {
            return;
        };
        let command = StudyCommandFields::DuplicateChapter {
            id: study.id.clone(),
            chapter_id: chapter,
        };
        self.chapter_command(command, None, window, cx);
    }

    pub(super) fn move_chapter(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((study, chapter)) = self.open(cx) else {
            return;
        };
        let ids: Vec<String> = crate::studies::chapter_items(&study)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let Some(index) = ids.iter().position(|id| *id == chapter) else {
            return;
        };
        let Some(to) = index.checked_add_signed(by).filter(|to| *to < ids.len()) else {
            return;
        };
        let command = StudyCommandFields::MoveChapter {
            id: study.id.clone(),
            chapter_id: chapter,
            index: to as u32,
        };
        self.chapter_command(command, None, window, cx);
    }

    pub(super) fn ask_remove_cloud_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((study, chapter)) = self.open(cx) else {
            return;
        };
        let name = study
            .chapter(&chapter)
            .map(|chapter| chapter.name.clone())
            .unwrap_or_default();
        let bar = cx.entity().downgrade();
        crate::widgets::confirm_danger(
            window,
            cx,
            text::analysis::DELETE_THIS_CHAPTER_ON_LICHESS,
            text::analysis::will_be_deleted_from_the_study(&name),
            text::analysis::DELETE,
            move |window, cx| {
                bar.update(cx, |bar, cx| bar.remove_cloud_chapter(window, cx))
                    .ok();
            },
        );
    }

    fn remove_cloud_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let Some((study, chapter)) = self.open(cx) else {
            return;
        };
        let (id, account) = (
            study.id.clone(),
            study.cloud.map(|cloud| cloud.account).unwrap_or_default(),
        );
        let closed = analysis.update(cx, |analysis, cx| analysis.close_study(cx));
        let library = Self::library(cx);
        cx.spawn_in(window, async move |this, cx| {
            if !closed.await {
                this.update(cx, |this, cx| {
                    this.chapter_error = analysis.read(cx).study_failure();
                    cx.notify();
                })
                .ok();
                return;
            }
            let emptied = analysis.read_with(cx, |analysis, _| analysis.empty_board());
            let Ok(deleted) = this.update(cx, |_, cx| {
                cx.global::<crate::core::AppCore>()
                    .request(kchess_contracts::calls::build(|| {
                        Ok(kchess_contracts::calls::DeleteCloudChapter {
                            id: kchess_contracts::check::LibraryId::new(id.clone())?,
                            chapter: kchess_contracts::check::LibraryId::new(chapter.clone())?,
                        })
                    }))
            }) else {
                return;
            };
            let deleted = deleted.await;
            this.update_in(cx, |this, _, cx| {
                let next = match deleted {
                    Ok(kchess_contracts::types::Reply::Done(result)) => {
                        library.update(cx, |library, cx| {
                            library.apply(&result);
                            cx.notify();
                        });
                        result.id
                    }
                    Ok(kchess_contracts::types::Reply::NeedsReconnect) => {
                        this.chapter_error = Some(
                            text::analysis::said::connect_again_to_allow_study_access(&account),
                        );
                        Some(chapter.clone())
                    }
                    Err(cause) => {
                        this.chapter_error =
                            Some(kchess_ui_app::loading::failed("studies", &cause));
                        Some(chapter.clone())
                    }
                };
                let untouched = emptied.is_some() && analysis.read(cx).empty_board() == emptied;
                if untouched {
                    let opened = analysis.update(cx, |analysis, cx| {
                        analysis.open_study(&id, next.as_deref(), cx)
                    });
                    if let Err(cause) = opened {
                        this.chapter_error = Some(cause);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn remove_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let Some((study, chapter)) = self.open(cx) else {
            return;
        };
        let id = study.id;
        let closed = analysis.update(cx, |analysis, cx| analysis.close_study(cx));
        let library = Self::library(cx);
        cx.spawn_in(window, async move |this, cx| {
            if !closed.await {
                this.update(cx, |this, cx| {
                    this.chapter_error = analysis.read(cx).study_failure();
                    cx.notify();
                })
                .ok();
                return;
            }
            let Ok((answer, removed)) = this.update(cx, |_, cx| {
                let library = library.read(cx);
                let removed = library.study(&id).and_then(|study| {
                    let index = study
                        .chapters
                        .iter()
                        .position(|entry| entry.id == chapter)?;
                    Some((index, study.chapters[index].clone()))
                });
                let answer = library.command(StudyCommandFields::RemoveChapter {
                    id: id.clone(),
                    chapter_id: chapter.clone(),
                });
                (answer, removed)
            }) else {
                return;
            };
            let result = answer.await;
            this.update_in(cx, |this, window, cx| {
                let next = match &result {
                    Ok(result) => {
                        library.update(cx, |library, cx| {
                            library.apply(result);
                            cx.notify();
                        });
                        if let Some((index, removed)) = removed.clone() {
                            Self::offer_undo_remove(
                                (&library, &analysis),
                                id.clone(),
                                (index, removed),
                                window,
                                cx,
                            );
                        }
                        result.id.clone()
                    }
                    Err(cause) => {
                        this.chapter_error = Some(cause.clone());
                        Some(chapter.clone())
                    }
                };
                let opened = analysis.update(cx, |analysis, cx| {
                    analysis.open_study(&id, next.as_deref(), cx)
                });
                if let Err(cause) = opened {
                    this.chapter_error = Some(cause);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn offer_undo_remove(
        (library, analysis): (&Entity<crate::studies::StudyLibrary>, &Entity<AnalysisPage>),
        id: String,
        (index, chapter): (usize, StudyChapter),
        window: &mut Window,
        cx: &mut App,
    ) {
        let name = chapter.name.clone();
        let cloud = library
            .read(cx)
            .study(&id)
            .is_some_and(|study| study.cloud.is_some());
        let note = Notice::new().title(text::analysis::deleted(&name));
        let note = if cloud {
            note.message(text::analysis::THE_LICHESS_COPY_IS_UNCHANGED)
        } else {
            note
        };
        let (library, analysis) = (library.clone(), analysis.clone());
        window.push_notice(
            note.action(
                "undo-delete-chapter",
                text::analysis::UNDO.as_str(),
                move |window, cx| {
                    let answer = library
                        .read(cx)
                        .command(StudyCommandFields::RestoreChapter {
                            id: id.clone(),
                            chapter: chapter.clone(),
                            index: index as u32,
                        });
                    let (library, analysis, id) = (library.clone(), analysis.clone(), id.clone());
                    window
                        .spawn(cx, async move |cx| {
                            let result = answer.await;
                            cx.update(|window, cx| match result {
                                Ok(result) => {
                                    library.update(cx, |library, cx| {
                                        library.apply(&result);
                                        cx.notify();
                                    });
                                    let chapter = result.id.clone();
                                    let opened = analysis.update(cx, |analysis, cx| {
                                        analysis.open_study(&id, chapter.as_deref(), cx)
                                    });
                                    if let Err(cause) = opened {
                                        kchess_ui_app::notifications::error(
                                            None,
                                            text::said(&cause),
                                            window,
                                            cx,
                                        );
                                    }
                                }
                                Err(cause) => kchess_ui_app::notifications::error(
                                    None,
                                    text::said(&cause),
                                    window,
                                    cx,
                                ),
                            })
                            .ok();
                        })
                        .detach();
                },
            ),
            cx,
        );
    }
}
