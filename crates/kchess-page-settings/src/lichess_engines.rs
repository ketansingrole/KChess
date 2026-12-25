use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use super::SettingsPage;
use crate::name_dialog::NameDialog;
use crate::theme::Palette;
use crate::widgets;
use kchess_ui::icon;
use kchess_ui_app::lichess_engines::{self, Registered};

fn rename(registered: Registered, window: &mut Window, cx: &mut App) {
    NameDialog::open(
        text::settings::RENAME_ENGINE,
        &registered.engine.name.clone(),
        text::settings::RENAME,
        window,
        cx,
        move |name, dialog, window, cx| {
            if name.chars().count() < 3 {
                dialog.update(cx, |dialog, cx| {
                    dialog.fail(text::settings::NAMES_ARE_3_CHARACTERS_OR_MORE, cx)
                });
                return;
            }
            window.close_dialog(cx);
            lichess_engines::handle(cx).update(cx, |engines, cx| {
                engines.rename(&registered, name, window, cx)
            });
        },
    );
}

fn ask_delete(registered: Registered, window: &mut Window, cx: &mut App) {
    widgets::confirm_danger(
        window,
        cx,
        text::settings::delete_2(&registered.engine.name),
        text::settings::LICHESS_WILL_NO_LONGER_OFFER_IT,
        text::settings::DELETE,
        move |window, cx| {
            let registered = registered.clone();
            lichess_engines::handle(cx)
                .update(cx, |engines, cx| engines.delete(&registered, window, cx));
        },
    );
}

fn engine_buttons(registered: &Registered, busy: bool, palette: &Palette) -> Vec<AnyElement> {
    let engine = &registered.engine;
    let id = &engine.id;
    let (to_rename, to_delete) = (registered.clone(), registered.clone());
    vec![
        Button::new(SharedString::from(format!("lichess-engine-rename-{id}")))
            .ghost()
            .small()
            .icon(icon("pencil"))
            .label(text::settings::RENAME)
            .accessibility_label(SharedString::from(text::settings::rename_2(&engine.name)))
            .disabled(busy)
            .on_click(move |_, window, cx| rename(to_rename.clone(), window, cx))
            .into_any_element(),
        Button::new(SharedString::from(format!("lichess-engine-delete-{id}")))
            .ghost()
            .small()
            .icon(icon("trash-2"))
            .label(text::settings::DELETE)
            .accessibility_label(SharedString::from(text::settings::delete_3(&engine.name)))
            .text_color(palette.error)
            .disabled(busy)
            .on_click(move |_, window, cx| ask_delete(to_delete.clone(), window, cx))
            .into_any_element(),
    ]
}

fn register_buttons(
    accounts: &[String],
    reconnect: &[String],
    several: bool,
    (busy, loading): (bool, bool),
) -> Vec<AnyElement> {
    accounts
        .iter()
        .filter(|account| !reconnect.contains(account))
        .map(|account| {
            let name = account.clone();
            Button::new(SharedString::from(format!(
                "lichess-engine-register-{account}"
            )))
            .outline()
            .small()
            .icon(icon("plus"))
            .label(if several {
                SharedString::from(text::settings::register_on(account))
            } else {
                text::settings::REGISTER_THIS_COMPUTER.text()
            })
            .loading(busy)
            .disabled(busy || loading)
            .on_click(move |_, window, cx| {
                let name = name.clone();
                lichess_engines::handle(cx)
                    .update(cx, |engines, cx| engines.register(name, window, cx));
            })
            .into_any_element()
        })
        .collect()
}

impl SettingsPage {
    pub(super) fn lichess_engines(&self, cx: &mut Context<Self>, palette: &Palette) -> Option<Div> {
        let accounts = kchess_ui_app::accounts::handle(cx).read(cx).connected();
        if accounts.is_empty() {
            return None;
        }
        let model = lichess_engines::handle(cx).read(cx);
        let busy = model.busy;
        let serving = model.serving;
        let engines = model.engines.clone().unwrap_or_default();
        let reconnect = model.reconnect.clone();
        let error = model.error.as_ref().map(text::said);
        let loading = model.engines.is_none();
        let several = accounts.len() > 1;
        let mut rows = self.rows();
        for registered in &engines {
            let engine = &registered.engine;
            let description = text::settings::threads_mb(
                &(if several {
                    format!("@{} · ", registered.account)
                } else {
                    String::new()
                }),
                engine.max_threads,
                engine.max_hash,
            );
            let buttons = engine_buttons(registered, busy, palette);
            rows.rows.push(
                self.engine_option(
                    engine.name.clone(),
                    description,
                    engine
                        .here
                        .then_some(text::settings::THIS_COMPUTER.as_str()),
                    buttons,
                    palette,
                ),
            );
        }
        if engines.iter().any(|registered| registered.engine.here) {
            rows = rows.row(
                text::settings::ANSWER_ANALYSIS_REQUESTS,
                Some(text::settings::LICHESS_ANALYSES_WITH_THIS_COMPUTERS_ENGINE.into()),
                Switch::new("lichess-engine-serve")
                    .large()
                    .checked(serving)
                    .disabled(busy)
                    .accessibility_label(text::settings::ANSWER_ANALYSIS_REQUESTS)
                    .on_click(|on, window, cx| {
                        let on = *on;
                        lichess_engines::handle(cx)
                            .update(cx, |engines, cx| engines.serve(on, window, cx));
                    }),
                None,
                palette,
            );
        }
        let registers = register_buttons(&accounts, &reconnect, several, (busy, loading));
        let status = if loading {
            Some(text::settings::LOADING.into())
        } else if engines.is_empty() {
            Some(text::settings::NONE_REGISTERED.into())
        } else {
            None
        };
        let header = v_flex()
            .gap(space::M)
            .child(
                h_flex()
                    .justify_between()
                    .gap(space::M)
                    .flex_wrap()
                    .child(widgets::setting_info(
                        text::settings::LICHESS_ENGINES,
                        status,
                        palette,
                    ))
                    .child(h_flex().gap(space::S).flex_wrap().children(registers)),
            )
            .children(reconnect.iter().map(|account| {
                widgets::reconnect_banner(
                    SharedString::from(format!("lichess-engine-reconnect-{account}")),
                    text::settings::connect_again_to_allow_lichess_engines(account),
                    false,
                )
            }))
            .when_some(error, |header, error| {
                header.child(
                    div()
                        .text_size(font::SMALL)
                        .text_color(palette.error)
                        .child(error),
                )
            });
        Some(rows.card_under(Some(header.into_any_element()), palette))
    }
}
