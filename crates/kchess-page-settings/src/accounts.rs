use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::Account;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

use super::SettingsPage;
use super::lichess_prefs::adopted;
use crate::theme::Palette;
use crate::widgets::{self, Look};
use kchess_ui::icon;
use kchess_ui_app::accounts::{Accounts, AccountsHandle, handle as accounts_handle};

fn ask_remove(username: String, connected: bool, window: &mut Window, cx: &mut App) {
    let (title, label, text) = if connected {
        (
            text::settings::DISCONNECT_YOUR_LICHESS_ACCOUNT,
            text::settings::DISCONNECT,
            text::settings::will_be_signed_out_and_its(&username),
        )
    } else {
        (
            text::settings::STOP_TRACKING_THIS_ACCOUNT,
            text::settings::STOP_TRACKING,
            text::settings::and_its_synced_games_will_be(&username),
        )
    };
    let handle = cx.global::<AccountsHandle>().0.downgrade();
    crate::widgets::confirm_danger(window, cx, title, text, label, move |window, cx| {
        let username = username.clone();
        handle
            .update(cx, |accounts, cx| accounts.remove(username, window, cx))
            .ok();
    });
}

fn use_lichess_settings(username: String, window: &mut Window, cx: &mut App) {
    let handle = cx.global::<AccountsHandle>().0.clone();
    handle.update(cx, |accounts, cx| {
        accounts.read_lichess_settings(username.clone(), window, cx, move |prefs, window, cx| {
            let (_, changes) = adopted(&prefs, crate::settings::frontend(cx));
            if changes.is_empty() {
                window.push_notice(text::settings::YOUR_SETTINGS_ALREADY_MATCH_LICHESS, cx);
                return;
            }
            let list: Vec<String> = changes
                .iter()
                .map(|change| format!("{}: {}", change.setting, change.value))
                .collect();
            let list = SharedString::from(list.join("\n"));
            let title = SharedString::from(text::settings::use_s_lichess_settings(&username));
            widgets::confirm(
                window,
                cx,
                ButtonVariant::Primary,
                title,
                list,
                (text::settings::APPLY, text::CANCEL),
                move |_, cx| {
                    let prefs = prefs.clone();
                    crate::settings::change(cx, move |settings| {
                        settings.frontend = adopted(&prefs, &settings.frontend).0;
                    });
                },
            );
        });
    });
}

fn identity(
    username: &str,
    badges: impl IntoIterator<Item = Option<Div>>,
    lines: impl IntoIterator<Item = String>,
    palette: &Palette,
) -> Div {
    let initials: String = username.chars().take(2).collect::<String>().to_uppercase();
    h_flex()
        .gap(space::M)
        .min_w_0()
        .child(
            div()
                .size(px(36.))
                .flex_none()
                .rounded_full()
                .bg(palette.accented)
                .flex()
                .items_center()
                .justify_center()
                .text_size(font::BODY)
                .font_weight(FontWeight::MEDIUM)
                .child(initials),
        )
        .child(
            v_flex()
                .min_w_0()
                .gap(space::XXS)
                .child(
                    h_flex()
                        .gap(space::S)
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(format!("@{username}")),
                        )
                        .children(badges.into_iter().flatten()),
                )
                .children(
                    lines
                        .into_iter()
                        .map(|text| widgets::caption(text, palette)),
                ),
        )
}

fn synced_line(last_synced_at: Option<i64>) -> String {
    last_synced_at
        .map(|at| text::settings::last_synced(crate::game::game_date(at as f64)))
        .unwrap_or_else(|| text::settings::NOT_SYNCED_YET.into())
}

fn kid_switch(username: &str, kid: bool) -> Div {
    let name = username.to_string();
    widgets::labelled_switch(
        format!("account-kid-{username}"),
        text::settings::KID_MODE,
        kid,
        false,
        move |on, window, cx| {
            let (name, on) = (name.clone(), *on);
            accounts_handle(cx).update(cx, |accounts, cx| accounts.set_kid(name, on, window, cx));
        },
    )
    .text_size(font::BODY)
}

fn account_actions(
    account: &Account,
    accounts: &Accounts,
    (several, plays): (bool, bool),
    reconnect: bool,
    palette: &Palette,
) -> Div {
    let username = account.username.clone();
    let connected = account.connected;
    let details = accounts.details(&username);
    let busy = accounts.busy;
    let act = {
        let handle_name = username.clone();
        move |run: fn(&mut Accounts, String, &mut Window, &mut Context<Accounts>)| {
            let name = handle_name.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let handle = cx.global::<AccountsHandle>().0.clone();
                handle.update(cx, |accounts, cx| run(accounts, name.clone(), window, cx));
            }
        }
    };
    let remove_name = username.clone();
    h_flex()
        .gap(space::S)
        .when(several && connected && !plays, |row| {
            row.child(
                Button::new(SharedString::from(format!("account-activate-{username}")))
                    .ghost()
                    .small()
                    .icon(icon("gamepad-2"))
                    .label(text::settings::USE_FOR_ONLINE_PLAY)
                    .disabled(busy)
                    .on_click(act(|accounts, name, _, cx| accounts.set_active(&name, cx))),
            )
        })
        .when(reconnect, |row| {
            row.child(
                Button::new(SharedString::from(format!("account-reconnect-{username}")))
                    .primary()
                    .small()
                    .icon(icon("log-in"))
                    .label(text::settings::RECONNECT)
                    .disabled(busy)
                    .on_click(act(|accounts, _, window, cx| accounts.connect(window, cx))),
            )
        })
        .when(connected, |row| {
            let name = username.clone();
            row.child(
                Button::new(SharedString::from(format!("account-prefs-{username}")))
                    .ghost()
                    .small()
                    .icon(icon("sliders-horizontal"))
                    .label(text::settings::USE_LICHESS_SETTINGS)
                    .disabled(busy)
                    .on_click(move |_, window, cx| use_lichess_settings(name.clone(), window, cx)),
            )
        })
        .when_some(details.kid.filter(|_| connected), |row, kid| {
            row.child(kid_switch(&username, kid))
        })
        .child(
            Button::new(SharedString::from(format!("account-sync-{username}")))
                .outline()
                .small()
                .icon(icon("refresh-cw"))
                .label(text::settings::SYNC)
                .disabled(accounts.syncing())
                .on_click(act(|accounts, name, window, cx| {
                    accounts.sync(Some(name), window, cx)
                })),
        )
        .child(
            Button::new(SharedString::from(format!("account-remove-{username}")))
                .ghost()
                .small()
                .icon(if connected {
                    icon("unlink")
                } else {
                    icon("user-minus")
                })
                .label(if connected {
                    text::settings::DISCONNECT
                } else {
                    text::settings::STOP_TRACKING
                })
                .text_color(palette.error)
                .on_click(move |_, window, cx| {
                    ask_remove(remove_name.clone(), connected, window, cx)
                }),
        )
}

pub(crate) fn kept(accounts: &Accounts, username: &str) -> (String, String) {
    accounts.stored(username).map_or_else(
        || ("…".into(), "…".into()),
        |(games, stored)| (widgets::format_count(games), widgets::format_bytes(stored)),
    )
}

fn account_row(
    account: &Account,
    accounts: &Accounts,
    several: bool,
    active: Option<&str>,
    palette: &Palette,
) -> AnyElement {
    let username = account.username.clone();
    let connected = account.connected;
    let plays = several && active == Some(username.as_str());
    let synced = synced_line(account.last_synced_at);
    let reconnect = connected && accounts.needs_reconnect(&username);
    let (games, stored) = kept(accounts, &username);
    let usage = text::settings::games_stored_downloaded(
        games,
        stored,
        widgets::format_bytes(accounts.downloaded(&username)),
    );
    h_flex()
        .flex_wrap()
        .justify_between()
        .gap(space::M)
        .py(space::M)
        .border_t_1()
        .border_color(palette.border)
        .child(identity(
            &username,
            [
                Some(widgets::badge(
                    if connected {
                        text::settings::CONNECTED
                    } else {
                        text::settings::TRACKED
                    },
                    if connected {
                        Look::Success
                    } else {
                        Look::NeutralSoft
                    },
                    palette,
                )),
                plays.then(|| widgets::badge(text::settings::PLAYS_ONLINE, Look::Primary, palette)),
            ],
            [synced, usage].into_iter().chain(
                reconnect.then(|| text::settings::RECONNECT_TO_ALLOW_NEWER_FEATURES.to_string()),
            ),
            palette,
        ))
        .child(account_actions(
            account,
            accounts,
            (several, plays),
            reconnect,
            palette,
        ))
        .into_any_element()
}

impl SettingsPage {
    pub(super) fn chesscom_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { .. } => self.add_chesscom(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        }
    }

    pub(super) fn accounts(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let handle = cx.global::<AccountsHandle>().0.clone();
        let accounts = handle.read(cx);
        let connected = accounts.connected();
        let active = accounts.active(cx);
        let rows: Vec<Account> = accounts
            .all()
            .iter()
            .filter(|account| account.connected)
            .cloned()
            .collect();
        let several = connected.len() > 1;
        let target = handle.downgrade();
        widgets::card(palette)
            .gap(space::S)
            .child(
                h_flex().justify_row_end().child(
                    Button::new("accounts-connect")
                        .when(connected.is_empty(), |button| button.primary())
                        .when(!connected.is_empty(), |button| button.outline())
                        .icon(icon("link"))
                        .label(if connected.is_empty() {
                            text::settings::CONNECT_MY_ACCOUNT
                        } else {
                            text::settings::CONNECT_ANOTHER_ACCOUNT
                        })
                        .loading(accounts.busy)
                        .disabled(accounts.busy)
                        .on_click(move |_, window, cx| {
                            target
                                .update(cx, |accounts, cx| accounts.connect(window, cx))
                                .ok();
                        }),
                ),
            )
            .when(!connected.is_empty(), |card| {
                card.child(widgets::hint(
                    text::settings::TO_ADD_ANOTHER_ACCOUNT_SIGN_IN,
                    palette,
                ))
            })
            .when(connected.is_empty(), |card| {
                card.child(widgets::empty_state(
                    icon("user-x"),
                    text::settings::NO_ACCOUNT_CONNECTED,
                    text::settings::CONNECT_LICHESS_TO_PLAY_ONLINE_SYNC,
                    palette,
                ))
            })
            .children(
                rows.iter().map(|account| {
                    account_row(account, accounts, several, active.as_deref(), palette)
                }),
            )
    }

    pub(super) fn chesscom_accounts(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let accounts = cx.global::<AccountsHandle>().0.read(cx);
        let players = accounts.chesscom();
        let syncing = accounts.syncing();
        let typed = !self.chesscom_input.read(cx).value().trim().is_empty();
        let rows: Vec<Div> = players
            .iter()
            .map(|player| {
                let username = player.username.clone();
                let account = format!("{username}{}", kchess_domain::chesscom::ACCOUNT_SUFFIX);
                let (games, stored) = kept(accounts, &account);
                let usage = text::settings::games_stored(games, stored);
                let (sync_name, remove_name) = (username.clone(), username.clone());
                h_flex()
                    .flex_wrap()
                    .justify_between()
                    .gap(space::M)
                    .py(space::M)
                    .border_t_1()
                    .border_color(palette.border)
                    .child(identity(
                        &username,
                        [],
                        [synced_line(player.last_synced_at), usage],
                        palette,
                    ))
                    .child(
                        h_flex()
                            .gap(space::S)
                            .child(
                                Button::new(SharedString::from(format!(
                                    "chesscom-sync-{username}"
                                )))
                                .outline()
                                .small()
                                .icon(icon("refresh-cw"))
                                .label(text::settings::SYNC)
                                .disabled(syncing)
                                .on_click(
                                    move |_, window, cx| {
                                        let name = sync_name.clone();
                                        accounts_handle(cx).update(cx, |accounts, cx| {
                                            accounts.sync_chesscom(Some(name), window, cx)
                                        });
                                    },
                                ),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "chesscom-remove-{username}"
                                )))
                                .ghost()
                                .small()
                                .icon(icon("user-minus"))
                                .label(text::settings::REMOVE)
                                .text_color(palette.error)
                                .on_click(
                                    move |_, window, cx| {
                                        ask_remove_chesscom(remove_name.clone(), window, cx)
                                    },
                                ),
                            ),
                    )
            })
            .collect();
        widgets::card(palette)
            .gap(space::S)
            .child(widgets::heading("Chess.com", palette))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(space::S)
                    .child(
                        div().flex_1().min_w(px(160.)).max_w(px(352.)).child(
                            gpui_kit::component::input::Input::new(&self.chesscom_input)
                                .prefix(icon("user-plus").size(icon_size::MEDIUM))
                                .aria_label(text::settings::CHESS_COM_USERNAME),
                        ),
                    )
                    .child(
                        Button::new("chesscom-add")
                            .when(players.is_empty(), |button| button.primary())
                            .when(!players.is_empty(), |button| button.outline())
                            .icon(icon("plus"))
                            // gpui-lints: allow(icon_per_label) adds the Chess.com account whose games it syncs
                            .label(text::SYNC_GAMES)
                            .tooltip(text::settings::DOWNLOADS_THE_PLAYERS_PUBLIC_CHESS_COM)
                            .loading(syncing && typed)
                            .disabled(!typed || syncing)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.add_chesscom(window, cx)),
                            ),
                    ),
            )
            .children(rows)
    }

    pub(super) fn add_chesscom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.chesscom_input.read(cx).value().trim().to_string();
        if name.is_empty() || accounts_handle(cx).read(cx).syncing() {
            return;
        }
        let input = self.chesscom_input.downgrade();
        accounts_handle(cx).update(cx, |accounts, cx| {
            accounts.add_chesscom(name, window, cx, move |added, window, cx| {
                if added {
                    input
                        .update(cx, |input, cx| input.set_value("", window, cx))
                        .ok();
                }
            })
        });
    }
}

fn ask_remove_chesscom(username: String, window: &mut Window, cx: &mut App) {
    let handle = cx.global::<AccountsHandle>().0.downgrade();
    let description = text::settings::and_their_synced_games_will_be(&username);
    crate::widgets::confirm_danger(
        window,
        cx,
        text::settings::REMOVE_THIS_CHESS_COM_PLAYER,
        description,
        text::settings::REMOVE,
        move |window, cx| {
            let username = username.clone();
            handle
                .update(cx, |accounts, cx| {
                    accounts.remove_chesscom(username, window, cx)
                })
                .ok();
        },
    );
}
