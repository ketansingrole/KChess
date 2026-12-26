use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::*;
use kchess_contracts::CoreError;
use kchess_contracts::calls;
use kchess_contracts::check::{GameId, OnlineGameOptions, Username};
use kchess_contracts::types::{ChallengeColor, GameLinks, OnlineOptions, Reply};
use kchess_ui::direction::h_flex;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui_app::loading::Loading;

use super::OnlinePage;
use crate::theme::Palette;
use crate::widgets;
use kchess_ui::icon;
use kchess_ui_app::core::AppCore;

#[derive(Default)]
pub(super) struct GameLink {
    links: Option<(String, GameLinks)>,
    request: Loading,
    reconnect: Option<String>,
}

fn link_options(form: &crate::state::Form, account: String) -> Result<OnlineOptions, CoreError> {
    Ok(OnlineOptions {
        color: ChallengeColor::Random,
        target: None,
        ai_level: None,
        ..form.options(Some(account))?
    })
}

impl OnlinePage {
    fn create_game_link(&mut self, cx: &mut Context<Self>) {
        let account = crate::accounts::handle(cx)
            .read(cx)
            .active(cx)
            .unwrap_or_default();
        if account.is_empty() || self.game_link.request.busy() {
            return;
        }
        let options = link_options(&crate::state::handle(cx).read(cx).form, account.clone());
        self.game_link.reconnect = None;
        let core = cx.global::<AppCore>();
        let request = options
            .and_then(OnlineGameOptions::new)
            .map(|options| core.request(calls::CreateGameLink { options }));
        let request = async move { request?.await };
        self.game_link.request.load(
            cx,
            "online-game",
            |page| &mut page.game_link.request,
            request,
            move |page, answer, _| match answer {
                Ok(Reply::Done(links)) => page.game_link.links = Some((account, links)),
                Ok(Reply::NeedsReconnect) => page.game_link.reconnect = Some(account),
                Err(_) => {}
            },
        );
        cx.notify();
    }

    pub(super) fn cancel_game_link(&mut self, cx: &mut Context<Self>) {
        let Some((account, links)) = self.game_link.links.clone() else {
            return;
        };
        self.game_link.reconnect = None;
        let request = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::CancelGameLink {
                account: Username::new(account.clone())?,
                id: GameId::new(links.id)?,
            })
        }));
        self.game_link.request.load(
            cx,
            "online-game",
            |page| &mut page.game_link.request,
            request,
            move |page, answer, _| match answer {
                Ok(Reply::Done(_)) => page.game_link.links = None,
                Ok(Reply::NeedsReconnect) => page.game_link.reconnect = Some(account),
                Err(_) => {}
            },
        );
        cx.notify();
    }

    pub(super) fn game_link_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let link = &self.game_link;
        let busy = link.request.busy();
        let mut card = if link.links.is_none() {
            v_flex().gap(space::S)
        } else {
            widgets::card(palette)
                .gap(space::S)
                .child(widgets::heading(text::online::GAME_LINK, palette))
        };
        match &link.links {
            None => {
                card = card.child(
                    Button::new("online-game-link")
                        .outline()
                        .w_full()
                        .icon(icon("link"))
                        .label(text::online::CREATE_A_GAME_LINK)
                        .loading(busy)
                        .on_click(cx.listener(|page, _, _, cx| page.create_game_link(cx))),
                );
            }
            Some((_, links)) => {
                use text::online::{
                    ANYONE, COPY_BLACKS_LINK, COPY_THE_GAME_LINK, COPY_WHITES_LINK,
                };
                let rows = [
                    (ANYONE, links.url.clone(), COPY_THE_GAME_LINK),
                    (text::SIDE_WHITE, links.url_white.clone(), COPY_WHITES_LINK),
                    (text::SIDE_BLACK, links.url_black.clone(), COPY_BLACKS_LINK),
                ];
                for (index, (label, url, copy)) in rows.into_iter().enumerate() {
                    let copied = url.clone();
                    card = card.child(
                        h_flex()
                            .gap(space::S)
                            .text_size(font::BODY)
                            .child(
                                div()
                                    .w(px(56.))
                                    .flex_none()
                                    .text_color(palette.text_muted)
                                    .child(label),
                            )
                            .child(div().flex_1().min_w_0().truncate().child(url))
                            .child(
                                Button::new(("online-link-copy", index))
                                    .small()
                                    .size(kchess_ui::widgets::ICON_TARGET)
                                    .ghost()
                                    .icon(icon("copy"))
                                    .accessibility_label(copy)
                                    .on_click(move |_, window, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copied.clone(),
                                        ));
                                        window.push_notice(text::online::LINK_COPIED, cx);
                                    }),
                            ),
                    );
                }
                card = card.child(
                    Button::new("online-link-cancel")
                        .small()
                        .outline()
                        .danger()
                        .icon(icon("x"))
                        .label(text::online::CANCEL_LINK)
                        .loading(busy)
                        .on_click(cx.listener(|_, _, window, cx| {
                            let page = cx.entity().downgrade();
                            widgets::confirm(
                                window,
                                cx,
                                gpui_kit::component::button::ButtonVariant::Danger,
                                text::online::CANCEL_THIS_GAME_LINK,
                                text::online::NOBODY_CAN_JOIN_THE_GAME_THROUGH,
                                (text::online::CANCEL_LINK, text::online::KEEP_LINK),
                                move |_, cx| {
                                    page.update(cx, |page, cx| page.cancel_game_link(cx)).ok();
                                },
                            );
                        })),
                );
            }
        }
        if let Some(account) = &link.reconnect {
            card = card.child(widgets::reconnect_banner(
                "online-link-reconnect",
                text::online::connect_again_to_allow_game_links(account),
                false,
            ));
        }
        card.children(link.request.error().map(|error| {
            div()
                .text_size(font::SMALL)
                .text_color(palette.error)
                .child(error)
        }))
    }
}
