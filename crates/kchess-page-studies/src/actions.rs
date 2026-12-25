use super::*;
use kchess_ui_board::game_pdf::{Chapter, Document};

impl StudiesPage {
    pub(super) fn run(
        command: StudyCommandFields,
        window: &mut Window,
        cx: &mut App,
        then: impl FnOnce(StudyCommandResult, &mut Window, &mut App) + 'static,
    ) {
        let library = Self::library(cx);
        let answer = library.read(cx).command(command);
        window
            .spawn(cx, async move |cx| {
                let result = answer.await;
                cx.update(|window, cx| match result {
                    Ok(result) => {
                        library.update(cx, |library, cx| {
                            library.apply(&result);
                            cx.notify();
                        });
                        then(result, window, cx);
                    }
                    Err(cause) => {
                        kchess_ui_app::notifications::error(None, text::said(&cause), window, cx)
                    }
                })
                .ok();
            })
            .detach();
    }

    pub(super) fn rename(study: &Study, window: &mut Window, cx: &mut App) {
        let id = study.id.clone();
        ask_name(
            text::studies::RENAME_STUDY,
            &study.name,
            text::studies::RENAME,
            window,
            cx,
            move |name| StudyCommandFields::Rename {
                id: id.clone(),
                name,
            },
        );
    }

    pub(super) fn remove(id: String, window: &mut Window, cx: &mut App) {
        Self::run(
            StudyCommandFields::Remove { id },
            window,
            cx,
            |result, window, cx| {
                let Some(removed) = result.removed else {
                    return;
                };
                let name = removed.name.clone();
                window.push_notice(
                    widgets::action_notification(
                        Notice::new().title(text::studies::deleted(&name)),
                        "undo-delete",
                        text::studies::UNDO.as_str(),
                        move |window, cx| {
                            Self::run(
                                StudyCommandFields::Restore {
                                    study: removed.clone(),
                                },
                                window,
                                cx,
                                |_, _, _| {},
                            );
                        },
                    ),
                    cx,
                );
            },
        );
    }

    pub(super) fn copy_pgn(study: &Study, window: &mut Window, cx: &mut App) {
        cx.write_to_clipboard(ClipboardItem::new_string(document_pgn(study)));
        window.push_notice(text::studies::PGN_COPIED, cx);
    }

    fn file_name(study: &Study, extension: &str) -> String {
        let name = crate::export::file_name(&study.name);
        let name = match name.trim() {
            "" => "study",
            name => name,
        };
        format!("{name}.{extension}")
    }

    pub(super) fn save_pgn(study: &Study, window: &mut Window, cx: &mut App) {
        let pgn = document_pgn(study).into_bytes();
        Self::save(
            Self::file_name(study, "pgn"),
            Task::ready(Ok(pgn)),
            text::studies::PGN_SAVED,
            text::studies::COULD_NOT_SAVE_THE_PGN,
            window,
            cx,
        );
    }

    pub(super) fn save_pdf(study: &Study, window: &mut Window, cx: &mut App) {
        let document = Document {
            title: study.name.clone(),
            on_the_first_page: true,
            chapters: study
                .chapters
                .iter()
                .map(|chapter| Chapter {
                    name: Some(chapter.name.clone()),
                    pgn: chapter.pgn.clone(),
                })
                .collect(),
            orientation: shakmaty::Color::White,
        };
        let made = cx.background_spawn(async move { document.pdf() });
        Self::save(
            Self::file_name(study, "pdf"),
            made,
            text::studies::PDF_SAVED,
            text::studies::COULD_NOT_SAVE_THE_PDF,
            window,
            cx,
        );
    }

    fn save(
        name: String,
        made: Task<Result<Vec<u8>, String>>,
        saved_as: text::Message,
        could_not: text::Message,
        window: &mut Window,
        cx: &mut App,
    ) {
        window
            .spawn(cx, async move |cx| {
                let saved = match made.await {
                    Ok(data) => {
                        let saving = cx.update(|_, cx| crate::export::save_bytes(&name, data, cx));
                        match saving {
                            Ok(saving) => saving.await,
                            Err(_) => None,
                        }
                    }
                    Err(cause) => Some(Err(cause)),
                };
                let Some(saved) = saved else {
                    return;
                };
                cx.update(|window, cx| match saved {
                    Ok(path) => window.push_notice(crate::export::saved_notice(saved_as, path), cx),
                    Err(cause) => kchess_ui_app::notifications::error(
                        Some(could_not.as_str()),
                        cause,
                        window,
                        cx,
                    ),
                })
                .ok();
            })
            .detach();
    }

    pub(super) fn upload(
        &mut self,
        id: String,
        copy: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(account) = crate::accounts::handle(cx).read(cx).active(cx) else {
            window.push_notice(
                Notice::warning(text::studies::CONNECT_LICHESS_TO_UPLOAD_A_STUDY),
                cx,
            );
            return;
        };
        if self.uploading.is_some() {
            return;
        }
        let library = Self::library(cx);
        let Some(study) = library.read(cx).study(&id).cloned() else {
            return;
        };
        if let Some(cloud) = updated_study(&study, copy)
            .filter(|cloud| !cloud.account.eq_ignore_ascii_case(&account))
        {
            let cloud_account = &cloud.account;
            window.push_notice(
                Notice::warning(text::studies::switch_to_to_upload_changes_to(cloud_account)),
                cx,
            );
            return;
        }
        self.uploading = Some(id.clone());
        cx.notify();
        let flushed = kchess_ui_board::analysis::save_study(window, cx);
        let core = cx.global::<AppCore>().clone();
        cx.spawn_in(window, async move |this, cx| {
            let outcome: Result<(), String> = async {
                if let Some(flushed) = flushed {
                    flushed.await.map_err(|cause| text::said(&cause))?;
                }
                let study = this
                    .update(cx, |_, cx| library.read(cx).study(&id).cloned())
                    .ok()
                    .flatten()
                    .ok_or(text::studies::THE_STUDY_IS_GONE)?;
                let uploaded: Vec<String> = study
                    .chapters
                    .iter()
                    .map(|chapter| chapter.id.clone())
                    .collect();
                let (remote, chapters, unfinished) =
                    push_to_lichess(&core, &study, &account, copy).await?;
                let baseline = chapters
                    .iter()
                    .map(|chapter| chapter.pgn.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n");
                let marked = this
                    .update(cx, |_, cx| {
                        library.read(cx).command(StudyCommandFields::MarkCloud {
                            id: id.clone(),
                            account: account.clone(),
                            remote_id: remote.clone(),
                            baseline: baseline.clone(),
                            chapters: uploaded.clone(),
                        })
                    })
                    .map_err(|_| text::studies::THE_PAGE_CLOSED.to_string())?;
                let result = marked.await.map_err(|cause| text::said(&cause))?;
                this.update(cx, |_, cx| {
                    library.update(cx, |library, cx| {
                        library.apply(&result);
                        cx.notify();
                    })
                })
                .ok();
                match unfinished {
                    Some(unfinished) => Err(text::said(&unfinished)),
                    None => Ok(()),
                }
            }
            .await;
            this.update_in(cx, |this, window, cx| {
                this.uploading = None;
                match outcome {
                    Ok(()) => {
                        window.push_notice(Notice::success(text::studies::STUDY_UPLOADED), cx)
                    }
                    Err(cause) => {
                        crate::log::write(
                            Level::Warn,
                            "studies",
                            &format!("Study upload failed: {cause}"),
                        );
                        kchess_ui_app::notifications::error(None, cause, window, cx)
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn header_actions() -> impl IntoElement {
        h_flex()
            .gap(space::S)
            .child(
                Button::new("import-pgn")
                    .outline()
                    .icon(icon("import"))
                    .label(text::studies::IMPORT_PGN)
                    .on_click(|_, window, cx| Self::open_import(window, cx)),
            )
            .child(
                Button::new("new-study")
                    .primary()
                    .icon(icon("plus"))
                    .label(text::studies::NEW_STUDY)
                    .tooltip_with_action(text::studies::NEW_STUDY, &kchess_ui_nav::page::New, None)
                    .on_click(|_, window, cx| Self::create(window, cx)),
            )
    }

    pub(super) fn menu(&self, study: &Study) -> impl IntoElement {
        let id = study.id.clone();
        let name = study.name.clone();
        let cloud = study.cloud.is_some();
        let can_copy = uploadable_as_copy(study);
        let busy = self.uploading.is_some();
        let study = study.clone();
        Button::new(SharedString::from(format!("study-menu-{id}")))
            .ghost()
            .small()
            .size(kchess_ui::widgets::ICON_TARGET)
            .icon(icon("ellipsis-vertical"))
            .accessibility_label(text::studies::actions_for(&name))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let print = study.clone();
                let (open, drill, rename, duplicate, copy, save, upload, remove) = (
                    id.clone(),
                    id.clone(),
                    study.clone(),
                    id.clone(),
                    study.clone(),
                    study.clone(),
                    id.clone(),
                    id.clone(),
                );
                let menu = menu
                    .item(
                        PopupMenuItem::new(text::DROP_TO_OPEN)
                            .icon(icon("external-link"))
                            .on_click(move |_, window, cx| Self::open(open.clone(), window, cx)),
                    )
                    .item(
                        PopupMenuItem::new(text::studies::DRILL_AS_REPERTOIRE)
                            .icon(icon("graduation-cap"))
                            .on_click(move |_, window, cx| Self::drill(drill.clone(), window, cx)),
                    )
                    .separator()
                    .item(
                        PopupMenuItem::new(text::studies::RENAME_2)
                            .icon(icon("pencil"))
                            .on_click(move |_, window, cx| Self::rename(&rename, window, cx)),
                    )
                    .item(
                        PopupMenuItem::new(text::studies::DUPLICATE)
                            .icon(icon("copy"))
                            .on_click(move |_, window, cx| {
                                Self::run(
                                    StudyCommandFields::Duplicate {
                                        id: duplicate.clone(),
                                    },
                                    window,
                                    cx,
                                    |_, _, _| {},
                                )
                            }),
                    )
                    .item(
                        PopupMenuItem::new(text::studies::COPY_PGN)
                            .icon(icon("file-text"))
                            .on_click(move |_, window, cx| Self::copy_pgn(&copy, window, cx)),
                    )
                    .item(
                        PopupMenuItem::new(text::studies::SAVE_PGN)
                            .icon(icon("download"))
                            .on_click(move |_, window, cx| Self::save_pgn(&save, window, cx)),
                    )
                    .item(
                        PopupMenuItem::new(text::studies::SAVE_PDF)
                            .icon(icon("book-open"))
                            .on_click(move |_, window, cx| Self::save_pdf(&print, window, cx)),
                    );
                let menu = if can_copy {
                    menu.item(
                        PopupMenuItem::new(text::studies::UPLOAD_A_NEW_CLOUD_COPY)
                            .icon(icon("cloud-upload"))
                            .disabled(busy)
                            .on_click(move |_, window, cx| {
                                if let Some(page) = kchess_ui_nav::shell::view::<StudiesPage>(cx) {
                                    let id = upload.clone();
                                    page.update(cx, |page, cx| page.upload(id, true, window, cx));
                                }
                            }),
                    )
                } else {
                    menu
                };
                menu.separator().item(
                    PopupMenuItem::new(remove_label(cloud))
                        .icon(icon("trash-2"))
                        .on_click(move |_, window, cx| Self::remove(remove.clone(), window, cx)),
                )
            })
    }
}

fn updated_study(study: &Study, copy: bool) -> Option<&kchess_contracts::types::StudyCloud> {
    study
        .cloud
        .as_ref()
        .filter(|cloud| !copy && !cloud.structure_changed)
}

pub(super) async fn push_to_lichess(
    core: &AppCore,
    study: &Study,
    account: &str,
    copy: bool,
) -> Result<
    (
        String,
        Vec<kchess_contracts::types::ChapterInput>,
        Option<kchess_contracts::said::Said>,
    ),
    String,
> {
    let pgn = document_pgn(study);
    let linked =
        updated_study(study, copy).filter(|cloud| cloud.account.eq_ignore_ascii_case(account));
    let reconnect = || text::studies::connect_again_to_allow_study_access(account);
    let (remote, synced) = if let Some(cloud) = linked {
        let remote = cloud.id.clone();
        let synced = core
            .request(calls::build(|| {
                Ok(calls::SyncLichessStudy {
                    request: StudySyncRequest::new(StudySyncRequestFields {
                        account: account.to_string(),
                        study_id: remote.clone(),
                        baseline: cloud.downloaded_pgn.clone(),
                        pgn,
                    })?,
                })
            }))
            .await
            .map_err(|cause| cause.message)?;
        (remote, Some(synced.done().ok_or_else(reconnect)?))
    } else {
        let name: String = study.name.chars().take(100).collect();
        let exported = core
            .request(calls::build(|| {
                Ok(calls::ExportToLichessStudy {
                    account: Username::new(account.to_string())?,
                    study_id: StudyId::default(),
                    name: ChapterName::new(name)?,
                    pgn: PgnText::new(pgn)?,
                })
            }))
            .await
            .map_err(|cause| cause.message)?;
        let exported = exported.done().ok_or_else(reconnect)?;
        if exported.unfinished.is_some() {
            return Ok((exported.id, Vec::new(), exported.unfinished));
        }
        (exported.id, None)
    };
    let chapters = match synced {
        Some(chapters) => chapters,
        None => {
            core.request(calls::build(|| {
                Ok(calls::LichessStudyChapters {
                    account: Username::new(account.to_string())?,
                    id: LichessId::new(remote.clone())?,
                })
            }))
            .await
            .map_err(|cause| cause.message)?
            .done()
            .ok_or_else(|| {
                String::from(text::studies::UPLOADED_BUT_STUDY_ACCESS_NEEDS_RECONNECTION)
            })?
            .chapters
        }
    };
    Ok((remote, chapters, None))
}
