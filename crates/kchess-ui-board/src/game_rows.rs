use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{LichessGame, PlayedGame, ReviewSide};
use kchess_domain::variant::Variant;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use serde_json::Number;
use shakmaty::Color;

use crate::widgets::{self, KeyboardFocus as _, Look, Pressable as _};
use kchess_ui::theme::{Palette, radii};

pub fn opening_names_shown(cx: &App) -> bool {
    kchess_ui_app::settings::frontend(cx).show_opening_name
}

pub fn opening_name(game: &PlayedGame) -> Option<String> {
    if game.setup.variant != Variant::Standard {
        return None;
    }
    let opening = crate::game::opening_at(&game.setup, &game.moves, game.moves.len())?;
    Some(format!("{} {}", opening.eco, opening.name))
}

fn badge_of(outcome: &str) -> (&'static str, Look, Option<Color>) {
    match outcome {
        "win" => (text::board::WIN.as_str(), Look::Success, None),
        "loss" => (text::board::LOSS.as_str(), Look::Error, None),
        "draw" => (text::board::DRAW.as_str(), Look::NeutralSubtle, None),
        "white" => (
            text::board::WHITE_WON.as_str(),
            Look::NeutralSubtle,
            Some(Color::White),
        ),
        "black" => (
            text::board::BLACK_WON.as_str(),
            Look::NeutralSubtle,
            Some(Color::Black),
        ),
        "unfinished" => (text::board::UNFINISHED.as_str(), Look::NeutralSoft, None),
        "ongoing" => (text::board::IN_PROGRESS.as_str(), Look::Info, None),
        _ => (text::board::CLOCK.as_str(), Look::NeutralSoft, None),
    }
}

pub const BADGE_WIDTH: Pixels = px(96.);

pub fn badge(outcome: &str, width: Option<Pixels>, palette: &Palette) -> impl IntoElement {
    let (label, look, side) = badge_of(outcome);
    widgets::badge(label, look, palette)
        .when_some(width, |badge, width| badge.min_w(width))
        .justify_center()
        .children(side.map(widgets::side_dot))
}

pub fn move_count(plies: usize) -> String {
    text::board::moves_count(text::Count::of(plies.div_ceil(2) as f64))
}

pub fn opponent(game: &PlayedGame) -> String {
    match game.player_side() {
        Some(Color::White) => game.black.as_str().to_string(),
        Some(Color::Black) => game.white.as_str().to_string(),
        None => text::board::vs_2(game.white.as_str(), game.black.as_str()),
    }
}

pub fn result_of(game: &LichessGame) -> &'static str {
    match game.winner {
        None => "draw",
        Some(winner) if winner == game.color => "win",
        Some(_) => "loss",
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowDetail {
    Brief,
    Full,
    NoReview,
}

fn name_column(
    game: &LichessGame,
    opponent: String,
    sub: String,
    detailed: bool,
    palette: &Palette,
) -> Div {
    let muted = palette.text_muted;
    v_flex()
        .flex_1()
        .min_w_0()
        .child(
            h_flex()
                .min_w_0()
                .items_baseline()
                .gap(space::S_NUDGE)
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(opponent),
                )
                .when(!detailed, |name| {
                    name.children(game.opponent_rating.map(|rating| {
                        div()
                            .flex_none()
                            .text_size(font::SMALL)
                            .text_color(muted)
                            .child(format!("{rating}"))
                    }))
                }),
        )
        .when(detailed, |column| {
            column.child(
                div()
                    .text_size(font::SMALL)
                    .text_color(muted)
                    .truncate()
                    .child(sub),
            )
        })
}

fn brief_rating_change(diff: Option<i64>, palette: &Palette) -> Div {
    let muted = palette.text_muted;
    div()
        .w(px(36.))
        .flex_none()
        .text_align_end()
        .text_size(font::SMALL)
        .font_weight(FontWeight::MEDIUM)
        .text_color(match diff {
            Some(diff) if diff > 0 => palette.win,
            Some(_) => palette.loss,
            None => muted,
        })
        .child(match diff {
            Some(diff) if diff > 0 => format!("+{diff}"),
            Some(diff) => format!("−{}", diff.abs()),
            None => String::new(),
        })
}

fn review_column(side: Option<&ReviewSide>, palette: &Palette) -> Div {
    let muted = palette.text_muted;
    let accuracy = match side {
        Some(side) => side.accuracy.as_ref().and_then(Number::as_f64).map_or_else(
            || text::board::REVIEWED.to_string(),
            |accuracy| format!("{accuracy}%"),
        ),
        None => "—".into(),
    };
    let worst = side.and_then(|side| {
        kchess_ui_app::reviews::judgment_counts(side)
            .into_iter()
            .next()
    });
    v_flex()
        .w(px(110.))
        .child(
            div()
                .when(side.is_none(), |text| text.text_color(muted))
                .child(accuracy),
        )
        .children(worst.map(|(judgment, text)| {
            let (_, _, color) = crate::analysis::classification_look(judgment, palette.dark);
            div().text_size(font::SMALL).text_color(color).child(text)
        }))
}

pub fn game_row(
    id: impl Into<ElementId>,
    game: &LichessGame,
    side: Option<ReviewSide>,
    detail: RowDetail,
    select: impl Fn(&mut Window, &mut App) + 'static,
    palette: &Palette,
) -> AnyElement {
    let detailed = detail != RowDetail::Brief;
    let outcome = result_of(game);
    let opponent = game.opponent.clone();
    let mut sub = game.opening.clone().unwrap_or_else(|| game.account.clone());
    if let Some(rating) = game.opponent_rating {
        sub.push_str(&format!(" · {rating}"));
    }
    let speed = text::speed_text(game.speed.label()).to_string();
    let diff = game.rating_diff.filter(|diff| *diff != 0);
    let muted = palette.text_muted;
    let line = |text: String| {
        div()
            .text_size(font::SMALL)
            .text_color(muted)
            .truncate()
            .child(text)
    };
    h_flex()
        .id(id)
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(text::board::game_against(&opponent))
        .px(space::M)
        .py(px(if detailed { 12. } else { 8. }))
        .gap(space::M)
        .rounded(radii::BOX)
        .text_size(font::BODY)
        .cursor_pointer()
        .pressable(palette)
        .on_click(move |_, window, cx| select(window, cx))
        .child(
            div()
                .w(px(if detailed { 72. } else { 52. }))
                .flex_none()
                .child(badge(outcome, Some(px(52.)), palette)),
        )
        .child(name_column(game, opponent, sub, detailed, palette))
        .when(!detailed, |row| {
            row.child(brief_rating_change(diff, palette))
        })
        .child(
            v_flex()
                .w(px(if detailed { 112. } else { 56. }))
                .flex_none()
                .when(!detailed, |column| column.text_color(muted))
                .child(div().truncate().child(speed))
                .when(detailed, |column| {
                    column.child(line(if game.rated {
                        text::board::RATED.into()
                    } else {
                        text::board::CASUAL.into()
                    }))
                }),
        )
        .when(detailed, |row| {
            row.child(
                div()
                    .w(px(80.))
                    .text_color(match diff {
                        Some(diff) if diff > 0 => palette.win,
                        Some(_) => palette.loss,
                        None => muted,
                    })
                    .child(match diff {
                        Some(diff) if diff > 0 => format!("+{diff}"),
                        Some(diff) => format!("{diff}"),
                        None => "—".into(),
                    }),
            )
        })
        .when(detail == RowDetail::Full, |row| {
            row.child(review_column(side.as_ref(), palette))
        })
        .child(
            div()
                .w(px(if detailed { 100. } else { 52. }))
                .flex_none()
                .when(!detailed, |date| date.text_align_end())
                .text_color(muted)
                .child(if detailed {
                    crate::game::game_date(game.created_at as f64)
                } else {
                    crate::game::short_game_date(game.created_at as f64)
                }),
        )
        .into_any_element()
}
