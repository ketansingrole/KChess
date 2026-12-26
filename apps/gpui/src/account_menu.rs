use crate::theme::icon_size;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;

use crate::assets::icon;
use crate::theme::Palette;

#[derive(PartialEq)]
pub(crate) struct MenuInputs {
    online: bool,
    busy: bool,
    active: Option<String>,
    connected: Vec<String>,
}

impl MenuInputs {
    pub(crate) fn of(cx: &App) -> MenuInputs {
        let accounts = crate::accounts::handle(cx).read(cx);
        MenuInputs {
            online: crate::network::online(cx),
            busy: accounts.busy,
            active: accounts.active(cx),
            connected: accounts.connected(),
        }
    }
}

pub(crate) fn menu_button(expanded: bool, cx: &App) -> AnyElement {
    let handle = crate::accounts::handle(cx);
    let accounts = handle.read(cx);
    let active = accounts.active(cx);
    let connected = accounts.connected();
    let can_connect = crate::network::online(cx) && !accounts.busy;
    let (glyph, label) = match &active {
        Some(active) => (icon("user"), format!("@{active}")),
        None => (icon("log-in"), text::CONNECT_LICHESS.to_string()),
    };
    let target = handle.downgrade();
    let palette = cx.global::<Palette>();
    let dimmed = palette.dimmed;
    Button::new("account-menu")
        .custom(crate::shell::ghost_sidebar(cx))
        .w_full()
        .px(space::S_NUDGE)
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(space::S)
                .when(!expanded, |row| row.justify_center())
                .child(glyph.size(icon_size::NAV).flex_none())
                .when(expanded, |row| {
                    row.child(div().flex_1().min_w_0().truncate().child(label.clone()))
                        .child(
                            icon("chevrons-up-down")
                                .size(icon_size::NAV)
                                .flex_none()
                                .text_color(dimmed),
                        )
                }),
        )
        .accessibility_label(match &active {
            Some(_) => text::app::account_menu(&label),
            None => label.clone(),
        })
        .when(!expanded, |button| button.tooltip(label.clone()))
        .dropdown_menu_with_anchor(
            if expanded {
                Anchor::BottomLeft
            } else {
                Anchor::BottomCenter
            },
            move |menu, _, _| {
                let menu = menu.min_w(if expanded {
                    crate::shell::SIDEBAR_WIDTH - px(33.)
                } else {
                    px(192.)
                });
                account_items(menu, &target, active.as_ref(), &connected, can_connect)
            },
        )
        .into_any_element()
}

fn account_items(
    mut menu: PopupMenu,
    target: &WeakEntity<crate::accounts::Accounts>,
    active: Option<&String>,
    connected: &[String],
    can_connect: bool,
) -> PopupMenu {
    let several = connected.len() > 1;
    if let Some(active) = active {
        menu = account_pages(menu, active, connected);
    }
    menu = menu
        .item(
            PopupMenuItem::new(if active.is_none() {
                text::app::CONNECT_LICHESS_ACCOUNT
            } else {
                text::app::CONNECT_ANOTHER_ACCOUNT
            })
            .icon(icon("user-plus"))
            .disabled(!can_connect)
            .on_click(account_action(target, |accounts, window, cx| {
                accounts.connect(window, cx)
            })),
        )
        .separator()
        .item(
            PopupMenuItem::new(text::app::WHATS_NEW)
                .icon(icon("rocket"))
                .on_click(|_, window, cx| crate::whats_new::open(window, cx)),
        )
        .item(
            PopupMenuItem::new(text::app::REPORT_A_PROBLEM_2)
                .icon(icon("message-circle"))
                .on_click(|_, window, cx| crate::report::open(window, cx)),
        );
    if let Some(active) = active {
        menu = menu.separator().item(
            PopupMenuItem::new(if several {
                text::app::log_out(active)
            } else {
                text::app::LOG_OUT_2.into()
            })
            .icon(icon("log-out"))
            .on_click(account_action(target, |accounts, window, cx| {
                accounts.logout(false, window, cx)
            })),
        );
        if several {
            menu = menu.item(
                PopupMenuItem::new(text::app::LOG_OUT_ALL_ACCOUNTS)
                    .icon(icon("log-out"))
                    .on_click(account_action(target, |accounts, window, cx| {
                        accounts.logout(true, window, cx)
                    })),
            );
        }
    }
    menu
}

fn account_pages(mut menu: PopupMenu, active: &String, connected: &[String]) -> PopupMenu {
    if connected.len() > 1 {
        menu = menu.label(text::app::PLAY_AS);
        for name in connected {
            let name = name.clone();
            menu = menu.item(
                PopupMenuItem::new(format!("@{name}"))
                    .checked(&name == active)
                    .on_click(move |_, _, cx| crate::accounts::set_active_account(&name, cx)),
            );
        }
        menu = menu.separator();
    }
    let profile = active.clone();
    menu = menu
        .item(
            PopupMenuItem::new(text::app::PROFILE)
                .icon(icon("user"))
                .on_click(move |_, window, cx| {
                    crate::pages::players::open_player(&profile, window, cx)
                }),
        )
        .item(
            PopupMenuItem::new(text::app::MANAGE_ACCOUNTS)
                .icon(icon("users"))
                .on_click(|_, window, cx| {
                    crate::shell::open_settings(
                        crate::pages::settings::Section::Accounts,
                        window,
                        cx,
                    )
                }),
        );
    menu
}

fn account_action(
    target: &WeakEntity<crate::accounts::Accounts>,
    run: fn(&mut crate::accounts::Accounts, &mut Window, &mut Context<crate::accounts::Accounts>),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let target = target.clone();
    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        target
            .update(cx, |accounts, cx| run(accounts, window, cx))
            .ok();
    }
}
