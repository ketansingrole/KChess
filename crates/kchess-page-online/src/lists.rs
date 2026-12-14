use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{ChallengeInfo, DeclineReason, LobbyState, OngoingGame, OnlinePhase};
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use serde_json::Number;

use super::OnlinePage;
use crate::board::{BoardState, ChessBoard};
use crate::state::OnlineHandle;
use crate::theme::Palette;
use crate::widgets;
use kchess_ui::icon;
use kchess_ui_data::player_search::player_link;
use kchess_ui_nav::link::{Link, follow};
use kchess_ui_nav::page::Page;

const DECLINE: [(DeclineReason, kchess_ui::text::Message); 9] = [
    (DeclineReason::Generic, text::online::DECLINE),
    (DeclineReason::Later, text::online::NOT_NOW_MAYBE_LATER),
    (DeclineReason::TooFast, text::online::TOO_FAST_FOR_ME),
    (DeclineReason::TooSlow, text::online::TOO_SLOW_FOR_ME),
    (
        DeclineReason::TimeControl,
        text::online::NOT_THIS_TIME_CONTROL,
    ),
    (
        DeclineReason::Rated,
        text::online::SEND_A_RATED_CHALLENGE_INSTEAD,
    ),
    (
        DeclineReason::Casual,
        text::online::SEND_A_CASUAL_CHALLENGE_INSTEAD,
    ),
    (
        DeclineReason::Standard,
        text::online::STANDARD_CHESS_ONLY_PLEASE,
    ),
    (DeclineReason::Variant, text::online::NOT_THIS_VARIANT),
];

pub(crate) use crate::state::describe_control;

fn rating(rating: &Option<Number>) -> Option<f64> {
    rating.as_ref().and_then(Number::as_f64)
}

pub(crate) fn color_text(challenge: &ChallengeInfo) -> String {
    let color = challenge.color.as_str();
    if color == "random" {
        return text::online::RANDOM_COLOURS.into();
    }
    let yours = if challenge.direction == kchess_contracts::types::ChallengeDirection::Out {
        color
    } else if color == "white" {
        "black"
    } else {
        "white"
    };
    text::online::you_play(yours)
}

pub(crate) fn time_left(seconds: Option<f64>) -> Option<String> {
    let seconds = seconds?;
    Some(if seconds >= 86_400. {
        text::online::d_h_left(
            &((seconds / 86_400.).floor()),
            &(((seconds % 86_400.) / 3600.).floor()),
        )
    } else if seconds >= 3600. {
        text::online::h_m_left(
            &((seconds / 3600.).floor()),
            &(((seconds % 3600.) / 60.).floor()),
        )
    } else {
        text::online::m_left(&((seconds / 60.).floor().max(0.)))
    })
}

impl OnlinePage {
    pub(super) fn lists(&mut self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        v_flex()
            .w(px(380.))
            .flex_none()
            .gap(space::XL)
            .child(self.challenge_list(cx, palette))
            .child(self.game_link_card(cx, palette))
            .child(self.ongoing_list(cx, palette))
            .child(
                Button::new("online-tournaments")
                    .outline()
                    .w_full()
                    .icon(icon("trophy"))
                    .label(text::PAGE_TOURNAMENTS)
                    .on_click(|_, window, cx| {
                        kchess_ui_nav::shell::open(Page::Tournaments, window, cx)
                    }),
            )
            .child(self.bot_list(cx, palette))
    }

    fn challenge_list(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let online = cx.global::<OnlineHandle>().0.read(cx);
        let receive = cx
            .global::<crate::settings::SettingsHandle>()
            .0
            .read(cx)
            .settings
            .core
            .receive_challenges;
        let several = crate::accounts::handle(cx).read(cx).connected().len() > 1;
        let (status, tone) = lobby_status(online.lobby.as_ref(), receive, palette);
        let busy = online.busy_challenge.clone();
        let challenges = online.challenges.clone();
        widgets::card(palette)
            .gap(space::S)
            .child(
                v_flex()
                    .child(widgets::heading(text::online::CHALLENGES, palette))
                    .child(div().text_size(font::SMALL).text_color(tone).child(status))
                    .when(!receive, |heading| {
                        heading.child(
                            Button::new("online-receive-challenges")
                                .link()
                                .small()
                                .label(text::online::TURN_ON_IN_SETTINGS)
                                .on_click(|_, window, cx| {
                                    kchess_ui_nav::shell::open_settings_at(
                                        kchess_ui_nav::sections::Section::Online,
                                        text::online::RECEIVE_CHALLENGES.as_str(),
                                        window,
                                        cx,
                                    )
                                }),
                        )
                    }),
            )
            .when(challenges.is_empty(), |card| {
                card.child(widgets::hint(text::online::NO_OPEN_CHALLENGES, palette))
            })
            .children(
                challenges
                    .iter()
                    .filter(|c| c.direction == kchess_contracts::types::ChallengeDirection::In)
                    .enumerate()
                    .map(|(index, challenge)| {
                        incoming_row(index, challenge, (several, &busy), palette)
                    }),
            )
            .children(
                challenges
                    .iter()
                    .filter(|c| c.direction == kchess_contracts::types::ChallengeDirection::Out)
                    .enumerate()
                    .map(|(index, challenge)| outgoing_row(index, challenge, &busy, palette)),
            )
    }

    fn ongoing_list(&mut self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let online = cx.global::<OnlineHandle>().0.read(cx);
        let games = online.ongoing.clone();
        let loaded = online.ongoing_loaded;
        let error = online.ongoing_loading.error();
        let current =
            (online.phase() == crate::state::Phase::Playing).then(|| online.id().to_string());
        let several = crate::accounts::handle(cx).read(cx).connected().len() > 1;
        let rows: Vec<AnyElement> = games
            .iter()
            .enumerate()
            .map(|(index, game)| {
                let orientation = game.color.unwrap_or(shakmaty::Color::White);
                let state = BoardState::preview(
                    &game.fen,
                    kchess_domain::variant::Variant::Standard,
                    orientation,
                    game.last_move.as_deref().filter(|uci| uci.len() >= 4),
                );
                let board = self.previews.show(game.game_id.clone(), state, cx);
                ongoing_row(index, game, board, (several, current.as_deref()), palette)
            })
            .collect();
        widgets::card(palette)
            .gap(space::S)
            .child(
                h_flex()
                    .justify_between()
                    .child(widgets::heading(text::PAGE_HISTORY, palette))
                    .child(
                        Button::new("ongoing-refresh")
                            .small()
                            .size(kchess_ui::widgets::ICON_TARGET)
                            .ghost()
                            .icon(icon("refresh-cw"))
                            .accessibility_label(text::online::REFRESH_GAMES)
                            .on_click(|_, _, cx| {
                                crate::state::handle(cx)
                                    .update(cx, |online, cx| online.refresh_ongoing(cx))
                            }),
                    ),
            )
            .children(error.map(|error| {
                div()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error)
            }))
            .when(loaded && games.is_empty(), |card| {
                card.child(widgets::hint(text::online::NO_GAMES_IN_PROGRESS, palette))
            })
            .children(rows)
    }
}

fn lobby_status(lobby: Option<&LobbyState>, receive: bool, palette: &Palette) -> (String, Hsla) {
    match lobby {
        _ if !receive => (
            text::online::NOT_LISTENING_FOR_CHALLENGES.to_string(),
            palette.text_muted,
        ),
        None => (
            text::online::LISTENING_FOR_CHALLENGES_WHILE_A_GAME.to_string(),
            palette.text_muted,
        ),
        Some(lobby) => match lobby.phase {
            OnlinePhase::Connected => (
                text::online::listening_for_challenges_to(&lobby.account),
                palette.success,
            ),
            OnlinePhase::AuthRequired => (
                lobby.message.as_ref().map_or_else(
                    || text::online::connect_again_to_receive_challenges(&lobby.account),
                    text::said,
                ),
                palette.error,
            ),
            OnlinePhase::Disconnected => (
                lobby
                    .message
                    .as_ref()
                    .map_or_else(|| text::online::NOT_CONNECTED_TO_LICHESS.into(), text::said),
                palette.error,
            ),
            _ => (
                text::online::CONNECTING_TO_LICHESS.to_string(),
                palette.text_muted,
            ),
        },
    }
}

fn challenge_row(glyph: &'static str, palette: &Palette) -> Div {
    h_flex()
        .gap(space::S)
        .py(space::S)
        .border_t_1()
        .border_color(palette.border)
        .text_size(font::BODY)
        .child(icon(glyph).size(icon_size::MEDIUM).flex_none())
}

fn incoming_row(
    index: usize,
    challenge: &ChallengeInfo,
    (several, busy): (bool, &str),
    palette: &Palette,
) -> Div {
    let opponent = &challenge.opponent;
    let mut sub = String::new();
    if challenge.rematch_of.is_some() {
        sub.push_str(text::online::REMATCH_2.as_str());
    }
    sub.push_str(&format!(
        "{} · {} · {} · {}",
        challenge.variant_name,
        describe_control(&challenge.time_control),
        if challenge.rated {
            text::online::RATED
        } else {
            text::online::CASUAL
        },
        color_text(challenge)
    ));
    if several {
        sub.push_str(&text::online::to(&challenge.account));
    }
    let id = challenge.id.clone();
    let (accept, decline) = (challenge.clone(), challenge.clone());
    challenge_row(
        if challenge.rematch_of.is_some() {
            "repeat"
        } else {
            "swords"
        },
        palette,
    )
    .child(
        v_flex()
            .flex_1()
            .min_w_0()
            .child(
                h_flex()
                    .gap(space::XS)
                    .font_weight(FontWeight::MEDIUM)
                    .children(opponent.title.clone())
                    .child(player_link(
                        ("challenge-from", index),
                        opponent.name.clone(),
                        palette.primary,
                    ))
                    .children(rating(&opponent.rating).map(|rating| {
                        div().text_color(palette.text_muted).child(format!(
                            "({rating}{})",
                            if opponent.provisional == Some(true) {
                                "?"
                            } else {
                                ""
                            }
                        ))
                    })),
            )
            .child(widgets::caption(sub, palette))
            .children(challenge.problem.as_ref().map(|problem| {
                div()
                    .text_size(font::SMALL)
                    .text_color(palette.warning)
                    .child(text::said(problem))
            })),
    )
    .child(
        Button::new(("challenge-accept", index))
            .small()
            .primary()
            .icon(icon("check"))
            .label(text::online::ACCEPT)
            .loading(*busy == id)
            .disabled(!challenge.playable)
            .on_click(move |_, window, cx| {
                let challenge = accept.clone();
                let opened =
                    crate::state::handle(cx).update(cx, |online, cx| online.accept(&challenge, cx));
                window
                    .spawn(cx, async move |cx| {
                        if opened.await {
                            cx.update(|window, cx| {
                                kchess_ui_nav::shell::open(Page::Online, window, cx)
                            })
                            .ok();
                        }
                    })
                    .detach();
            }),
    )
    .child(
        Button::new(("challenge-decline", index))
            .small()
            .outline()
            .icon(icon("x"))
            .label(text::online::DECLINE)
            .disabled(*busy == id)
            .dropdown_menu(move |menu, _, _| decline_menu(menu, &decline)),
    )
}

fn decline_menu(menu: PopupMenu, decline: &ChallengeInfo) -> PopupMenu {
    DECLINE.iter().fold(menu, |menu, (reason, label)| {
        let challenge = decline.clone();
        menu.item(PopupMenuItem::new(*label).on_click(move |_, _, cx| {
            let challenge = challenge.clone();
            crate::state::handle(cx)
                .update(cx, |online, cx| online.decline(&challenge, *reason, cx))
        }))
    })
}

fn outgoing_row(index: usize, challenge: &ChallengeInfo, busy: &str, palette: &Palette) -> Div {
    let id = challenge.id.clone();
    let withdraw = challenge.clone();
    challenge_row("send", palette)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    h_flex()
                        .gap(space::XS)
                        .font_weight(FontWeight::MEDIUM)
                        .child(text::online::TO_2)
                        .child(player_link(
                            ("challenge-to", index),
                            challenge.opponent.name.clone(),
                            palette.primary,
                        )),
                )
                .child(widgets::caption(
                    text::online::challenge_waiting(
                        &challenge.variant_name,
                        describe_control(&challenge.time_control),
                        if challenge.rated {
                            text::online::RATED
                        } else {
                            text::online::CASUAL
                        },
                        color_text(challenge),
                    ),
                    palette,
                )),
        )
        .child(
            Button::new(("challenge-withdraw", index))
                .small()
                .outline()
                .icon(icon("x"))
                .label(text::online::WITHDRAW)
                .loading(*busy == id)
                .on_click(move |_, _, cx| {
                    let challenge = withdraw.clone();
                    crate::state::handle(cx)
                        .update(cx, |online, cx| online.withdraw(&challenge, cx))
                }),
        )
}

fn ongoing_row(
    index: usize,
    game: &OngoingGame,
    board: Entity<ChessBoard>,
    (several, current): (bool, Option<&str>),
    palette: &Palette,
) -> AnyElement {
    let id = game.game_id.clone();
    let mine = game.is_my_turn;
    let mut sub = text::online::game_you_play(
        text::speed_text(game.speed.label()),
        if game.rated {
            text::online::RATED
        } else {
            text::online::CASUAL
        },
        game.color.map_or("", kchess_domain::color::name),
    );
    if several {
        sub.push_str(&format!(" · @{}", game.account));
    }
    let playable = game.playable;
    let mut turn = if !playable {
        text::online::PLAYED_ELSEWHERE.to_string()
    } else if mine {
        text::YOUR_MOVE.to_string()
    } else {
        text::online::WAITING_FOR_OPPONENT.to_string()
    };
    if let Some(left) = time_left(game.seconds_left.as_ref().and_then(Number::as_f64)) {
        turn.push_str(&format!(" · {left}"));
    }
    let open_now = current == Some(id.as_str());
    let account = game.account.clone();
    h_flex()
        .gap(space::S)
        .py(space::S)
        .border_t_1()
        .border_color(palette.border)
        .text_size(font::BODY)
        .child(div().size(px(56.)).flex_none().child(board))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    h_flex()
                        .gap(space::XS)
                        .font_weight(FontWeight::MEDIUM)
                        .child(player_link(
                            ("ongoing-opponent", index),
                            game.opponent.name.clone(),
                            palette.primary,
                        ))
                        .children(rating(&game.opponent.rating).map(|rating| {
                            div()
                                .text_color(palette.text_muted)
                                .child(format!("({rating})"))
                        })),
                )
                .child(widgets::caption(sub, palette))
                .child(
                    div()
                        .text_size(font::SMALL)
                        .when(mine, |text| {
                            text.text_color(palette.primary)
                                .font_weight(FontWeight::MEDIUM)
                        })
                        .when(!mine, |text| text.text_color(palette.text_muted))
                        .child(turn),
                ),
        )
        .child(
            Button::new(("ongoing-play", index))
                .small()
                .when(mine && playable, |button| button.primary())
                .when(!mine || !playable, |button| button.outline())
                .label(if !playable {
                    text::PAGE_WATCH
                } else if open_now {
                    text::DROP_TO_OPEN
                } else {
                    text::NAV_PLAY
                })
                .on_click(move |_, window, cx| {
                    if !playable {
                        follow(Link::WatchGame(id.clone()), window, cx);
                        return;
                    }
                    if !open_now {
                        let (account, id) = (account.clone(), id.clone());
                        crate::state::handle(cx)
                            .update(cx, |online, cx| online.open(&account, &id, cx));
                    }
                    kchess_ui_nav::shell::open(Page::Online, window, cx);
                }),
        )
        .into_any_element()
}
