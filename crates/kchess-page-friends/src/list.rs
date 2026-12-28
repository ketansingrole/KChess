use super::*;

impl FriendsPage {
    pub(super) fn row(
        &self,
        friend: &Account,
        accounts: &Accounts,
        index: usize,
        palette: &Palette,
    ) -> AnyElement {
        let name = friend.username.clone();
        let profile = self.profiles.get(&key(&name)).cloned().unwrap_or_default();
        let presence = self.status.get(&key(&name)).cloned();
        let kept = accounts.stored(&name);
        let rating = |perf: &str| {
            profile
                .perfs
                .get(perf)
                .and_then(|perf| perf.rating)
                .map_or_else(|| "—".to_string(), |rating| rating.to_string())
        };
        let versus = self
            .versus
            .get(&key(&name))
            .map(|versus| format!("{}W {}L {}D", versus.win, versus.loss, versus.draw));
        let playing = presence.as_ref().is_some_and(|presence| presence.playing);
        let synced = friend.last_synced_at.map(|at| at as f64);
        let new_badge = profile.has_games_since(friend.synced_play_time).then(|| {
            div()
                .id(("friend-new-games", index))
                .test_support()
                .tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(
                        text::friends::NEW_GAMES_TO_SYNC.text(),
                    )
                    .build(window, cx)
                })
                .child(widgets::badge(text::friends::NEW, Look::Primary, palette))
        });
        let cell = |width: f32| div().w(px(width)).text_center();
        h_flex()
            .id(("friend", index))
            .gap(space::M)
            .px(space::M)
            .py(space::S)
            .border_t_1()
            .border_color(palette.border)
            .text_size(font::BODY)
            .child(self.render_identity(&name, index, palette))
            .child(
                cell(60.)
                    .text_color(palette.text_muted)
                    .child(rating("bullet")),
            )
            .child(cell(60.).child(rating("blitz")))
            .child(cell(60.).child(rating("rapid")))
            .child(
                cell(70.)
                    .text_color(palette.text_muted)
                    .child(rating("classical")),
            )
            .child(cell(100.).child(versus.unwrap_or_else(|| "—".into())))
            .child(synced_column(
                kept,
                synced,
                new_badge.map(IntoElement::into_any_element),
                palette,
            ))
            .child(friend_actions(
                friend,
                index,
                playing,
                kept,
                accounts.syncing(),
            ))
            .into_any_element()
    }

    pub(super) fn render_identity(&self, name: &str, index: usize, palette: &Palette) -> Div {
        let profile = self.profiles.get(&key(name)).cloned().unwrap_or_default();
        let presence = self.status.get(&key(name)).cloned();
        let (label, dot) = match &presence {
            None => (text::friends::STATUS_UNKNOWN, palette.text_muted),
            Some(presence) if presence.playing => (text::friends::PLAYING_NOW, palette.success),
            Some(presence) if presence.online => (text::friends::ONLINE, palette.success),
            Some(_) => (text::OFFLINE, palette.border_accented),
        };
        let seen = presence
            .as_ref()
            .filter(|presence| !presence.online)
            .and(profile.seen_at)
            .map(|seen| text::friends::seen(widgets::time_since(seen as f64)));
        h_flex()
            .flex_1()
            .min_w(px(180.))
            .gap(space::S)
            .child(widgets::initials(name, 30., palette))
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap(space::S)
                            .child(
                                div()
                                    .id(("friend-name", index))
                                    .test_support()
                                    .role(Role::Link)
                                    .keyboard_focus(palette.primary)
                                    .aria_label(format!("@{name}"))
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .cursor_pointer()
                                    .pressable_link()
                                    .on_click({
                                        let name = name.to_string();
                                        move |_, window, cx| {
                                            player_search::open_player(&name, window, cx)
                                        }
                                    })
                                    .child(format!("@{name}")),
                            )
                            .children(
                                profile
                                    .title
                                    .clone()
                                    .map(|title| widgets::badge(title, Look::Primary, palette)),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(space::S)
                            .text_size(font::SMALL)
                            .text_color(palette.text_muted)
                            .child(div().size(px(7.)).rounded_full().bg(dot))
                            .child(label)
                            .children(seen),
                    ),
            )
    }

    pub(super) fn header_actions(
        &self,
        friends: &[Account],
        accounts: &Accounts,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let syncing = accounts.syncing();
        let new_games = friends
            .iter()
            .filter(|friend| {
                self.profiles
                    .get(&key(&friend.username))
                    .is_some_and(|profile| profile.has_games_since(friend.synced_play_time))
            })
            .count();
        let has_connected = !accounts.connected().is_empty();
        let mut actions = Vec::new();
        if has_connected {
            actions.push(
                Button::new("friends-import")
                    .outline()
                    .icon(icon("download"))
                    .label(text::friends::IMPORT_FROM_LICHESS)
                    .tooltip(text::friends::ADDS_PLAYERS_WITHOUT_DOWNLOADING_THEIR_GAMES)
                    .on_click(cx.listener(|this, _, window, cx| this.open_import(window, cx)))
                    .into_any_element(),
            );
        }
        if !friends.is_empty() {
            actions.push(
                Button::new("friends-sync")
                    .outline()
                    .icon(icon("refresh-cw"))
                    .label(match new_games {
                        0 => text::friends::SYNC_ALL.to_string(),
                        count => text::friends::sync_all_new(count),
                    })
                    .when(new_games > 0, |button| {
                        button.tooltip(match new_games {
                            1 => text::friends::N1_PLAYER_HAS_NEW_GAMES.to_string(),
                            count => text::friends::players_have_new_games(count),
                        })
                    })
                    .loading(syncing)
                    .disabled(syncing)
                    .on_click(|_, window, cx| sync_all(window, cx))
                    .into_any_element(),
            );
        }
        actions
    }

    pub(super) fn render_list_top(
        &self,
        friends: &[Account],
        accounts: &Accounts,
        palette: &Palette,
    ) -> AnyElement {
        let online_count = friends
            .iter()
            .filter(|friend| rank(&friend.username, &self.status) < 2)
            .count();
        let names = || friends.iter().map(|friend| friend.username.as_str());
        let stored = names()
            .map(|name| accounts.stored(name).map(|(_, stored)| stored))
            .sum::<Option<f64>>();
        let downloaded = names().map(|name| accounts.downloaded(name)).sum::<f64>();
        let head_cell =
            |text: &'static str, width: f32| div().w(px(width)).text_center().child(text);
        v_flex()
            .gap(space::S)
            .child(
                h_flex()
                    .gap(space::S)
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child(text::friends::players_summary(
                        text::Count::from(friends.len()),
                        online_count,
                        stored.map_or_else(|| "…".into(), widgets::format_bytes),
                        widgets::format_bytes(downloaded),
                    ))
                    .when(self.loading, |row| {
                        row.child(widgets::spinner(widgets::SpinnerSize::BesideText))
                    }),
            )
            .child(
                widgets::card_part(widgets::CardPart::Top, palette)
                    .p_0()
                    .child(
                        h_flex()
                            .gap(space::M)
                            .px(space::M)
                            .py(space::S)
                            .text_size(font::SMALL)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.text_muted)
                            .border_b_1()
                            .border_color(palette.border)
                            .child(div().flex_1().min_w(px(180.)).child(text::friends::PLAYER))
                            .child(head_cell(text::SPEED_BULLET.as_str(), 60.))
                            .child(head_cell(text::SPEED_BLITZ.as_str(), 60.))
                            .child(head_cell(text::SPEED_RAPID.as_str(), 60.))
                            .child(head_cell(text::SPEED_CLASSICAL.as_str(), 70.))
                            .child(head_cell(text::friends::YOU_VS_THEM.as_str(), 100.))
                            .child(div().w(px(130.)).child(text::friends::SYNCED))
                            .child(div().w(px(218.))),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_item(
        &mut self,
        listed: &[Account],
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = *cx.global::<Palette>();
        let sides = side_padding(window);
        if index == 0 {
            return div()
                .pt(PAGE_TOP)
                .px(sides)
                .child(self.render_head(listed, cx, &palette))
                .into_any_element();
        }
        if index > listed.len() {
            let shown = !listed.is_empty();
            return div()
                .pb(PAGE_BOTTOM)
                .px(sides)
                .child(
                    v_flex()
                        .gap(space::XL)
                        .when(shown, |foot| {
                            foot.child(
                                widgets::card_part(widgets::CardPart::Bottom, &palette)
                                    .p_0()
                                    .pb(space::XS),
                            )
                        })
                        .children(self.timeline_card(window, cx, &palette)),
                )
                .into_any_element();
        }
        let handle = cx.global::<AccountsHandle>().0.clone();
        let accounts = handle.read(cx);
        let row = listed
            .get(index - 1)
            .map(|friend| self.row(friend, accounts, index - 1, &palette));
        div()
            .px(sides)
            .child(
                widgets::card_part(widgets::CardPart::Middle, &palette)
                    .p_0()
                    .children(row),
            )
            .into_any_element()
    }

    pub(super) fn render_head(
        &mut self,
        friends: &[Account],
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let busy = accounts::handle(cx).read(cx).busy;
        let typed_name = self.input.read(cx).value().to_string();
        let search = player_search::name_search(
            player_search::NameSearch {
                id: "friends-match",
                field: widgets::search_input(
                    &self.input,
                    text::friends::LICHESS_USERNAME_TO_FOLLOW,
                )
                .when(busy, |field| {
                    field.suffix(widgets::spinner(widgets::SpinnerSize::BesideText))
                })
                .into_any_element(),
                typed: &typed_name,
                typed_hint: Some(text::friends::FOLLOW.as_str()),
                known: vec![player_search::NameGroup::new(
                    text::friends::RECENT.as_str(),
                    "friends-recent",
                    player_search::recent(kchess_contracts::types::GameSite::Lichess, cx),
                )],
                shown: None,
            },
            &self.names,
            |page: &mut Self| &mut page.names,
            |page, name, window, cx| page.pick(name, window, cx),
            palette,
            cx,
        );
        let handle = cx.global::<AccountsHandle>().0.clone();
        let accounts = handle.read(cx);
        let actions = self.header_actions(friends, accounts, cx);
        let header = v_flex()
            .gap(space::M)
            .child(player_search::centred_search(search))
            .when(!actions.is_empty(), |header| {
                header.child(h_flex().justify_row_end().gap(space::S).children(actions))
            });
        let body = if friends.is_empty() {
            widgets::card(palette)
                .child(widgets::empty_state(
                    icon("users"),
                    text::friends::FOLLOW_YOUR_FIRST_PLAYER,
                    text::friends::SEE_WHEN_THE_PLAYERS_YOU_FOLLOW,
                    palette,
                ))
                .into_any_element()
        } else {
            self.render_list_top(friends, accounts, palette)
        };
        v_flex().gap(space::XL).child(header).child(body)
    }

    pub(super) fn timeline_card(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<Div> {
        if Self::friends(cx).is_empty() || !network::online(cx) {
            return None;
        }
        let refreshing = self.timeline_loading.busy() && self.timeline.is_some();
        let card = widgets::card(palette).gap(space::S).child(
            h_flex()
                .gap(space::S)
                .child(widgets::heading(text::friends::TIMELINE, palette))
                .when(refreshing, |heading| {
                    heading.child(
                        div()
                            .id("friends-timeline-refreshing")
                            .test_support()
                            .role(Role::Status)
                            .aria_label(text::friends::LOADING)
                            .child(widgets::spinner(widgets::SpinnerSize::BesideText)),
                    )
                }),
        );
        Some(match (self.timeline_loading.error(), &self.timeline) {
            (Some(error), _) => {
                let page = cx.entity().downgrade();
                card.child(widgets::retry_line(
                    "friends-timeline-retry",
                    error.clone(),
                    palette.error,
                    move |_, _, cx| {
                        page.update(cx, |page, cx| page.load_timeline(cx)).ok();
                    },
                ))
            }
            (None, None) => card.child(widgets::loading_rows(
                "friends-timeline-loading",
                text::friends::LOADING,
                4,
                palette,
            )),
            (None, Some(entries)) if entries.is_empty() => {
                card.child(widgets::hint(text::friends::NOTHING_NEW, palette))
            }
            (None, Some(entries)) => card
                .child(activity::activity_list(
                    "friends-timeline",
                    &activity::timeline_groups(&entries[..entries.len().min(self.timeline_shown)]),
                    kchess_ui_nav::size_class::SizeClass::of_page(window).is_compact(),
                    palette,
                ))
                .when(entries.len() > self.timeline_shown, |card| {
                    card.child(
                        h_flex().child(
                            widgets::text_button("friends-timeline-more")
                                .label(text::friends::SHOW_MORE)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.timeline_shown += TIMELINE_MORE;
                                    cx.notify();
                                })),
                        ),
                    )
                }),
        })
    }
}

pub(super) fn synced_column(
    kept: Option<(f64, f64)>,
    synced: Option<f64>,
    mut new_badge: Option<AnyElement>,
    palette: &Palette,
) -> Div {
    let column = v_flex().w(px(130.));
    let Some((games, stored)) = kept else {
        return column.child(
            h_flex()
                .gap(space::S_NUDGE)
                .child(widgets::caption(text::friends::LOADING, palette))
                .children(new_badge),
        );
    };
    column
        .when(games > 0., |column| {
            column
                .child(
                    h_flex()
                        .gap(space::S_NUDGE)
                        .child(text::games_count(text::Count::of(games)))
                        .children(new_badge.take()),
                )
                .child(widgets::caption(
                    match synced {
                        Some(at) => format!(
                            "{} · {}",
                            widgets::format_bytes(stored),
                            widgets::time_since(at)
                        ),
                        None => widgets::format_bytes(stored),
                    },
                    palette,
                ))
        })
        .when(games <= 0., |column| match synced {
            Some(at) => column
                .child(
                    h_flex()
                        .gap(space::S_NUDGE)
                        .child(text::friends::NO_GAMES)
                        .children(new_badge.take()),
                )
                .child(widgets::caption(widgets::time_since(at), palette)),
            None => column.child(widgets::caption(text::friends::NOT_SYNCED, palette)),
        })
}

pub(super) fn friend_actions(
    friend: &Account,
    index: usize,
    playing: bool,
    kept: Option<(f64, f64)>,
    syncing: bool,
) -> Div {
    let name = friend.username.clone();
    let (watched, challenge_name, games_name, more_name) =
        (name.clone(), name.clone(), name.clone(), name.clone());
    h_flex()
        .w(px(218.))
        .justify_row_end()
        .gap(space::XS)
        .when(playing, |row| {
            row.child(
                Button::new(("friend-watch", index))
                    .small()
                    .outline()
                    .icon(icon("tv"))
                    .label(text::PAGE_WATCH)
                    .on_click(move |_, window, cx| {
                        follow(Link::WatchPlayer(watched.clone()), window, cx)
                    }),
            )
        })
        .child({
            let (name, on) = (name.clone(), friend.game_alerts);
            Button::new(("friend-alerts", index))
                .small()
                .size(kchess_ui::widgets::ICON_TARGET)
                .ghost()
                .icon(icon(if on { "bell-ring" } else { "bell" }))
                .accessibility_label(if on {
                    text::friends::STOP_ALERTS_WHEN_THEY_PLAY
                } else {
                    text::friends::ALERT_ME_WHEN_THEY_PLAY
                })
                .on_click(move |_, window, cx| {
                    let name = name.clone();
                    accounts::handle(cx).update(cx, |accounts, cx| {
                        accounts.set_game_alerts(name, !on, window, cx)
                    })
                })
        })
        .child(
            Button::new(("friend-challenge", index))
                .small()
                .ghost()
                .icon(icon("swords"))
                .label(text::friends::CHALLENGE)
                .on_click(move |_, window, cx| {
                    follow(Link::ChallengePlayer(challenge_name.clone()), window, cx)
                }),
        )
        .child(
            Button::new(("friend-games", index))
                .small()
                .ghost()
                .icon(icon("history"))
                .label(text::GAMES)
                .disabled(kept.is_some_and(|(games, _)| games <= 0.))
                .on_click(move |_, window, cx| {
                    follow(Link::LichessAccount(games_name.clone()), window, cx)
                }),
        )
        .child(
            Button::new(("friend-more", index))
                .small()
                .size(kchess_ui::widgets::ICON_TARGET)
                .ghost()
                .icon(icon("ellipsis"))
                .accessibility_label(text::friends::MORE_ACTIONS)
                .dropdown_menu(move |menu, _, _| more_menu(menu, &more_name, kept, syncing)),
        )
}

pub(super) fn more_menu(
    menu: PopupMenu,
    name: &str,
    kept: Option<(f64, f64)>,
    syncing: bool,
) -> PopupMenu {
    let (games, stored) = kept.unwrap_or_default();
    let (sync_name, clear_name, remove_name) =
        (name.to_string(), name.to_string(), name.to_string());
    menu.item(
        PopupMenuItem::new(text::friends::SYNC)
            .icon(icon("refresh-cw"))
            .disabled(syncing)
            .on_click(move |_, window, cx| {
                let name = sync_name.clone();
                accounts::handle(cx)
                    .update(cx, |accounts, cx| accounts.sync(Some(name), window, cx))
            }),
    )
    .item(
        PopupMenuItem::new(text::friends::CLEAR_DATA)
            .icon(icon("eraser"))
            .disabled(games <= 0. && stored <= 0.)
            .on_click(move |_, window, cx| {
                FriendsPage::ask_clear(clear_name.clone(), games, stored, window, cx)
            }),
    )
    .separator()
    .item(
        PopupMenuItem::new(text::friends::REMOVE)
            .icon(icon("user-minus"))
            .disabled(kept.is_none())
            .on_click(move |_, window, cx| {
                FriendsPage::ask_remove(remove_name.clone(), games, stored, window, cx)
            }),
    )
}
