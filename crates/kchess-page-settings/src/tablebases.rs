use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::types::TablebaseStatus;
use kchess_ui::text;

use super::{Section, SettingsPage};
use crate::core::AppCore;
use crate::log::ResultExt as _;
use crate::widgets::{self, DownloadRow, format_bytes};
use kchess_ui::icon;

impl SettingsPage {
    pub(super) fn refresh_tablebases(&mut self, cx: &mut Context<Self>) {
        self.tablebase_error = None;
        self.tablebases.update(cx, |status, cx| status.refresh(cx));
    }

    pub(super) fn tablebase_status<'a>(&self, cx: &'a App) -> Option<&'a TablebaseStatus> {
        self.tablebases.read(cx).value()
    }

    pub(super) fn downloads_changed(&mut self, cx: &mut Context<Self>) {
        let downloading = self.downloads.read(cx).tablebases().is_some();
        if std::mem::replace(&mut self.tablebases_downloading, downloading) && !downloading {
            self.tablebases.update(cx, |status, cx| {
                status.edit(|status| status.busy = false, cx);
                status.refresh(cx);
            });
            if self.section == Section::Storage {
                self.refresh_free_space(cx);
            }
        }
        cx.notify();
    }

    fn download_tablebases_with_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let takes = self
            .tablebase_status(cx)
            .map(|status| status.total_bytes.saturating_sub(status.bytes));
        let this = cx.entity().downgrade();
        crate::room::with_room(
            takes,
            text::settings::DOWNLOAD_ANYWAY.as_str(),
            window,
            cx,
            move |_, cx| {
                this.update(cx, |this, cx| this.download_tablebases(cx))
                    .ok();
            },
        );
    }

    fn download_tablebases(&mut self, cx: &mut Context<Self>) {
        let Some(status) = self.tablebase_status(cx) else {
            return;
        };
        let (received, total) = (status.bytes, status.total_bytes);
        self.tablebase_error = None;
        self.downloads.update(cx, |download, cx| {
            download.tablebases_started(received, total, cx)
        });
        cx.notify();
        let install = cx.global::<AppCore>().request(calls::TablebaseInstall {});
        cx.spawn(async move |this, cx| {
            let installed = install.await;
            this.update(cx, |this, cx| {
                this.downloads
                    .update(cx, |download, cx| download.tablebases_ended(cx));
                match installed {
                    Ok(status) => this.tablebases_changed(status, cx),
                    Err(cause) => {
                        this.tablebase_error =
                            Some(kchess_ui_app::loading::failed("tablebases", &cause));
                        this.tablebases.update(cx, |status, cx| status.refresh(cx));
                    }
                }
                this.refresh_free_space(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn cancel_tablebases(&mut self, cx: &mut Context<Self>) {
        let cancel = cx.global::<AppCore>().request(calls::TablebaseCancel {});
        cx.background_spawn(async move {
            cancel.await.warn_on_err();
        })
        .detach();
    }

    fn ask_delete_tablebases(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            text::settings::DELETE_THE_ENDGAME_TABLEBASES,
            text::settings::ENDGAMES_THEN_NEED_A_CONNECTION_TO,
            text::settings::DELETE,
            move |_, cx| {
                this.update(cx, |this, cx| this.delete_tablebases(cx)).ok();
            },
        );
    }

    fn delete_tablebases(&mut self, cx: &mut Context<Self>) {
        self.tablebase_error = None;
        let delete = cx.global::<AppCore>().request(calls::TablebaseDelete {});
        cx.spawn(async move |this, cx| {
            let deleted = delete.await;
            this.update(cx, |this, cx| {
                match deleted {
                    Ok(status) => this.tablebases_changed(status, cx),
                    Err(cause) => {
                        this.tablebase_error =
                            Some(kchess_ui_app::loading::failed("tablebases", &cause))
                    }
                }
                this.refresh_free_space(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn tablebases_changed(&mut self, status: TablebaseStatus, cx: &mut Context<Self>) {
        self.tablebases
            .update(cx, |live, cx| live.adopt(status, cx));
    }

    pub(super) fn tablebase_bytes(&self, cx: &App) -> u64 {
        self.tablebase_status(cx).map_or(0, |status| status.bytes)
    }

    pub(super) fn tablebase_row(&self, cx: &mut Context<Self>) -> DownloadRow {
        let row = |detail: String| {
            DownloadRow::new(
                "storage-tablebases",
                icon("chess-king"),
                text::settings::ENDGAME_TABLEBASES,
                detail,
            )
            .error(
                "storage-tablebases-error",
                self.tablebase_error
                    .as_ref()
                    .map(|error| text::said(error).into())
                    .or_else(|| self.tablebases.read(cx).error()),
            )
        };
        let Some(status) = self.tablebase_status(cx).cloned() else {
            return row(text::settings::CHECKING.into());
        };
        let download = self.downloads.read(cx);
        let downloading = (download.tablebases().is_some() || status.busy).then(|| {
            download.tablebases_line().unwrap_or_else(|| {
                kchess_ui_data::downloads::line(status.bytes, status.total_bytes)
            })
        });
        if let Some((share, line)) = downloading {
            return row(line).progress(share).action(
                Button::new("storage-tablebases-cancel")
                    .ghost()
                    .small()
                    .icon(icon("x"))
                    .label(text::CANCEL)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_tablebases(cx))),
            );
        }
        let pieces = text::settings::up_to_pieces(status.pieces);
        let delete = || {
            Button::new("storage-tablebases-delete")
                .ghost()
                .small()
                .size(kchess_ui::widgets::ICON_TARGET)
                .icon(icon("trash-2"))
                .accessibility_label(text::settings::DELETE_THE_ENDGAME_TABLEBASES_2)
                .on_click(cx.listener(|this, _, window, cx| this.ask_delete_tablebases(window, cx)))
        };
        let download =
            |label: &'static str| {
                Button::new("storage-tablebases-download")
                    .outline()
                    .small()
                    .icon(icon("download"))
                    .label(label)
                    .disabled(!crate::network::online(cx))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.download_tablebases_with_room(window, cx)
                    }))
            };
        if status.installed {
            return row(format!("{pieces} · {}", format_bytes(status.bytes as f64)))
                .action(delete());
        }
        if status.files > 0 {
            return row(text::settings::of_2(
                &pieces,
                format_bytes(status.bytes as f64),
                format_bytes(status.total_bytes as f64),
            ))
            .action(download(text::settings::RESUME.as_str()))
            .action(delete());
        }
        row(format!(
            "{pieces} · {}",
            format_bytes(status.total_bytes as f64)
        ))
        .action(download(text::settings::DOWNLOAD.as_str()))
    }
}
