use futures::StreamExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;

use super::SettingsPage;
use crate::microphone::Access;
use crate::theme::Palette;
use crate::widgets::{self, Look};
use kchess_contracts::types::SettingsFields;
use kchess_ui::icon;
use kchess_ui_board::voice::capture::{self, Capture, CaptureError};

pub(super) struct MicTest {
    _capture: Capture,
    device: String,
    level: f32,
    loudest: f32,
    chunks: usize,
    _pump: Task<()>,
}

impl SettingsPage {
    pub(super) fn voice_history_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(history) = &self.voice_history {
            history.update(cx, |history, cx| history.load(cx));
        }
    }

    pub(super) fn toggle_mic_test(&mut self, cx: &mut Context<Self>) {
        if self.mic_test.is_some() || self.mic_opening.is_some() {
            return self.stop_mic_test(cx);
        }
        self.mic_error = None;
        let opening = capture::start(cx);
        self.mic_opening = Some(cx.spawn(async move |this, cx| {
            let opened = cx.background_spawn(async move { opening.wait() }).await;
            this.update(cx, |this, cx| this.mic_opened(opened, cx)).ok();
        }));
        cx.notify();
    }

    fn mic_opened(
        &mut self,
        opened: Result<(Capture, capture::ChunkReceiver), CaptureError>,
        cx: &mut Context<Self>,
    ) {
        self.mic_opening = None;
        match opened {
            Ok((capture, mut chunks)) => {
                let pump = cx.spawn(async move |this, cx| {
                    while let Some(chunk) = chunks.next().await {
                        let alive = this
                            .update(cx, |this, cx| {
                                if let Some(test) = &mut this.mic_test {
                                    test.level = capture::level(&chunk);
                                    test.loudest = test.loudest.max(test.level);
                                    test.chunks += 1;
                                    cx.notify();
                                }
                            })
                            .is_ok();
                        if !alive {
                            return;
                        }
                    }
                });
                self.mic_test = Some(MicTest {
                    device: capture.device.clone(),
                    _capture: capture,
                    level: 0.,
                    loudest: 0.,
                    chunks: 0,
                    _pump: pump,
                });
            }
            Err(cause) => {
                if cause == CaptureError::Denied {
                    self.mic = crate::microphone::host(cx);
                }
                self.mic_error = Some(cause);
            }
        }
        cx.notify();
    }

    pub(super) fn refresh_microphone(&mut self, cx: &mut Context<Self>) {
        let mic = crate::microphone::host(cx);
        if mic != self.mic {
            self.mic = mic;
            cx.notify();
        }
    }

    fn ask_microphone(&mut self, cx: &mut Context<Self>) {
        self.mic_asking = true;
        let (sender, answer) = futures::channel::oneshot::channel();
        crate::microphone::ask(cx, move |access| {
            let _ = sender.send(access);
        });
        cx.spawn(async move |this, cx| {
            let access = answer.await.unwrap_or(Access::Unknown);
            this.update(cx, |this, cx| {
                this.mic_asking = false;
                this.mic.access = access;
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn stop_mic_test(&mut self, cx: &mut Context<Self>) {
        if self.mic_test.take().is_some() | self.mic_opening.take().is_some() {
            cx.notify();
        }
    }

    fn access_info(&self, palette: &Palette) -> Div {
        let access = self.mic.access;
        let (label, look) = match access {
            Access::Granted => (text::settings::ALLOWED, Look::Success),
            Access::Denied => (text::settings::BLOCKED, Look::Error),
            Access::Restricted => (text::settings::RESTRICTED, Look::Error),
            Access::NotDetermined => (text::settings::NOT_ASKED_YET, Look::NeutralSoft),
            Access::Unknown => (text::settings::UNKNOWN, Look::NeutralSoft),
        };
        let hint = match access {
            Access::Granted => None,
            Access::Denied if cfg!(target_os = "windows") => {
                Some(text::settings::ACCESS_WAS_TURNED_OFF_TURN_ON)
            }
            Access::Denied => Some(text::settings::ACCESS_WAS_TURNED_OFF_ALLOW_KCHESS),
            Access::Restricted => Some(text::settings::A_DEVICE_POLICY_BLOCKS_THE_MICROPHONE),
            Access::NotDetermined => Some(text::settings::YOUR_SYSTEM_WILL_ASK_THE_FIRST),
            Access::Unknown => Some(text::settings::VOICE_INPUT_ASKS_FOR_ACCESS_WHEN),
        };
        let launcher = access != Access::Granted && self.mic.from_terminal;
        v_flex()
            .gap(space::XS)
            .child(
                h_flex()
                    .gap(space::S)
                    .child(
                        div()
                            .text_label()
                            .text_color(palette.highlighted)
                            .child(text::settings::MICROPHONE_ACCESS),
                    )
                    .child(widgets::badge(label, look, palette)),
            )
            .children(hint.map(|hint| widgets::hint(hint, palette)))
            .when(launcher, |info| {
                info.child(widgets::hint(
                    text::settings::DEVELOPMENT_BUILD_MACOS_ASKS_ON_BEHALF,
                    palette,
                ))
            })
    }

    fn access_actions(&self, cx: &Context<Self>) -> Div {
        let access = self.mic.access;
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .when(access == Access::NotDetermined, |row| {
                row.child(
                    Button::new("voice-allow")
                        .primary()
                        .icon(icon("mic"))
                        .label(text::settings::ALLOW_MICROPHONE)
                        .loading(self.mic_asking)
                        .on_click(cx.listener(|this, _, _, cx| this.ask_microphone(cx))),
                )
            })
            .children(
                self.mic
                    .privacy_settings
                    .filter(|_| access != Access::Granted)
                    .map(|url| {
                        Button::new("voice-privacy")
                            .ghost()
                            .icon(icon("settings-2"))
                            .label(text::settings::PRIVACY_SETTINGS)
                            .on_click(move |_, _, cx| cx.open_url(url))
                    }),
            )
    }

    pub(super) fn voice(
        &self,
        settings: &SettingsFields,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let test = self.mic_test.as_ref();
        let running = test.is_some() || self.mic_opening.is_some();
        let heard = test.and_then(|test| capture::heard(test.loudest, test.chunks));
        let status: Option<SharedString> = match (&self.mic_error, test, heard) {
            (Some(error), _, _) => Some(error.message().into()),
            (None, Some(test), Some(heard)) => Some(heard.message(&test.device).into()),
            (None, Some(test), None) if !test.device.is_empty() => {
                Some(text::settings::speak_now(&test.device).into())
            }
            (None, Some(_), _) => Some(text::settings::SPEAK_NOW_2.text()),
            (None, None, _) => None,
        };
        let meter = test.map(|test| {
            div()
                .w(px(192.))
                .h(px(6.))
                .mt(space::S_NUDGE)
                .rounded_full()
                .bg(palette.accented)
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(palette.primary)
                        .w(relative(test.level.max(0.02))),
                )
        });
        let access_info = self.access_info(palette);
        let access_actions = self.access_actions(cx);
        self.rows()
            .row_with(
                text::settings::MICROPHONE_ACCESS.as_str(),
                access_info,
                access_actions,
                None,
                palette,
            )
            .row_with(
                text::settings::TEST_YOUR_MICROPHONE.as_str(),
                v_flex()
                    .gap(space::XS)
                    .child(
                        div()
                            .text_label()
                            .text_color(palette.highlighted)
                            .child(text::settings::TEST_YOUR_MICROPHONE),
                    )
                    .children(status.map(|status| {
                        div()
                            .text_size(font::SMALL)
                            .text_color(if self.mic_error.is_some() {
                                palette.error
                            } else {
                                palette.text_muted
                            })
                            .child(status)
                    }))
                    .children(meter),
                h_flex().child(
                    Button::new("voice-mic-test")
                        .outline()
                        .icon(if running {
                            icon("square")
                        } else {
                            icon("audio-lines")
                        })
                        .label(if running {
                            text::settings::STOP
                        } else {
                            text::settings::START_TEST
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_mic_test(cx))),
                ),
                None,
                palette,
            )
            .switch("voice-confirm", settings, true, palette)
            .switch("voice-push-to-talk", settings, true, palette)
            .switch("voice-history", settings, true, palette)
            .card(palette)
            .when_some(self.voice_history.clone(), |column, history| {
                v_flex().gap(space::L).child(column).child(history)
            })
    }
}
