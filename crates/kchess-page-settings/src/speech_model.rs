use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::*;
use kchess_contracts::voice::{Progress, Status};
use kchess_ui::text;

use super::{Section, SettingsPage};
use crate::widgets::{self, DownloadRow};
use kchess_ui::icon;

const MODEL_DOWNLOAD: u64 = 50 * 1024 * 1024;
const MODEL_UNPACKED_AT_MOST: u64 = 200 * 1024 * 1024;
const MODEL_TAKES: u64 = MODEL_DOWNLOAD + MODEL_UNPACKED_AT_MOST;

impl SettingsPage {
    pub(super) fn refresh_voice_model(&mut self, cx: &mut Context<Self>) {
        if let Some(progress) = self.downloads.read(cx).speech().cloned() {
            self.voice_model_progress(&progress, cx);
            return;
        }
        self.following_speech = false;
        let status = cx
            .global::<crate::core::AppCore>()
            .request(kchess_contracts::calls::VoiceModelStatus {});
        cx.spawn(async move |this, cx| {
            let status = status.await;
            this.update(cx, |this, cx| {
                if !this.voice_downloading && !this.following_speech {
                    match status {
                        Ok(status) => this.voice_model = Some(status),
                        Err(cause) => {
                            this.voice_model_error =
                                Some(kchess_ui_app::loading::failed("speech-model", &cause))
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn follow_speech(&mut self, cx: &mut Context<Self>) {
        if let Some(progress) = self.downloads.read(cx).speech().cloned() {
            self.voice_model_progress(&progress, cx);
        } else if std::mem::take(&mut self.following_speech) && !self.voice_downloading {
            self.voice_model_changed(cx);
        }
    }

    fn voice_model_progress(&mut self, progress: &Progress, cx: &mut Context<Self>) {
        self.following_speech = true;
        self.voice_model = Some(Status {
            installed: false,
            bytes: 0,
            busy: true,
            progress: Some(progress.clone()),
        });
        cx.notify();
    }

    pub(super) fn voice_model_changed(&mut self, cx: &mut Context<Self>) {
        if self.section == Section::Storage {
            self.refresh_voice_model(cx);
        }
    }

    fn download_voice_model_with_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        crate::room::with_room(
            Some(MODEL_TAKES),
            text::settings::DOWNLOAD_ANYWAY.as_str(),
            window,
            cx,
            move |_, cx| {
                this.update(cx, |this, cx| this.download_voice_model(cx))
                    .ok();
            },
        );
    }

    fn download_voice_model(&mut self, cx: &mut Context<Self>) {
        if self.voice_downloading || self.voice_model.as_ref().is_some_and(|status| status.busy) {
            return;
        }
        self.voice_downloading = true;
        self.voice_model_error = None;
        let download = kchess_ui_board::voice::download_model(cx);
        cx.spawn(async move |this, cx| {
            let outcome = download.await;
            this.update(cx, |this, cx| {
                this.voice_downloading = false;
                this.downloads
                    .update(cx, |downloads, cx| downloads.speech_ended(cx));
                if let Err(cause) = outcome {
                    crate::log::write(
                        kchess_contracts::Level::Warn,
                        "speech-model",
                        &format!("Could not download the voice model: {cause}"),
                    );
                    this.voice_model_error = Some(cause);
                }
                this.refresh_voice_model(cx);
                this.refresh_free_space(cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn ask_delete_voice_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            text::settings::DELETE_THE_SPEECH_MODEL,
            text::settings::VOICE_INPUT_STOPS_WORKING_UNTIL_YOU,
            text::settings::DELETE,
            move |_, cx| {
                this.update(cx, |this, cx| this.delete_voice_model(cx)).ok();
            },
        );
    }

    fn delete_voice_model(&mut self, cx: &mut Context<Self>) {
        self.voice_model_error = None;
        let delete = kchess_ui_board::voice::delete_model(cx);
        cx.spawn(async move |this, cx| {
            let deleted = delete.await;
            this.update(cx, |this, cx| {
                if let Err(cause) = deleted {
                    this.voice_model_error =
                        Some(kchess_ui_app::loading::failed("speech-model", &cause));
                }
                this.refresh_voice_model(cx);
                this.refresh_free_space(cx);
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn voice_model_row(&self, cx: &mut Context<Self>) -> DownloadRow {
        let status = self.voice_model.as_ref();
        let busy = self.voice_downloading || status.is_some_and(|status| status.busy);
        let row = |detail: String| {
            DownloadRow::new(
                "storage-voice",
                icon("mic"),
                text::settings::VOICE_INPUT,
                detail,
            )
            .error(
                "storage-voice-error",
                self.voice_model_error
                    .as_ref()
                    .map(|error| text::said(error).into()),
            )
        };
        if busy {
            let (share, line) = status
                .and_then(|status| status.progress.as_ref())
                .map(kchess_ui_data::downloads::speech_line)
                .unwrap_or((None, text::settings::CHECKING_THE_SPEECH_MODEL.to_string()));
            return row(line).progress(share);
        }
        match status {
            None => row(text::settings::CHECKING_THE_SPEECH_MODEL.into()),
            Some(status) if status.installed => row(text::settings::english_speech_model(
                widgets::format_bytes(status.bytes as f64),
            ))
            .action(
                Button::new("storage-voice-delete")
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("trash-2"))
                    .accessibility_label(text::settings::DELETE_THE_SPEECH_MODEL_2)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.ask_delete_voice_model(window, cx)),
                    ),
            ),
            Some(_) => row(text::settings::ENGLISH_SPEECH_MODEL_ABOUT_50_MB.into()).action(
                Button::new("storage-voice-download")
                    .outline()
                    .small()
                    .icon(icon("download"))
                    .label(text::settings::DOWNLOAD)
                    .disabled(!crate::network::online(cx))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.download_voice_model_with_room(window, cx)
                    })),
            ),
        }
    }
}
