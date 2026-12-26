use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use super::{ErrorKind, State};
use crate::theme::{Palette, radii};
use kchess_ui::icon;

pub(crate) struct Bar {
    pub id: &'static str,
    pub owner: u64,
    pub enabled: bool,
    pub active: bool,
    pub hint: SharedString,
    pub feedback: Option<SharedString>,
    pub heard: Option<SharedString>,
    pub extra: Vec<AnyElement>,
    pub inline: bool,
}

fn status(bar: &Bar, cx: &App) -> Option<(SharedString, bool)> {
    let voice = super::handle(cx).read(cx);
    if voice.owner() != Some(bar.owner) || !bar.enabled {
        return None;
    }
    let push = crate::settings::frontend(cx).voice_push_to_talk;
    let line: SharedString = match voice.state {
        State::Error => voice.error.as_ref().map_or_else(
            || text::audio::VOICE_INPUT_UNAVAILABLE.into(),
            |(text, _)| text.clone().into(),
        ),
        _ if !voice.partial.is_empty() => text::audio::hearing(&voice.partial).into(),
        _ if bar.feedback.is_some() => bar.feedback.clone().unwrap_or_default(),
        _ if bar.heard.is_some() => {
            text::audio::heard(bar.heard.clone().unwrap_or_default()).into()
        }
        State::Loading => voice.preparing.clone().into(),
        _ if !bar.active => text::audio::READY_FOR_YOUR_NEXT_TURN_OR.into(),
        _ if push => text::audio::HOLD_SPACE_TO_SPEAK.into(),
        _ => text::audio::listening(&bar.hint).into(),
    };
    Some((line, voice.state == State::Error))
}

pub(crate) fn voice_line(bar: &Bar, cx: &App) -> Option<AnyElement> {
    let palette = *cx.global::<Palette>();
    let actions = recovery(bar.id, cx);
    status(bar, cx).map(|(line, error)| {
        h_flex()
            .gap(space::S)
            .flex_wrap()
            .child(
                div()
                    .id((bar.id, 4usize))
                    .test_support()
                    .role(Role::Status)
                    .aria_label(line.clone())
                    .flex_1()
                    .min_w(px(160.))
                    .text_size(font::SMALL)
                    .text_color(if error {
                        palette.error
                    } else {
                        palette.text_muted
                    })
                    .child(line),
            )
            .children(actions)
            .into_any_element()
    })
}

fn recovery(id: &'static str, cx: &App) -> Vec<AnyElement> {
    let voice = super::handle(cx).read(cx);
    if voice.state != State::Error {
        return Vec::new();
    }
    let denied = matches!(voice.error, Some((_, ErrorKind::Denied)));
    let privacy = crate::microphone::privacy_settings().filter(|_| denied);
    let mut actions = Vec::new();
    if let Some(url) = privacy {
        actions.push(
            Button::new((id, 1usize))
                .small()
                .outline()
                .icon(icon("settings-2"))
                .label(text::audio::PRIVACY_SETTINGS)
                .on_click(move |_, _, cx| cx.open_url(url))
                .into_any_element(),
        );
    }
    actions.push(
        crate::widgets::try_again_beside((id, 2usize))
            .on_click(|_, _, cx| super::handle(cx).update(cx, |voice, cx| voice.retry(cx)))
            .into_any_element(),
    );
    actions
}

pub(crate) fn voice_bar(
    bar: Bar,
    toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let palette = *cx.global::<Palette>();
    let voice = super::handle(cx).read(cx);
    let mine = voice.owner() == Some(bar.owner) && bar.enabled;
    let state = if mine { voice.state } else { State::Off };
    let push = crate::settings::frontend(cx).voice_push_to_talk;
    let line = status(&bar, cx).filter(|_| bar.inline);
    let enabled = bar.enabled;
    let mut toggle = Some(
        Button::new((bar.id, 0usize))
            .small()
            .when(enabled, |button| button.primary())
            .when(!enabled, |button| button.ghost())
            .map(|button| match state {
                State::Loading => {
                    crate::widgets::spinner(crate::widgets::SpinnerSize::BesideText).on(button, cx)
                }
                State::Error => button.icon(icon("mic-off")),
                _ => button.icon(icon("mic")),
            })
            .label(text::audio::VOICE)
            .tooltip(if enabled {
                text::audio::TURN_OFF_VOICE_INPUT
            } else {
                text::audio::VOICE_INPUT_SPEAK_YOUR_MOVES
            })
            .accessibility_label(text::audio::VOICE_INPUT)
            .on_click(move |_, window, cx| toggle(!enabled, window, cx)),
    );
    h_flex()
        .id(bar.id)
        .gap(space::S)
        .min_w_0()
        .text_size(font::SMALL)
        .when(bar.inline, |row| row.children(toggle.take()))
        .when(mine, |row| {
            row.when(state == State::Listening, |row| {
                row.child(
                    div()
                        .w(px(36.))
                        .h(px(6.))
                        .rounded_full()
                        .bg(palette.accented)
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(palette.primary)
                                .w(relative(voice.level.max(0.04))),
                        ),
                )
            })
            .children(line.map(|(line, error)| {
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(if error {
                        palette.error
                    } else {
                        palette.text_muted
                    })
                    .child(line)
            }))
            .children(bar.extra)
            .when(bar.inline, |row| row.children(recovery(bar.id, cx)))
            .when(
                push && bar.active && matches!(state, State::Paused | State::Listening),
                |row| {
                    row.child(
                        div()
                            .id((bar.id, 3usize))
                            .px(space::M)
                            .py(space::XS)
                            .rounded(radii::BOX)
                            .border_1()
                            .border_color(palette.border)
                            .when(state == State::Listening, |hold| hold.bg(palette.accented))
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                super::handle(cx).update(cx, |voice, cx| voice.talk(true, cx))
                            })
                            .on_mouse_up(MouseButton::Left, |_, _, cx| {
                                super::handle(cx).update(cx, |voice, cx| voice.talk(false, cx))
                            })
                            .on_mouse_up_out(MouseButton::Left, |_, _, cx| {
                                super::handle(cx).update(cx, |voice, cx| voice.talk(false, cx))
                            })
                            .child(text::audio::HOLD_TO_SPEAK),
                    )
                },
            )
        })
        .children(toggle)
        .into_any_element()
}
