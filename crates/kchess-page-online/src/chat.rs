use crate::prefs::ViewPreference;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_domain::online_game::model::ChatEntry;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::icon_size;

use super::OnlinePage;
use crate::state::{OnlineHandle, Phase};
use crate::theme::{Palette, radii};
use crate::widgets::{self, KeyboardFocus as _, Look};
use kchess_ui::icon;
use kchess_ui::theme::elevation::{Elevate as _, Elevation};

const LICHESS_QUICK_MESSAGES: [kchess_ui::text::Message; 7] = [
    text::online::HELLO,
    text::online::GOOD_LUCK,
    text::online::HAVE_FUN,
    text::online::YOU_TOO,
    text::online::GOOD_GAME,
    text::online::WELL_PLAYED,
    text::online::THANK_YOU,
];

impl OnlinePage {
    fn chat_lines(cx: &App) -> Vec<ChatEntry> {
        let spectators: bool = crate::prefs::get(cx).chat_spectators.unwrap_or(false);
        cx.global::<OnlineHandle>()
            .0
            .read(cx)
            .model()
            .chat
            .iter()
            .filter(|line| spectators || line.players())
            .cloned()
            .collect()
    }

    pub(super) fn read_chat(&mut self, cx: &App) {
        let shown = Self::chat_lines(cx).len();
        if shown < self.chat_read {
            self.chat_read = 0;
        }
        if crate::prefs::get(cx).chat_open.unwrap_or(false) {
            self.chat_read = shown;
        }
    }

    pub(crate) fn chat_unread(&self, lines: &[ChatEntry], cx: &App) -> usize {
        let open: bool = crate::prefs::get(cx).chat_open.unwrap_or(false);
        let me = cx
            .global::<OnlineHandle>()
            .0
            .read(cx)
            .account()
            .to_lowercase();
        let read = match (open, self.chat_read) {
            (true, _) => lines.len(),
            (false, read) if read > lines.len() => 0,
            (false, read) => read,
        };
        lines[read..]
            .iter()
            .filter(|line| {
                line.user
                    .as_deref()
                    .is_none_or(|user| user.to_lowercase() != me)
            })
            .count()
    }

    pub(super) fn chat_dock(
        &self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        let settings = cx
            .global::<crate::settings::SettingsHandle>()
            .0
            .read(cx)
            .settings
            .clone();
        let lichess_forbids_chat = crate::accounts::handle(cx).read(cx).kid_mode(cx);
        if !settings.core.online_chat || settings.frontend.zen_mode || lichess_forbids_chat {
            return None;
        }
        let online = cx.global::<OnlineHandle>().0.read(cx);
        let open: bool = crate::prefs::get(cx).chat_open.unwrap_or(false);
        let spectators: bool = crate::prefs::get(cx).chat_spectators.unwrap_or(false);
        let lines = Self::chat_lines(cx);
        let unread = self.chat_unread(&lines, cx);
        let presets = matches!(online.phase(), Phase::Playing | Phase::Finished);
        let head = self.chat_head((open, spectators), unread, palette, cx);
        let body = open.then(|| self.chat_body(&lines, presets, palette, cx));
        Some(
            v_flex()
                .id("chat-dock")
                .occlude()
                .absolute()
                .inset_end(px(16.))
                .bottom_0()
                .w(px(320.))
                .rounded_t(radii::BOX)
                .border_1()
                .border_color(palette.border)
                .bg(palette.elevated)
                .elevate(Elevation::Overlay, palette)
                .child(head)
                .children(body)
                .into_any_element(),
        )
    }

    fn chat_head(
        &self,
        (open, spectators): (bool, bool),
        unread: usize,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        h_flex()
            .id("chat-toggle")
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(text::online::CHAT)
            .aria_expanded(open)
            .gap(space::S)
            .px(space::M)
            .py(space::S)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                crate::prefs::set(cx, ViewPreference::ChatOpen(Some(!open)));
                this.read_chat(cx);
                cx.notify();
            }))
            .child(icon("message-circle").size(icon_size::MEDIUM))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(text::online::CHAT),
            )
            .when(unread > 0, |head| {
                head.child(widgets::badge(unread.to_string(), Look::Primary, palette))
            })
            .child(div().flex_1())
            .when(open, |head| {
                head.child(
                    Button::new("chat-spectators")
                        .small()
                        .size(kchess_ui::widgets::ICON_TARGET)
                        .when(spectators, |button| button.primary())
                        .when(!spectators, |button| button.ghost())
                        .icon(icon("users"))
                        .tooltip(text::online::ALSO_SHOW_MESSAGES_FROM_PEOPLE_WATCHING)
                        .accessibility_label(text::online::SPECTATOR_MESSAGES)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            crate::prefs::set(
                                cx,
                                ViewPreference::ChatSpectators(Some(!spectators)),
                            );
                            this.read_chat(cx);
                            cx.notify();
                        })),
                )
            })
            .child(
                if open {
                    icon("chevron-down")
                } else {
                    icon("chevron-up")
                }
                .size(px(16.)),
            )
    }

    fn chat_body(
        &self,
        lines: &[ChatEntry],
        presets: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let typed = !self.chat_input.read(cx).value().trim().is_empty();
        v_flex()
            .gap(space::S)
            .px(space::M)
            .pb(space::M)
            .child(widgets::chat_log(
                "chat-log",
                lines
                    .iter()
                    .map(|line| widgets::ChatRow {
                        user: line.user.clone().unwrap_or_default().into(),
                        text: line.text.clone().unwrap_or_default().into(),
                        muted: !line.players(),
                    })
                    .collect(),
                px(200.),
                palette,
            ))
            .when(presets, |body| {
                body.child(
                    h_flex().flex_wrap().gap(space::XS).children(
                        LICHESS_QUICK_MESSAGES
                            .iter()
                            .enumerate()
                            .map(|(index, preset)| {
                                Button::new(("chat-preset", index))
                                    .small()
                                    .ghost()
                                    .label(*preset)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.send_chat(Some(preset.as_str()), window, cx)
                                    }))
                            }),
                    ),
                )
            })
            .child(
                h_flex()
                    .gap(space::S)
                    .child(
                        div().flex_1().child(
                            Input::new(&self.chat_input)
                                .small()
                                .aria_label(text::online::CHAT_MESSAGE),
                        ),
                    )
                    .child(
                        Button::new("chat-send")
                            .small()
                            .size(kchess_ui::widgets::ICON_TARGET)
                            .primary()
                            .icon(icon("send"))
                            .accessibility_label(text::online::SEND)
                            .disabled(!typed)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.send_chat(None, window, cx)),
                            ),
                    ),
            )
    }
}
