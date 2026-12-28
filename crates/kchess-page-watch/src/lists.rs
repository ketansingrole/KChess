use super::*;
use kchess_contracts::types::FEATURED_CHANNEL;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;

impl WatchPage {
    pub(super) fn channel_list(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let disabled = Self::playing_own_game(cx);
        let current = match &self.target {
            Some(Target::Channel(channel)) => Some(channel.clone()),
            _ => None,
        };
        let header = h_flex()
            .justify_between()
            .px(space::S)
            .child(widgets::heading(text::watch::CHANNELS, palette))
            .child(
                Button::new("watch-channels-refresh")
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("refresh-cw"))
                    .accessibility_label(text::watch::REFRESH_CHANNELS)
                    .on_click(cx.listener(|this, _, _, cx| this.load_channels(cx))),
            );
        let failed = self
            .channels_error
            .as_ref()
            .map(text::said)
            .filter(|_| self.channels.is_empty());
        let featured = std::iter::once(TvChannel {
            key: FEATURED_CHANNEL.into(),
            label: text::watch::FEATURED.into(),
            game_id: None,
            player: None,
        });
        list_card(palette)
            .child(header)
            .children(failed.map(|error| {
                div()
                    .px(space::S)
                    .text_size(font::SMALL)
                    .text_color(palette.error)
                    .child(error)
            }))
            .child(
                v_flex()
                    .id("watch-channel-list")
                    .gap(space::XXS)
                    .overflow_y_scroll()
                    .children(
                        featured
                            .chain(self.channels.iter().cloned())
                            .enumerate()
                            .map(|(index, channel)| {
                                channel_row(
                                    index,
                                    channel,
                                    current.as_deref(),
                                    disabled,
                                    palette,
                                    cx,
                                )
                            }),
                    ),
            )
    }

    pub(super) fn friends_list(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let friends = crate::accounts::handle(cx).read(cx).tracked();
        let online = friends
            .iter()
            .filter(|friend| {
                self.presence
                    .get(&friend.username.to_lowercase())
                    .is_some_and(|p| p.online)
            })
            .count();
        let playing: Vec<(String, Option<String>)> = friends
            .iter()
            .filter_map(|friend| {
                let name = friend.username.as_str();
                let presence = self.presence.get(&name.to_lowercase())?;
                presence
                    .playing
                    .then(|| (name.to_string(), presence.playing_id.clone()))
            })
            .collect();
        let header = h_flex()
            .justify_between()
            .items_start()
            .px(space::S)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(widgets::heading(
                        text::watch::FOLLOWED_PLAYERS_PLAYING_NOW,
                        palette,
                    ))
                    .child(widgets::hint(
                        if friends.is_empty() {
                            text::watch::FOLLOW_PLAYERS_ON_THE_FOLLOWING_PAGE.to_string()
                        } else {
                            text::watch::of_online(online, friends.len())
                        },
                        palette,
                    )),
            )
            .child(
                Button::new("watch-friends-refresh")
                    .ghost()
                    .small()
                    .size(px(24.))
                    .icon(icon("refresh-cw"))
                    .accessibility_label(text::watch::REFRESH_FOLLOWED_PLAYERS)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_presence(cx);
                        this.follow_players_games(cx);
                    })),
            );
        list_card(palette)
            .child(header)
            .children(self.presence_error.clone().map(|error| {
                div()
                    .px(space::S)
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(text::watch::could_not_refresh_followed_players(text::said(
                        &error,
                    )))
            }))
            .children(self.games.following_error.as_ref().map(|error| {
                div()
                    .id("watch-following-error")
                    .test_support()
                    .px(space::S)
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(text::said(error))
            }))
            .children(self.games.following_reconnecting.as_ref().map(|said| {
                div().px(space::S).child(crate::draw::reconnecting_line(
                    "watch-following-reconnecting",
                    said,
                    palette,
                ))
            }))
            .when(
                playing.is_empty()
                    && self.games.following.is_empty()
                    && !friends.is_empty()
                    && self.presence_error.is_none(),
                |card| {
                    card.child(
                        div()
                            .id("watch-friends-none")
                            .test_support()
                            .px(space::S)
                            .child(widgets::hint(
                                text::watch::NO_FOLLOWED_PLAYER_IS_PLAYING_RIGHT,
                                palette,
                            )),
                    )
                },
            )
            .children(self.following_rows(playing, cx, palette))
    }
}

pub(super) fn list_card(palette: &Palette) -> Div {
    widgets::card(palette)
        .px(space::M)
        .py(space::L)
        .gap(space::S)
        .w(px(240.))
        .flex_none()
}

fn channel_row(
    index: usize,
    channel: TvChannel,
    current: Option<&str>,
    disabled: bool,
    palette: &Palette,
    cx: &Context<WatchPage>,
) -> impl IntoElement + use<> {
    let key = channel.key.clone();
    let chosen = current == Some(key.as_str());
    let sub = match &channel.player {
        Some(player) => player_label(player.title.as_deref(), &player.name, player.rating),
        None if key == FEATURED_CHANNEL => text::watch::LICHESS_TV.into(),
        None => text::watch::NO_GAME.into(),
    };
    h_flex()
        .id(("watch-channel", index))
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(text::said(&channel.label))
        .aria_selected(chosen)
        .gap(space::M)
        .p(space::S)
        .rounded(radii::BOX)
        .when(chosen, |row| {
            row.bg(crate::theme::tint(
                palette.primary,
                kchess_ui::theme::Tint::Light,
            ))
        })
        .when(disabled, |row| {
            row.opacity(kchess_ui::theme::fade::DISABLED)
        })
        .when(!disabled, |row| {
            let key = key.clone();
            row.cursor_pointer()
                .pressable(palette)
                .on_click(cx.listener(move |this, _, _, cx| this.watch_channel(key.clone(), cx)))
        })
        .child(
            channel_icon(&key)
                .size(icon_size::LARGE)
                .flex_none()
                .text_color(if chosen {
                    palette.primary
                } else {
                    palette.text_muted
                }),
        )
        .child(
            v_flex()
                .min_w_0()
                .child(
                    div()
                        .text_label()
                        .truncate()
                        .child(text::said(&channel.label)),
                )
                .child(
                    div()
                        .text_size(font::SMALL)
                        .text_color(palette.text_muted)
                        .truncate()
                        .child(sub),
                ),
        )
}
