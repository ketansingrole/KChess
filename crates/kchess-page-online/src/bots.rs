use gpui_kit::component::button::Button;
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::types::OnlineBot;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use kchess_ui_app::loading::Loading;

use super::OnlinePage;
use crate::theme::Palette;
use crate::widgets;
use kchess_ui::icon;
use kchess_ui_app::core::AppCore;
use kchess_ui_data::player_search::player_link;

const FIRST_BOTS_SHOWN: usize = 8;

#[derive(Default)]
pub(super) struct Bots {
    list: Vec<OnlineBot>,
    loading: Loading,
    all: bool,
}

pub(super) fn ratings(bot: &OnlineBot) -> String {
    [
        (text::SPEED_BLITZ, bot.blitz),
        (text::SPEED_RAPID, bot.rapid),
        (text::SPEED_CLASSICAL, bot.classical),
    ]
    .into_iter()
    .filter_map(|(speed, rating)| rating.map(|rating| format!("{speed} {rating}")))
    .collect::<Vec<_>>()
    .join(" · ")
}

impl Bots {
    pub(super) fn unanswered(&self) -> bool {
        self.loading.unanswered()
    }
}

impl OnlinePage {
    pub(super) fn load_bots(&mut self, cx: &mut Context<Self>) {
        let request = cx.global::<AppCore>().lookup(calls::OnlineBots {});
        self.bots.loading.load(
            cx,
            "online-game",
            |page| &mut page.bots.loading,
            request,
            |page, answer, _| {
                if let Ok(list) = answer {
                    page.bots.list = list;
                }
            },
        );
    }

    pub(super) fn bot_list(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let bots = &self.bots;
        let shown = if bots.all {
            bots.list.len()
        } else {
            FIRST_BOTS_SHOWN
        };
        let mut card = widgets::card(palette)
            .gap(space::S)
            .child(widgets::heading(text::online::BOTS, palette));
        if let Some(error) = bots.loading.error() {
            return card.child(widgets::retry_line(
                "online-bots-retry",
                error,
                palette.error,
                cx.listener(|page, _, _, cx| page.load_bots(cx)),
            ));
        }
        if bots.list.is_empty() {
            return card.child(if bots.loading.busy() {
                widgets::loading_rows(
                    "online-bots-loading",
                    text::online::LOADING_BOTS,
                    3,
                    palette,
                )
                .into_any_element()
            } else {
                widgets::hint(text::online::NO_BOTS_ONLINE, palette).into_any_element()
            });
        }
        for (index, bot) in bots.list.iter().take(shown).enumerate() {
            let name = bot.username.clone();
            card = card.child(
                h_flex()
                    .gap(space::S)
                    .py(space::S_NUDGE)
                    .border_t_1()
                    .border_color(palette.border)
                    .text_size(font::BODY)
                    .child(icon("bot").size(icon_size::MEDIUM).flex_none())
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .gap(space::XS)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(player_link(
                                        ("online-bot", index),
                                        bot.username.clone(),
                                        palette.primary,
                                    )),
                            )
                            .child(widgets::caption(ratings(bot), palette)),
                    )
                    .child(
                        Button::new(("online-bot-challenge", index))
                            .small()
                            .outline()
                            .icon(icon("swords"))
                            .label(text::online::CHALLENGE)
                            .on_click(cx.listener(move |page, _, window, cx| {
                                page.challenge(&name, window, cx)
                            })),
                    ),
            );
        }
        card.when(bots.list.len() > FIRST_BOTS_SHOWN, |card| {
            card.child(
                widgets::text_button("online-bots-all")
                    .label(if bots.all {
                        text::online::SHOW_LESS
                    } else {
                        text::SHOW_ALL
                    })
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.bots.all = !page.bots.all;
                        cx.notify();
                    })),
            )
        })
    }
}
