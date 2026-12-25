use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;

use super::StudyBar;
use super::details::GameDetails;
use crate::AnalysisPage;
use crate::game::played::DatabaseGame;
use crate::game_db::GameDbHandle;
use crate::name_dialog::NameDialog;
use kchess_contracts::types::{Study, StudyCommandFields};

impl StudyBar {
    pub(super) fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((study, _)) = self.open(cx) else {
            return;
        };
        let current = study.name.clone();
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() || name == current {
            self.name
                .update(cx, |input, cx| input.set_value(current, window, cx));
            return;
        }
        let library = Self::library(cx);
        let answer = library.read(cx).command(StudyCommandFields::Rename {
            id: study.id.clone(),
            name,
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = answer.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(result) => library.update(cx, |library, cx| {
                    library.apply(&result);
                    cx.notify();
                }),
                Err(cause) => {
                    this.name
                        .update(cx, |input, cx| input.set_value(current, window, cx));
                    kchess_ui_app::notifications::error(
                        Some(text::analysis::COULD_NOT_RENAME_THE_STUDY.as_str()),
                        text::said(&cause),
                        window,
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn save_to_database(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let first = analysis
            .read(cx)
            .database_game()
            .map(|game| game.database.clone());
        let ask = kchess_ui_data::database_target::Ask {
            title: text::analysis::SAVE_TO_A_DATABASE.as_str(),
            choices: kchess_ui_data::database_target::targets(
                cx.global::<GameDbHandle>().0.read(cx).databases(cx),
                None,
            ),
            kind: text::PAGE_DATABASE_SHORT.as_str(),
            first,
            name: text::analysis::SAVED_GAMES.to_string(),
            confirm: text::analysis::SAVE.to_string(),
            glyph: "save",
        };
        kchess_ui_data::database_target::open(ask, window, cx, move |into, name, window, cx| {
            save_game(&analysis, into, name, None, window, cx)
        });
    }

    pub(super) fn save_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(analysis), Some((game, _))) = (self.analysis.upgrade(), self.source(cx)) else {
            return;
        };
        save_game(
            &analysis,
            Some(game.database),
            None,
            Some(game.game),
            window,
            cx,
        );
    }

    pub(super) fn save_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let name = analysis.read(cx).players().unwrap_or_else(|| {
            Self::library(cx)
                .read(cx)
                .fresh_name(text::analysis::UNTITLED_STUDY.as_str())
        });
        NameDialog::open(
            text::analysis::SAVE_AS_STUDY,
            &name,
            text::analysis::SAVE_STUDY,
            window,
            cx,
            move |name, dialog, window, cx| {
                let saved = analysis.update(cx, |analysis, cx| analysis.save_as_study(name, cx));
                window
                    .spawn(cx, async move |cx| {
                        let saved = saved.await;
                        cx.update(|window, cx| match saved {
                            Ok(_) => {
                                window.close_dialog(cx);
                                window.push_notice(
                                    Notice::success(text::analysis::CHANGES_ON_THE_BOARD_ARE_NOW)
                                        .title(text::analysis::STUDY_SAVED),
                                    cx,
                                );
                            }
                            Err(cause) => {
                                dialog.update(cx, |dialog, cx| dialog.fail(text::said(&cause), cx))
                            }
                        })
                        .ok();
                    })
                    .detach();
            },
        );
    }

    pub(super) fn save_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(analysis), Some((study, _))) = (self.analysis.upgrade(), self.open(cx)) else {
            return;
        };
        let name: String = study.name.chars().take(113).collect();
        let copy = text::analysis::copy(&name);
        let saved = analysis.update(cx, |analysis, cx| analysis.save_as_study(copy.clone(), cx));
        window
            .spawn(cx, async move |cx| {
                let saved = saved.await;
                cx.update(|window, cx| match saved {
                    Ok(_) => window.push_notice(
                        Notice::success(text::analysis::now_editing_the_original_is_unchanged(
                            &copy,
                        ))
                        .title(text::analysis::SAVED_A_COPY),
                        cx,
                    ),
                    Err(cause) => {
                        kchess_ui_app::notifications::error(None, text::said(&cause), window, cx)
                    }
                })
                .ok();
            })
            .detach();
    }

    pub(super) fn close(&mut self, cx: &mut Context<Self>) {
        if let Some(analysis) = self.analysis.upgrade() {
            analysis
                .update(cx, |analysis, cx| analysis.close_study(cx))
                .detach();
        }
    }

    pub(super) fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(analysis), Some((study, chapter))) = (self.analysis.upgrade(), self.open(cx))
        else {
            return;
        };
        let navigation = analysis.read(cx).navigation();
        let id = study.id;
        let library = Self::library(cx);
        let answer = library
            .read(cx)
            .command(StudyCommandFields::Remove { id: id.clone() });
        window
            .spawn(cx, async move |cx| {
                let result = answer.await;
                cx.update(|window, cx| {
                    let removed = match result {
                        Ok(result) => {
                            library.update(cx, |library, cx| {
                                library.apply(&result);
                                cx.notify();
                            });
                            result.removed
                        }
                        Err(cause) => {
                            kchess_ui_app::notifications::error(
                                None,
                                text::said(&cause),
                                window,
                                cx,
                            );
                            return;
                        }
                    };
                    let Some(removed) = removed else {
                        return;
                    };
                    let name = removed.name.clone();
                    let (library, analysis) = (library.clone(), analysis.clone());
                    let (id, chapter) = (id.clone(), chapter.clone());
                    window.push_notice(
                        Notice::new()
                            .title(text::analysis::deleted(&name))
                            .message(text::analysis::THE_BOARD_KEEPS_ITS_MOVES)
                            .action(
                                "undo-delete-study",
                                text::analysis::UNDO.as_str(),
                                move |window, cx| {
                                    restore(
                                        &library,
                                        &analysis,
                                        removed.clone(),
                                        (id.clone(), chapter.clone(), navigation),
                                        window,
                                        cx,
                                    );
                                },
                            ),
                        cx,
                    );
                })
                .ok();
            })
            .detach();
    }

    pub(super) fn open_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let details = cx.new(|cx| GameDetails::new(analysis, window, cx));
        crate::widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title(text::analysis::GAME_DETAILS)
                .w(DialogSize::Medium)
                .child(details.clone())
        });
    }
}

fn restore(
    library: &Entity<crate::studies::StudyLibrary>,
    analysis: &Entity<AnalysisPage>,
    removed: Study,
    (id, chapter, navigation): (String, String, u64),
    window: &mut Window,
    cx: &mut App,
) {
    let answer = library
        .read(cx)
        .command(StudyCommandFields::Restore { study: removed });
    let (library, analysis) = (library.clone(), analysis.clone());
    window
        .spawn(cx, async move |cx| {
            let result = answer.await;
            cx.update(|window, cx| match result {
                Ok(result) => {
                    library.update(cx, |library, cx| {
                        library.apply(&result);
                        cx.notify();
                    });
                    analysis.update(cx, |analysis, cx| {
                        analysis.relink(id, chapter, navigation, cx)
                    });
                }
                Err(cause) => {
                    kchess_ui_app::notifications::error(None, text::said(&cause), window, cx)
                }
            })
            .ok();
        })
        .detach();
}

fn save_game(
    analysis: &Entity<AnalysisPage>,
    into: Option<String>,
    name: Option<String>,
    replacing: Option<u64>,
    window: &mut Window,
    cx: &mut App,
) {
    let (pgn, navigation) = {
        let analysis = analysis.read(cx);
        (analysis.pgn(), analysis.navigation())
    };
    let save = crate::game_db::save_game(into, name, replacing, pgn, cx);
    let analysis = analysis.downgrade();
    window
        .spawn(cx, async move |cx| {
            let saved = save.await;
            cx.update(|window, cx| match saved {
                Ok(saved) => {
                    let game = DatabaseGame {
                        database: saved.database.id.clone(),
                        game: saved.game,
                    };
                    analysis
                        .update(cx, |analysis, cx| {
                            analysis.saved_to_database(game, navigation, cx)
                        })
                        .ok();
                    window.push_notice(
                        Notice::success(text::analysis::saved_to(&saved.database.name)),
                        cx,
                    );
                }
                Err(cause) => kchess_ui_app::notifications::error(
                    Some(text::analysis::COULD_NOT_SAVE_THE_GAME.as_str()),
                    crate::loading::failure("game-db", &cause),
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
}
