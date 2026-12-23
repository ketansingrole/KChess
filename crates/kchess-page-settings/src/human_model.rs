use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::error::CoreError;
use kchess_contracts::said::Said;
use kchess_contracts::types::HumanModelStatus;
use kchess_ui::{icon, text};
use kchess_ui_app::live::Live;

use super::SettingsPage;
use crate::core::AppCore;
use crate::log::ResultExt as _;
use crate::widgets::{self, DownloadRow, format_bytes};

pub(super) struct HumanModel {
    status: Entity<Live<calls::HumanModelStatus>>,
    working: bool,
    error: Option<Said>,
    _changes: Subscription,
}

impl HumanModel {
    pub(super) fn new(cx: &mut Context<SettingsPage>) -> HumanModel {
        let status = Live::new(calls::HumanModelStatus {}, "human-model", cx);
        HumanModel {
            _changes: cx.observe(&status, |_, _, cx| cx.notify()),
            status,
            working: false,
            error: None,
        }
    }
}

impl SettingsPage {
    pub(super) fn refresh_human_model(&mut self, cx: &mut Context<Self>) {
        self.human_model.error = None;
        self.human_model
            .status
            .update(cx, |status, cx| status.refresh(cx));
    }

    fn human_model_status<'a>(&self, cx: &'a App) -> Option<&'a HumanModelStatus> {
        self.human_model.status.read(cx).value()
    }

    pub(super) fn human_model_bytes(&self, cx: &App) -> u64 {
        self.human_model_status(cx)
            .filter(|status| status.installed)
            .map_or(0, |status| status.bytes)
    }

    fn change_human_model(
        &mut self,
        change: impl Future<Output = Result<HumanModelStatus, CoreError>> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.human_model.error = None;
        self.human_model.working = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let changed = change.await;
            this.update(cx, |this, cx| {
                this.human_model.working = false;
                match changed {
                    Ok(status) => this
                        .human_model
                        .status
                        .update(cx, |live, cx| live.adopt(status, cx)),
                    Err(cause) => {
                        this.human_model.error =
                            Some(kchess_ui_app::loading::failed("human-model", &cause));
                    }
                }
                this.refresh_free_space(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn cancel_human_model(&mut self, cx: &mut Context<Self>) {
        let cancel = cx.global::<AppCore>().request(calls::HumanModelCancel {});
        cx.background_spawn(async move {
            cancel.await.warn_on_err();
        })
        .detach();
    }

    fn ask_delete_human_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            text::settings::DELETE_HUMAN_PLAY_ASK,
            text::settings::DELETE_HUMAN_PLAY_CONSEQUENCE,
            text::settings::DELETE,
            move |_, cx| {
                this.update(cx, |this, cx| {
                    let delete = cx.global::<AppCore>().request(calls::HumanModelDelete {});
                    this.change_human_model(delete, cx);
                })
                .ok();
            },
        );
    }

    pub(super) fn human_model_row(&self, cx: &mut Context<Self>) -> DownloadRow {
        let row = |detail: String| {
            DownloadRow::new(
                "storage-human-model",
                icon("user"),
                text::settings::HUMAN_PLAY,
                detail,
            )
            .error(
                "storage-human-model-error",
                self.human_model
                    .error
                    .as_ref()
                    .map(|error| text::said(error).into())
                    .or_else(|| self.human_model.status.read(cx).error()),
            )
        };
        let Some(status) = self.human_model_status(cx).cloned() else {
            return row(text::settings::CHECKING.into());
        };
        let size = format_bytes(status.bytes as f64);
        if status.installed {
            return row(size).action(
                Button::new("storage-human-model-delete")
                    .ghost()
                    .small()
                    .size(widgets::ICON_TARGET)
                    .icon(icon("trash-2"))
                    .accessibility_label(text::settings::DELETE_HUMAN_PLAY)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.ask_delete_human_model(window, cx)),
                    ),
            );
        }
        if self.human_model.working || self.downloads.read(cx).human_model() {
            return row(text::settings::human_play_downloading(size))
                .progress(None)
                .action(
                    Button::new("storage-human-model-cancel")
                        .ghost()
                        .small()
                        .icon(icon("x"))
                        .label(text::CANCEL)
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_human_model(cx))),
                );
        }
        row(text::settings::human_play_detail(size)).action(
            Button::new("storage-human-model-download")
                .outline()
                .small()
                .icon(icon("download"))
                .label(text::settings::DOWNLOAD)
                .disabled(!crate::network::online(cx))
                .on_click(cx.listener(|this, _, _, cx| {
                    let install = cx.global::<AppCore>().request(calls::HumanModelInstall {});
                    this.change_human_model(install, cx);
                })),
        )
    }
}
